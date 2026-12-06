//! Opening Playhead at login. macOS keeps the answer (System Settings › Login Items), so the
//! switch in Settings › General asks it each time rather than storing its own.

/// Where Playhead stands with the system's login items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum LoginItem {
    Off,
    On,
    /// Turned on, waiting for approval in System Settings › Login Items.
    NeedsApproval,
    /// Not an installed app (a development build), or a system without login items.
    Unavailable,
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};

    use super::LoginItem;

    // SMAppService lives in ServiceManagement (macOS 13 and later).
    #[link(name = "ServiceManagement", kind = "framework")]
    extern "C" {}

    fn main_app_service() -> Option<Retained<AnyObject>> {
        let class = AnyClass::get(c"SMAppService")?;
        unsafe { msg_send![class, mainAppService] }
    }

    pub fn status() -> LoginItem {
        let Some(service) = main_app_service() else {
            return LoginItem::Unavailable;
        };
        let status: isize = unsafe { msg_send![&*service, status] };
        match status {
            1 => LoginItem::On,
            2 => LoginItem::NeedsApproval,
            0 => LoginItem::Off,
            _ => LoginItem::Unavailable,
        }
    }

    pub fn set(on: bool) -> bool {
        let Some(service) = main_app_service() else {
            return false;
        };
        let error: *mut *mut AnyObject = std::ptr::null_mut();
        unsafe {
            if on {
                msg_send![&*service, registerAndReturnError: error]
            } else {
                msg_send![&*service, unregisterAndReturnError: error]
            }
        }
    }
}

/// Asks the system whether Playhead opens at login.
pub fn status() -> LoginItem {
    #[cfg(target_os = "macos")]
    return mac::status();
    #[cfg(not(target_os = "macos"))]
    LoginItem::Unavailable
}

/// Adds Playhead to the login items or takes it off; false when the system refused.
pub fn set(on: bool) -> bool {
    #[cfg(target_os = "macos")]
    return mac::set(on);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on;
        false
    }
}
