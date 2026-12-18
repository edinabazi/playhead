//! Native macOS AirPlay 2 output via AVKit (`AVRoutePickerView`) and AVFoundation (`AVPlayer`).
//!
//! Using macOS's own AirPlay 2 stack gives full HAP encryption, HomeKit auth, bonded Apple TV +
//! HomePod grouping, multi-room output, and automatic exclusion of this Mac's own AirPlay
//! Receiver, while routing only Playhead's audio.

use gpui_kit::{Bounds, Pixels};

#[derive(Clone, Debug, Default)]
pub struct AirPlayStatus {
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    pub buffering: bool,
    pub ended: bool,
    pub error: Option<String>,
}

pub fn is_supported() -> bool {
    cfg!(target_os = "macos")
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, Ordering};

    use gpui_kit::{Bounds, Pixels};
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
    use objc2::{define_class, msg_send, sel, Encode, Encoding, MainThreadMarker, MainThreadOnly, RefEncode};
    use objc2_app_kit::{NSApplication, NSButton, NSView};
    use objc2_foundation::{
        NSDictionary, NSError, NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize,
        NSString, NSURL,
    };

    use super::AirPlayStatus;

    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {}
    #[link(name = "AVKit", kind = "framework")]
    extern "C" {}
    #[link(name = "CoreMedia", kind = "framework")]
    extern "C" {
        fn CMTimeMakeWithSeconds(seconds: f64, preferred_timescale: i32) -> CMTime;
        fn CMTimeGetSeconds(time: CMTime) -> f64;
    }

    const CMTIME_VALID: u32 = 1;
    const CMTIME_INDEFINITE: u32 = 16;

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CMTime {
        value: i64,
        timescale: i32,
        flags: u32,
        epoch: i64,
    }

    impl CMTime {
        fn zero() -> Self {
            Self {
                value: 0,
                timescale: 1,
                flags: CMTIME_VALID,
                epoch: 0,
            }
        }

        fn is_numeric(self) -> bool {
            (self.flags & CMTIME_VALID) != 0 && (self.flags & CMTIME_INDEFINITE) == 0
        }

        fn seconds(self) -> Option<f64> {
            if !self.is_numeric() {
                return None;
            }
            // SAFETY: CoreMedia's C function accepts any CMTime by value.
            let secs = unsafe { CMTimeGetSeconds(self) };
            (secs.is_finite() && secs >= 0.0).then_some(secs)
        }
    }

    // SAFETY: Matches `<CoreMedia/CMTime.h>` `@encode(CMTime)` (`{?=qiIq}`).
    unsafe impl Encode for CMTime {
        const ENCODING: Encoding = Encoding::Struct(
            "?",
            &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING],
        );
    }

    // SAFETY: Standard pointer encoding for `CMTime`.
    unsafe impl RefEncode for CMTime {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
    }

    static ITEM_ENDED: AtomicBool = AtomicBool::new(false);

    thread_local! {
        static PENDING_ANCHOR: RefCell<Option<(f64, f64, f64, f64)>> = const { RefCell::new(None) };
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "PlayheadAirPlayDelegate"]
        struct AirPlayDelegate;

        impl AirPlayDelegate {
            #[unsafe(method(routePickerViewDidEndPresentingRoutes:))]
            fn did_end_presenting(&self, view: &NSView) {
                view.setHidden(true);
            }

            #[unsafe(method(itemDidPlayToEnd:))]
            fn item_did_end(&self, _note: &NSNotification) {
                ITEM_ENDED.store(true, Ordering::Relaxed);
            }

            #[unsafe(method(presentPendingPicker))]
            fn present_pending_picker(&self) {
                present_pending();
            }
        }
    );

    impl AirPlayDelegate {
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            let alloc = mtm.alloc::<Self>();
            // SAFETY: `NSObject::init` on a freshly allocated subclass with no ivars.
            unsafe { msg_send![alloc, init] }
        }
    }

    struct Bridge {
        player: Retained<AnyObject>,
        picker: Retained<NSView>,
        delegate: Retained<AirPlayDelegate>,
    }

    thread_local! {
        static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
    }

    fn with_bridge<R>(f: impl FnOnce(&Bridge, MainThreadMarker) -> R) -> Option<R> {
        let mtm = MainThreadMarker::new()?;
        BRIDGE.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.is_none() {
                *slot = create_bridge(mtm);
            }
            slot.as_ref().map(|bridge| f(bridge, mtm))
        })
    }

    fn create_bridge(mtm: MainThreadMarker) -> Option<Bridge> {
        let player_cls = AnyClass::get(c"AVPlayer")?;
        let picker_cls = AnyClass::get(c"AVRoutePickerView")?;
        // SAFETY: Standard Cocoa alloc/init of AVPlayer and AVRoutePickerView on main thread.
        let player: Retained<AnyObject> = unsafe { msg_send![player_cls, new] };
        let picker: Retained<NSView> = unsafe {
            let alloc: Allocated<NSView> = msg_send![picker_cls, alloc];
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(28.0, 28.0));
            msg_send![alloc, initWithFrame: frame]
        };
        let delegate = AirPlayDelegate::new(mtm);
        // SAFETY: Documented AVPlayer / AVRoutePickerView properties on main thread.
        unsafe {
            let _: () = msg_send![&player, setAllowsExternalPlayback: Bool::YES];
            let _: () = msg_send![&picker, setPlayer: &*player];
            let _: () = msg_send![&picker, setDelegate: &*delegate];
            let _: () = msg_send![&picker, setRoutePickerButtonBordered: Bool::NO];
        }
        picker.setAlphaValue(0.0);
        picker.setHidden(true);
        Some(Bridge {
            player,
            picker,
            delegate,
        })
    }

    fn find_button(view: &NSView) -> Option<Retained<NSButton>> {
        for subview in view.subviews() {
            if let Ok(button) = subview.clone().downcast::<NSButton>() {
                return Some(button);
            }
            if let Some(found) = find_button(&subview) {
                return Some(found);
            }
        }
        None
    }

    /// Schedules opening the native AirPlay popover on the next main RunLoop turn so it runs
    /// outside GPUI's `App` mutable borrow (AppKit's `performClick:` spins a nested RunLoop).
    pub fn open_picker(anchor: Bounds<Pixels>) {
        let rect = (
            f64::from(f32::from(anchor.origin.x)),
            f64::from(f32::from(anchor.origin.y)),
            f64::from(f32::from(anchor.size.width)).max(24.0),
            f64::from(f32::from(anchor.size.height)).max(24.0),
        );
        PENDING_ANCHOR.with(|cell| *cell.borrow_mut() = Some(rect));
        with_bridge(|bridge, _| {
            let nil: *const AnyObject = std::ptr::null();
            // SAFETY: Standard NSObject delayed perform on the main thread RunLoop.
            unsafe {
                let _: () = msg_send![
                    &bridge.delegate,
                    performSelector: sel!(presentPendingPicker),
                    withObject: nil,
                    afterDelay: 0.0f64
                ];
            }
        });
    }

    fn present_pending() {
        let Some((x, gpui_y, w, h)) = PENDING_ANCHOR.with(|cell| cell.borrow_mut().take()) else {
            return;
        };
        // Prepare the anchor view and extract the button, dropping `BRIDGE`'s RefCell borrow
        // BEFORE `performClick:` spins AppKit's nested RunLoop (so `status()` ticks never collide).
        let button = with_bridge(|bridge, mtm| {
            let app = NSApplication::sharedApplication(mtm);
            let window = app.keyWindow().or_else(|| app.mainWindow())?;
            let content = window.contentView()?;
            let y = if content.isFlipped() {
                gpui_y
            } else {
                let ch = content.bounds().size.height;
                (ch - gpui_y - h).max(0.0)
            };
            // Attach to the active window's content view if needed.
            // SAFETY: Accessed on the main thread.
            let attached = unsafe { bridge.picker.superview() }
                .is_some_and(|parent| Retained::as_ptr(&parent) == Retained::as_ptr(&content));
            if !attached {
                bridge.picker.removeFromSuperview();
                content.addSubview(&bridge.picker);
            }
            bridge
                .picker
                .setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(w, h)));
            bridge.picker.setAlphaValue(0.0);
            bridge.picker.setHidden(false);
            let btn = find_button(&bridge.picker);
            if btn.is_none() {
                bridge.picker.setHidden(true);
            }
            btn
        })
        .flatten();
        if let Some(button) = button {
            // SAFETY: Triggering AVRoutePickerView's internal NSButton on the main thread with no
            // Rust/GPUI RefCell borrows held on the stack.
            unsafe { button.performClick(None) };
        }
    }

    pub fn load(
        source: &str,
        headers: &[(String, String)],
        start_seconds: f64,
        autoplay: bool,
        volume: f32,
        muted: bool,
    ) -> Result<(), String> {
        let Some(res) = with_bridge(|bridge, _mtm| {
            let is_http = source.starts_with("http://") || source.starts_with("https://");
            let url = if is_http {
                let ns = NSString::from_str(source);
                NSURL::URLWithString(&ns).ok_or_else(|| format!("Invalid stream URL: {source}"))?
            } else {
                let ns = NSString::from_str(source);
                NSURL::fileURLWithPath(&ns)
            };

            let item_cls =
                AnyClass::get(c"AVPlayerItem").ok_or_else(|| "AVPlayerItem unavailable".to_string())?;
            let item: Retained<AnyObject> = if is_http && !headers.is_empty() {
                let asset_cls = AnyClass::get(c"AVURLAsset")
                    .ok_or_else(|| "AVURLAsset unavailable".to_string())?;
                let keys: Vec<Retained<NSString>> =
                    headers.iter().map(|(k, _)| NSString::from_str(k)).collect();
                let vals: Vec<Retained<AnyObject>> = headers
                    .iter()
                    .map(|(_, v)| NSString::from_str(v).into())
                    .collect();
                let key_refs: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
                let header_dict = NSDictionary::from_retained_objects(&key_refs, &vals);
                let opt_key = NSString::from_str("AVURLAssetHTTPHeaderFieldsKey");
                let opt_val: Retained<AnyObject> = header_dict.into();
                let options = NSDictionary::from_retained_objects(&[&*opt_key], &[opt_val]);
                // SAFETY: Documented AVURLAsset / AVPlayerItem class factories on main thread.
                unsafe {
                    let asset: Retained<AnyObject> =
                        msg_send![asset_cls, URLAssetWithURL: &*url, options: &*options];
                    msg_send![item_cls, playerItemWithAsset: &*asset]
                }
            } else {
                // SAFETY: Documented AVPlayerItem class factory on main thread.
                unsafe { msg_send![item_cls, playerItemWithURL: &*url] }
            };

            let center = NSNotificationCenter::defaultCenter();
            let end_name = NSString::from_str("AVPlayerItemDidPlayToEndTimeNotification");
            // SAFETY: Removing and adding end-of-item observer on the main thread.
            unsafe {
                center.removeObserver_name_object(&bridge.delegate, Some(&end_name), None);
                ITEM_ENDED.store(false, Ordering::Relaxed);
                center.addObserver_selector_name_object(
                    &bridge.delegate,
                    sel!(itemDidPlayToEnd:),
                    Some(&end_name),
                    Some(&item),
                );
                let _: () = msg_send![&bridge.player, replaceCurrentItemWithPlayerItem: &*item];
                let _: () = msg_send![&bridge.player, setVolume: volume.clamp(0.0, 1.0)];
                let _: () = msg_send![&bridge.player, setMuted: Bool::new(muted)];
                if start_seconds > 0.05 {
                    let target = CMTimeMakeWithSeconds(start_seconds.max(0.0), 600);
                    let zero = CMTime::zero();
                    let _: () = msg_send![
                        &bridge.player,
                        seekToTime: target,
                        toleranceBefore: zero,
                        toleranceAfter: zero
                    ];
                }
                if autoplay {
                    let _: () = msg_send![&bridge.player, play];
                } else {
                    let _: () = msg_send![&bridge.player, pause];
                }
            }
            Ok(())
        }) else {
            return Err("AirPlay requires the main thread".to_string());
        };
        res
    }

    pub fn play() {
        with_bridge(|bridge, _| {
            ITEM_ENDED.store(false, Ordering::Relaxed);
            // SAFETY: Documented AVPlayer -play on main thread.
            unsafe {
                let _: () = msg_send![&bridge.player, play];
            }
        });
    }

    pub fn pause() {
        with_bridge(|bridge, _| {
            // SAFETY: Documented AVPlayer -pause on main thread.
            unsafe {
                let _: () = msg_send![&bridge.player, pause];
            }
        });
    }

    pub fn seek(seconds: f64) {
        with_bridge(|bridge, _| {
            ITEM_ENDED.store(false, Ordering::Relaxed);
            // SAFETY: CoreMedia + AVPlayer seek on main thread.
            unsafe {
                let target = CMTimeMakeWithSeconds(seconds.max(0.0), 600);
                let zero = CMTime::zero();
                let _: () = msg_send![
                    &bridge.player,
                    seekToTime: target,
                    toleranceBefore: zero,
                    toleranceAfter: zero
                ];
            }
        });
    }

    pub fn set_volume(volume: f32) {
        with_bridge(|bridge, _| {
            // SAFETY: Documented AVPlayer -setVolume: on main thread.
            unsafe {
                let _: () = msg_send![&bridge.player, setVolume: volume.clamp(0.0, 1.0)];
            }
        });
    }

    pub fn set_muted(muted: bool) {
        with_bridge(|bridge, _| {
            // SAFETY: Documented AVPlayer -setMuted: on main thread.
            unsafe {
                let _: () = msg_send![&bridge.player, setMuted: Bool::new(muted)];
            }
        });
    }

    pub fn stop() {
        with_bridge(|bridge, _| {
            let center = NSNotificationCenter::defaultCenter();
            let end_name = NSString::from_str("AVPlayerItemDidPlayToEndTimeNotification");
            // SAFETY: Pausing, removing observers, and clearing item on main thread.
            unsafe {
                center.removeObserver_name_object(&bridge.delegate, Some(&end_name), None);
                ITEM_ENDED.store(false, Ordering::Relaxed);
                let _: () = msg_send![&bridge.player, pause];
                let nil: *const AnyObject = std::ptr::null();
                let _: () = msg_send![&bridge.player, replaceCurrentItemWithPlayerItem: nil];
            }
            bridge.picker.setHidden(true);
        });
    }

    pub fn status() -> AirPlayStatus {
        let Some(st) = with_bridge(|bridge, _| {
            // SAFETY: Documented read-only AVPlayer / AVPlayerItem getters on main thread.
            unsafe {
                let time: CMTime = msg_send![&bridge.player, currentTime];
                let position = time.seconds().unwrap_or(0.0);
                let tcs: isize = msg_send![&bridge.player, timeControlStatus];
                let playing = tcs == 2;
                let buffering = tcs == 1;
                let item: Option<Retained<AnyObject>> = msg_send![&bridge.player, currentItem];
                let mut duration = 0.0;
                let mut error = None;
                if let Some(item) = item {
                    let dur: CMTime = msg_send![&item, duration];
                    duration = dur.seconds().unwrap_or(0.0);
                    let item_status: isize = msg_send![&item, status];
                    if item_status == 2 {
                        let err: Option<Retained<NSError>> = msg_send![&item, error];
                        error = Some(
                            err.map(|e| e.localizedDescription().to_string())
                                .unwrap_or_else(|| "AirPlay playback failed".to_string()),
                        );
                    }
                }
                let ended = ITEM_ENDED.swap(false, Ordering::Relaxed);
                AirPlayStatus {
                    position,
                    duration,
                    playing,
                    buffering,
                    ended,
                    error,
                }
            }
        }) else {
            return AirPlayStatus::default();
        };
        st
    }
}

