//! Safe Windows FFI wrappers for `ISteamUserStats`, `ISteamRemoteStorage`, and `ISteamInput`.

use std::ffi::{c_char, c_void, CStr};

use super::loader::{InputVtable, RemoteStorageVtable, SteamRawApi, UserStatsVtable};
use super::{RawAnalogActionData, RawDigitalActionData};
use crate::error::{
    SteamError, SteamErrorCode, MAX_CLOUD_FILES, MAX_CLOUD_FILE_BYTES, MAX_CONTROLLERS,
    MAX_NAME_LEN,
};

/// Reads a bounded NUL-terminated UTF-8 C string returned by Steamworks.
///
/// # Safety
/// `ptr` must either be null or point to a valid NUL-terminated C string readable up to
/// its NUL byte (or `max_len` bytes).
unsafe fn read_bounded_c_str(ptr: *const c_char, max_len: usize) -> Result<String, SteamError> {
    if ptr.is_null() {
        return Err(SteamError::new(SteamErrorCode::ApiCallFailed, "Steam API returned null C string"));
    }
    let mut bytes = Vec::new();
    for i in 0..=max_len {
        // SAFETY: caller guarantees `ptr` is readable up to its NUL byte; bounded by `max_len`.
        let b = unsafe { *(ptr.cast::<u8>().add(i)) };
        if b == 0 {
            return String::from_utf8(bytes).map_err(|_| {
                SteamError::new(SteamErrorCode::InvalidUtf8, "Steam API returned non-UTF-8 C string")
            });
        }
        if i == max_len {
            return Err(SteamError::new(
                SteamErrorCode::SizeExceeded,
                format!("Steam API C string exceeded {max_len} bytes without NUL terminator"),
            ));
        }
        bytes.push(b);
    }
    unreachable!("loop terminates on NUL or max_len")
}

fn api_bool(ok: bool, msg: impl Into<String>) -> Result<(), SteamError> {
    if ok { Ok(()) } else { Err(SteamError::new(SteamErrorCode::ApiCallFailed, msg)) }
}

fn sanitize_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

impl SteamRawApi {
    // ---- ISteamUserStats ----

    fn user_stats_iface(&self) -> Result<(&UserStatsVtable, *mut c_void), SteamError> {
        let vt = self.user_stats.as_ref().map_err(Clone::clone)?;
        // SAFETY: versioned accessor takes no arguments and returns opaque `ISteamUserStats*`.
        let iface = unsafe { (vt.accessor)() };
        if iface.is_null() {
            return Err(SteamError::new(SteamErrorCode::InterfaceUnavailable, "ISteamUserStats accessor returned null"));
        }
        Ok((vt, iface))
    }

    pub(crate) fn request_current_stats(&self) -> Result<bool, SteamError> {
        let (vt, iface) = self.user_stats_iface()?;
        match vt.request_current_stats {
            // SAFETY: `iface` is non-null from `vt.accessor`.
            Some(f) => Ok(unsafe { f(iface) != 0 }),
            None => Ok(true),
        }
    }

    pub(crate) fn set_achievement(&self, id: &CStr) -> Result<(), SteamError> {
        let (vt, iface) = self.user_stats_iface()?;
        // SAFETY: `iface` is non-null and `id` is a valid NUL-terminated C string.
        api_bool(unsafe { (vt.set_achievement)(iface, id.as_ptr()) != 0 }, format!("SetAchievement({id:?}) returned false"))
    }

    pub(crate) fn clear_achievement(&self, id: &CStr) -> Result<(), SteamError> {
        let (vt, iface) = self.user_stats_iface()?;
        // SAFETY: `iface` is non-null and `id` is a valid NUL-terminated C string.
        api_bool(unsafe { (vt.clear_achievement)(iface, id.as_ptr()) != 0 }, format!("ClearAchievement({id:?}) returned false"))
    }

    pub(crate) fn get_achievement(&self, id: &CStr) -> Result<bool, SteamError> {
        let (vt, iface) = self.user_stats_iface()?;
        let mut achieved = 0u8;
        // SAFETY: `iface` is non-null, `id` is NUL-terminated, `achieved` is a writable u8.
        let ok = unsafe { (vt.get_achievement)(iface, id.as_ptr(), &mut achieved) != 0 };
        api_bool(ok, format!("GetAchievement({id:?}) returned false")).map(|()| achieved != 0)
    }

