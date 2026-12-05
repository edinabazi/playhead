//! CoreAudio and CoreFoundation declarations, and typed helpers for reading and writing
//! audio-object properties.

use std::ffi::c_void;
use std::ptr;

pub type OSStatus = i32;
pub type AudioObjectID = u32;
pub type AudioDeviceID = AudioObjectID;

pub const AUDIO_OBJECT_SYSTEM: AudioObjectID = 1;
pub const SCOPE_GLOBAL: u32 = u32::from_be_bytes(*b"glob");
pub const SCOPE_OUTPUT: u32 = u32::from_be_bytes(*b"outp");
const ELEMENT_MAIN: u32 = 0;

pub const PROP_DEFAULT_OUTPUT: u32 = u32::from_be_bytes(*b"dOut");
pub const PROP_DEVICES: u32 = u32::from_be_bytes(*b"dev#");
pub const PROP_NAME: u32 = u32::from_be_bytes(*b"lnam");
pub const PROP_STREAM_CONFIG: u32 = u32::from_be_bytes(*b"slay");
pub const PROP_NOMINAL_RATE: u32 = u32::from_be_bytes(*b"nsrt");
pub const PROP_AVAILABLE_RATES: u32 = u32::from_be_bytes(*b"nsr#");
pub const PROP_HOG_MODE: u32 = u32::from_be_bytes(*b"oink");
pub const PROP_TRANSPORT_TYPE: u32 = u32::from_be_bytes(*b"tran");
pub const PROP_STREAMS: u32 = u32::from_be_bytes(*b"stm#");
pub const PROP_PHYSICAL_FORMAT: u32 = u32::from_be_bytes(*b"pft ");
pub const PROP_AVAILABLE_PHYSICAL_FORMATS: u32 = u32::from_be_bytes(*b"pft#");

pub const AUDIO_FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
pub const AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;
pub const AUDIO_FORMAT_FLAG_IS_NON_MIXABLE: u32 = 1 << 6;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AudioObjectPropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct AudioValueRange {
    pub minimum: f64,
    pub maximum: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct AudioStreamBasicDescription {
    pub sample_rate: f64,
    pub format_id: u32,
    pub format_flags: u32,
    pub bytes_per_packet: u32,
    pub frames_per_packet: u32,
    pub bytes_per_frame: u32,
    pub channels_per_frame: u32,
    pub bits_per_channel: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct AudioStreamRangedDescription {
    pub format: AudioStreamBasicDescription,
    pub sample_rate_range: AudioValueRange,
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyDataSize(
        object_id: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_data_size: u32,
        qualifier_data: *const c_void,
        out_data_size: *mut u32,
    ) -> OSStatus;

    fn AudioObjectGetPropertyData(
        object_id: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_data_size: u32,
        qualifier_data: *const c_void,
        io_data_size: *mut u32,
        out_data: *mut c_void,
    ) -> OSStatus;

    fn AudioObjectSetPropertyData(
        object_id: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_data_size: u32,
        qualifier_data: *const c_void,
        in_data_size: u32,
        in_data: *const c_void,
    ) -> OSStatus;

    fn AudioObjectHasProperty(
        object_id: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
    ) -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringGetLength(the_string: *const c_void) -> isize;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFStringGetCString(
        the_string: *const c_void,
        buffer: *mut i8,
        buffer_size: isize,
        encoding: u32,
    ) -> u8;
    fn CFRelease(cf: *const c_void);
}

const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

pub fn addr(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        selector,
        scope,
        element: ELEMENT_MAIN,
    }
}

pub fn has(object: AudioObjectID, address: AudioObjectPropertyAddress) -> bool {
    unsafe { AudioObjectHasProperty(object, &address) != 0 }
}

/// Reads a fixed-size property. `T` must be the plain-data type CoreAudio stores there.
pub fn get<T: Copy + Default>(
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
) -> Option<T> {
    let mut value = T::default();
    let mut size = std::mem::size_of::<T>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &address,
            0,
            ptr::null(),
            &mut size,
            (&mut value as *mut T).cast(),
        )
    };
    (status == 0).then_some(value)
}

/// Reads an array property of `T`.
pub fn get_vec<T: Copy + Default>(
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
) -> Vec<T> {
    let mut size = 0u32;
    let status =
        unsafe { AudioObjectGetPropertyDataSize(object, &address, 0, ptr::null(), &mut size) };
    let count = size as usize / std::mem::size_of::<T>();
    if status != 0 || count == 0 {
        return Vec::new();
    }
    let mut values = vec![T::default(); count];
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &address,
            0,
            ptr::null(),
            &mut size,
            values.as_mut_ptr().cast(),
        )
    };
    if status != 0 {
        return Vec::new();
    }
    values.truncate(size as usize / std::mem::size_of::<T>());
    values
}

/// Reads a property's raw bytes (for variable-length structs such as `AudioBufferList`).
pub fn get_bytes(object: AudioObjectID, address: AudioObjectPropertyAddress) -> Vec<u8> {
    get_vec::<u8>(object, address)
}

pub fn set<T: Copy>(object: AudioObjectID, address: AudioObjectPropertyAddress, value: &T) -> bool {
    let status = unsafe {
        AudioObjectSetPropertyData(
            object,
            &address,
            0,
            ptr::null(),
            std::mem::size_of::<T>() as u32,
            (value as *const T).cast(),
        )
    };
    status == 0
}

/// Reads a CFString property and converts it, however long it is.
pub fn get_string(object: AudioObjectID, address: AudioObjectPropertyAddress) -> Option<String> {
    let mut cf_str: *const c_void = ptr::null();
    let mut size = std::mem::size_of::<*const c_void>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &address,
            0,
            ptr::null(),
            &mut size,
            (&mut cf_str as *mut *const c_void).cast(),
        )
    };
    if status != 0 || cf_str.is_null() {
        return None;
    }
    let capacity = unsafe {
        CFStringGetMaximumSizeForEncoding(CFStringGetLength(cf_str), CF_STRING_ENCODING_UTF8)
    }
    .max(0) as usize
        + 1;
    let mut buffer = vec![0i8; capacity];
    let ok = unsafe {
        CFStringGetCString(
            cf_str,
            buffer.as_mut_ptr(),
            capacity as isize,
            CF_STRING_ENCODING_UTF8,
        )
    };
    unsafe { CFRelease(cf_str) };
    if ok == 0 {
        return None;
    }
    let text = unsafe { std::ffi::CStr::from_ptr(buffer.as_ptr()) };
    text.to_str().ok().map(str::to_string)
}