#[cfg(not(target_os = "macos"))]
mod stub {
    use gpui_kit::{Bounds, Pixels};

    use super::AirPlayStatus;

    pub fn open_picker(_anchor: Bounds<Pixels>) {}

    pub fn load(
        _source: &str,
        _headers: &[(String, String)],
        _start_seconds: f64,
        _autoplay: bool,
        _volume: f32,
        _muted: bool,
    ) -> Result<(), String> {
        Err("Native AirPlay is only available on macOS".to_string())
    }

    pub fn play() {}
    pub fn pause() {}
    pub fn seek(_seconds: f64) {}
    pub fn set_volume(_volume: f32) {}
    pub fn set_muted(_muted: bool) {}
    pub fn stop() {}
    pub fn status() -> AirPlayStatus {
        AirPlayStatus::default()
    }
}

#[cfg(target_os = "macos")]
use mac as imp;
#[cfg(not(target_os = "macos"))]
use stub as imp;

pub fn open_picker(anchor: Bounds<Pixels>) {
    imp::open_picker(anchor);
}

pub fn load(
    source: &str,
    headers: &[(String, String)],
    start_seconds: f64,
    autoplay: bool,
    volume: f32,
    muted: bool,
) -> Result<(), String> {
    imp::load(source, headers, start_seconds, autoplay, volume, muted)
}

pub fn play() {
    imp::play();
}

pub fn pause() {
    imp::pause();
}

pub fn seek(seconds: f64) {
    imp::seek(seconds);
}

pub fn set_volume(volume: f32) {
    imp::set_volume(volume);
}

pub fn set_muted(muted: bool) {
    imp::set_muted(muted);
}

pub fn stop() {
    imp::stop();
}

pub fn status() -> AirPlayStatus {
    imp::status()
}