    pub(crate) fn set_stat_i32(&self, name: &CStr, value: i32) -> Result<(), SteamError> {
        let (vt, iface) = self.user_stats_iface()?;
        // SAFETY: `iface` is non-null and `name` is NUL-terminated.
        api_bool(unsafe { (vt.set_stat_i32)(iface, name.as_ptr(), value) != 0 }, format!("SetStatInt32({name:?}, {value}) returned false"))
    }

    pub(crate) fn get_stat_i32(&self, name: &CStr) -> Result<i32, SteamError> {
        let (vt, iface) = self.user_stats_iface()?;
        let mut value = 0i32;
        // SAFETY: `iface` is non-null, `name` is NUL-terminated, `value` is a writable i32.
        let ok = unsafe { (vt.get_stat_i32)(iface, name.as_ptr(), &mut value) != 0 };
        api_bool(ok, format!("GetStatInt32({name:?}) returned false")).map(|()| value)
    }

    pub(crate) fn store_stats(&self) -> Result<(), SteamError> {
        let (vt, iface) = self.user_stats_iface()?;
        // SAFETY: `iface` is non-null from `vt.accessor`.
        api_bool(unsafe { (vt.store_stats)(iface) != 0 }, "StoreStats returned false")
    }

    // ---- ISteamRemoteStorage ----

    fn remote_storage_iface(&self) -> Result<(&RemoteStorageVtable, *mut c_void), SteamError> {
        let vt = self.remote_storage.as_ref().map_err(Clone::clone)?;
        // SAFETY: versioned accessor takes no arguments and returns `ISteamRemoteStorage*`.
        let iface = unsafe { (vt.accessor)() };
        if iface.is_null() {
            return Err(SteamError::new(SteamErrorCode::InterfaceUnavailable, "ISteamRemoteStorage accessor returned null"));
        }
        Ok((vt, iface))
    }

    pub(crate) fn is_cloud_enabled_for_account(&self) -> Result<bool, SteamError> {
        let (vt, iface) = self.remote_storage_iface()?;
        // SAFETY: `iface` is non-null.
        Ok(unsafe { (vt.is_cloud_enabled_for_account)(iface) != 0 })
    }

    pub(crate) fn is_cloud_enabled_for_app(&self) -> Result<bool, SteamError> {
        let (vt, iface) = self.remote_storage_iface()?;
        // SAFETY: `iface` is non-null.
        Ok(unsafe { (vt.is_cloud_enabled_for_app)(iface) != 0 })
    }

    pub(crate) fn file_write(&self, name: &CStr, data: &[u8], len: i32) -> Result<(), SteamError> {
        let (vt, iface) = self.remote_storage_iface()?;
        static EMPTY: u8 = 0;
        let ptr = if data.is_empty() { (&EMPTY as *const u8).cast::<c_void>() } else { data.as_ptr().cast::<c_void>() };
        // SAFETY: `iface` is non-null, `name` is NUL-terminated, `ptr` is readable for `len` bytes.
        api_bool(unsafe { (vt.file_write)(iface, name.as_ptr(), ptr, len) != 0 }, format!("FileWrite({name:?}) returned false"))
    }

    pub(crate) fn file_exists(&self, name: &CStr) -> Result<bool, SteamError> {
        let (vt, iface) = self.remote_storage_iface()?;
        // SAFETY: `iface` is non-null and `name` is NUL-terminated.
        Ok(unsafe { (vt.file_exists)(iface, name.as_ptr()) != 0 })
    }

    pub(crate) fn get_file_size(&self, name: &CStr) -> Result<u64, SteamError> {
        let (vt, iface) = self.remote_storage_iface()?;
        // SAFETY: `iface` is non-null and `name` is NUL-terminated.
        let size = unsafe { (vt.get_file_size)(iface, name.as_ptr()) };
        if size < 0 {
            return Err(SteamError::new(SteamErrorCode::ApiCallFailed, format!("GetFileSize({name:?}) returned {size}")));
        }
        Ok(size as u64)
    }

    pub(crate) fn file_read(&self, name: &CStr) -> Result<Vec<u8>, SteamError> {
        let (vt, iface) = self.remote_storage_iface()?;
        // SAFETY: `iface` is non-null and `name` is NUL-terminated.
        if unsafe { (vt.file_exists)(iface, name.as_ptr()) } == 0 {
            return Err(SteamError::new(SteamErrorCode::NotFound, format!("cloud file {name:?} does not exist")));
        }
        // SAFETY: `iface` is non-null and `name` is NUL-terminated.
        let size = unsafe { (vt.get_file_size)(iface, name.as_ptr()) };
        if size < 0 {
            return Err(SteamError::new(SteamErrorCode::ApiCallFailed, format!("GetFileSize({name:?}) returned {size}")));
        }
        let size_usize = size as usize;
        if size_usize > MAX_CLOUD_FILE_BYTES {
            return Err(SteamError::new(
                SteamErrorCode::SizeExceeded,
                format!("cloud file {name:?} is {size_usize} bytes (maximum {MAX_CLOUD_FILE_BYTES})"),
            ));
        }
        if size_usize == 0 {
            return Ok(Vec::new());
        }
        let mut buf = vec![0u8; size_usize];
        // SAFETY: `iface` is non-null, `name` is NUL-terminated, `buf` is writable for `size` bytes.
        let read = unsafe { (vt.file_read)(iface, name.as_ptr(), buf.as_mut_ptr().cast(), size) };
        if read < 0 || (read as usize) > buf.len() {
            return Err(SteamError::new(SteamErrorCode::ApiCallFailed, format!("FileRead({name:?}) returned invalid count {read}")));
        }
        buf.truncate(read as usize);
        Ok(buf)
    }

    pub(crate) fn file_delete(&self, name: &CStr) -> Result<bool, SteamError> {
        let (vt, iface) = self.remote_storage_iface()?;
        // SAFETY: `iface` is non-null and `name` is NUL-terminated.
        Ok(unsafe { (vt.file_delete)(iface, name.as_ptr()) != 0 })
    }

    pub(crate) fn list_files(&self) -> Result<Vec<(String, u64)>, SteamError> {
        let (vt, iface) = self.remote_storage_iface()?;
        // SAFETY: `iface` is non-null.
        let raw_count = unsafe { (vt.get_file_count)(iface) };
        if raw_count < 0 {
            return Err(SteamError::new(SteamErrorCode::ApiCallFailed, format!("GetFileCount returned {raw_count}")));
        }
        let count = (raw_count as usize).min(MAX_CLOUD_FILES);
        let mut out = Vec::with_capacity(count);
        for idx in 0..count {
            let mut size = 0i32;
            // SAFETY: `iface` is non-null, `size` is a writable i32; Steam mutex is held while copying.
            let ptr = unsafe { (vt.get_file_name_and_size)(iface, idx as i32, &mut size) };
            // SAFETY: `ptr` is null-checked and bounded to `MAX_NAME_LEN`.
            let name = unsafe { read_bounded_c_str(ptr, MAX_NAME_LEN)? };
            out.push((name, size.max(0) as u64));
        }
        Ok(out)
    }

    pub(crate) fn get_quota(&self) -> Result<(u64, u64), SteamError> {
        let (vt, iface) = self.remote_storage_iface()?;
        let (mut total, mut available) = (0u64, 0u64);
        // SAFETY: `iface` is non-null; `total` and `available` are writable u64s.
        let ok = unsafe { (vt.get_quota)(iface, &mut total, &mut available) != 0 };
        api_bool(ok, "GetQuota returned false").map(|()| (total, available))
    }

    // ---- ISteamInput ----

    fn input_iface(&self) -> Result<(&InputVtable, *mut c_void), SteamError> {
        let vt = self.input.as_ref().map_err(Clone::clone)?;
        // SAFETY: versioned accessor takes no arguments and returns `ISteamInput*`.
        let iface = unsafe { (vt.accessor)() };
        if iface.is_null() {
            return Err(SteamError::new(SteamErrorCode::InterfaceUnavailable, "ISteamInput accessor returned null"));
        }
        Ok((vt, iface))
    }

    pub(crate) fn input_init(&self, explicit_run_frame: bool) -> Result<(), SteamError> {
        let (vt, iface) = self.input_iface()?;
        // SAFETY: `iface` is non-null; second arg is bool-as-u8.
        api_bool(unsafe { (vt.init)(iface, u8::from(explicit_run_frame)) != 0 }, "ISteamInput::Init returned false")
    }

    pub(crate) fn input_shutdown(&self) -> Result<(), SteamError> {
        let (vt, iface) = self.input_iface()?;
        // SAFETY: `iface` is non-null.
        let _ = unsafe { (vt.shutdown)(iface) };
        Ok(())
    }

    pub(crate) fn input_run_frame(&self) -> Result<(), SteamError> {
        let (vt, iface) = self.input_iface()?;
        // SAFETY: `iface` is non-null; reserved flag is 0 per Valve docs.
        unsafe { (vt.run_frame)(iface, 0) };
        Ok(())
    }

    pub(crate) fn get_connected_controllers(&self) -> Result<Vec<u64>, SteamError> {
        let (vt, iface) = self.input_iface()?;
        let mut handles = [0u64; MAX_CONTROLLERS];
        // SAFETY: `iface` is non-null and `handles` has capacity `STEAM_INPUT_MAX_COUNT` (16).
        let raw_count = unsafe { (vt.get_connected_controllers)(iface, handles.as_mut_ptr()) };
        if raw_count < 0 {
            return Err(SteamError::new(SteamErrorCode::ApiCallFailed, format!("GetConnectedControllers returned {raw_count}")));
        }
        let count = (raw_count as usize).min(MAX_CONTROLLERS);
        Ok(handles[..count].iter().copied().filter(|&h| h != 0).collect())
    }

    pub(crate) fn get_action_set_handle(&self, name: &CStr) -> Result<u64, SteamError> {
        let (vt, iface) = self.input_iface()?;
        // SAFETY: `iface` is non-null and `name` is NUL-terminated.
        Ok(unsafe { (vt.get_action_set_handle)(iface, name.as_ptr()) })
    }

    pub(crate) fn activate_action_set(&self, controller: u64, set: u64) -> Result<(), SteamError> {
        let (vt, iface) = self.input_iface()?;
        // SAFETY: `iface` is non-null; handles are plain u64 identifiers.
        unsafe { (vt.activate_action_set)(iface, controller, set) };
        Ok(())
    }

    pub(crate) fn get_digital_action_handle(&self, name: &CStr) -> Result<u64, SteamError> {
        let (vt, iface) = self.input_iface()?;
        // SAFETY: `iface` is non-null and `name` is NUL-terminated.
        Ok(unsafe { (vt.get_digital_action_handle)(iface, name.as_ptr()) })
    }

    pub(crate) fn get_digital_action_data(&self, controller: u64, action: u64) -> Result<RawDigitalActionData, SteamError> {
        let (vt, iface) = self.input_iface()?;
        // SAFETY: `iface` is non-null; returns plain 2-byte `#[repr(C)]` POD struct.
        Ok(unsafe { (vt.get_digital_action_data)(iface, controller, action) })
    }

    pub(crate) fn get_analog_action_handle(&self, name: &CStr) -> Result<u64, SteamError> {
        let (vt, iface) = self.input_iface()?;
        // SAFETY: `iface` is non-null and `name` is NUL-terminated.
        Ok(unsafe { (vt.get_analog_action_handle)(iface, name.as_ptr()) })
    }

    pub(crate) fn get_analog_action_data(&self, controller: u64, action: u64) -> Result<RawAnalogActionData, SteamError> {
        let (vt, iface) = self.input_iface()?;
        // SAFETY: `iface` is non-null; returns plain 16-byte `#[repr(C)]` POD struct.
        let mut raw = unsafe { (vt.get_analog_action_data)(iface, controller, action) };
        raw.x = sanitize_f32(raw.x);
        raw.y = sanitize_f32(raw.y);
        Ok(raw)
    }
}
