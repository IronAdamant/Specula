//! OS-level process isolation for untrusted native code mods (M6 Part 9).
//!
//! - **Windows:** launches a child process **suspended**, applies an OS isolation boundary
//!   (**AppContainer** zero-capability profile when available, or **Restricted Token** with
//!   `DISABLE_MAX_PRIVILEGE` + **Low Integrity Level** `S-1-16-4096`), attaches the suspended
//!   process to a [`crate::job::JobObject`] enforcing `kill_on_close`, committed memory ceiling,
//!   active process cap (`max_processes`), and `JobObjectBasicUIRestrictions`, restricts handle
//!   inheritance strictly to the 3 anonymous stdin/stdout/stderr pipes, and only then resumes the
//!   main thread (zero race window).
//! - **macOS / Linux (Part 13 carryover):** returns structured `unsupported` errors; portable
//!   untrusted mods use `specula-wasm` on every platform.

use std::fmt;
use std::fs::File;
use std::path::Path;

/// Active OS isolation tier enforced on a [`SandboxedChild`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsolationLevel {
    /// Windows zero-capability AppContainer + JobObject (blocks host filesystem reads/writes,
    /// registry, and network in addition to memory/process/UI limits).
    AppContainer,
    /// Windows Restricted Token (`DISABLE_MAX_PRIVILEGE`) + Low Integrity Level (`S-1-16-4096`)
    /// + JobObject (blocks writes to Medium/High integrity files, child spawning, UI hijacking,
    ///   and OOM).
    RestrictedLowIl,
    /// Platform without a native OS sandbox implementation yet.
    Unsupported,
}

impl IsolationLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            IsolationLevel::AppContainer => "appcontainer",
            IsolationLevel::RestrictedLowIl => "restricted_low_il",
            IsolationLevel::Unsupported => "unsupported",
        }
    }
}

/// Configuration for launching a [`SandboxedChild`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxConfig {
    /// Committed memory ceiling enforced by the OS JobObject (bytes).
    pub memory_bytes: usize,
    /// Maximum active processes allowed inside the job (set to `1` to block child spawning).
    pub max_processes: u32,
    /// Apply `JobObjectBasicUIRestrictions` (clipboard, desktop, display, USER handles).
    pub ui_restrictions: bool,
    /// When `true`, fail closed if AppContainer cannot be applied (do not fall back to
    /// Restricted Token + Low Integrity Level).
    pub require_appcontainer: bool,
    /// When `true`, skip attempting AppContainer and launch directly with Restricted Token +
    /// Low Integrity Level + JobObject (useful when the executable sits in a build folder without
    /// `ALL APPLICATION PACKAGES` read/execute ACLs).
    pub prefer_restricted_token: bool,
    /// Stable AppContainer profile name (e.g. `"Specula.ModHost"`).
    pub profile_name: String,
}

impl Default for SandboxConfig {
    fn default() -> SandboxConfig {
        SandboxConfig {
            memory_bytes: 128 * 1024 * 1024,
            max_processes: 1,
            ui_restrictions: true,
            require_appcontainer: false,
            prefer_restricted_token: false,
            profile_name: "Specula.ModHost".into(),
        }
    }
}

/// Structured error returned by [`SandboxedChild`] operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxError {
    /// Machine-readable cause: `unsupported`, `invalid_config`, `load_failed`, `no_symbol`,
    /// `pipe_failed`, `job_failed`, `token_failed`, `appcontainer_failed`, `spawn_failed`,
    /// `resume_failed`, `wait_failed`, or `kill_failed`.
    pub code: &'static str,
    pub message: String,
    pub os_code: Option<u32>,
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(c) = self.os_code {
            write!(f, " (OS code {c:#x})")?;
        }
        Ok(())
    }
}

impl std::error::Error for SandboxError {}

/// A running isolated child process with piped stdio and an owning [`crate::job::JobObject`].
///
/// Dropping `SandboxedChild` terminates the entire job and closes all OS handles.
pub struct SandboxedChild {
    #[cfg(windows)]
    inner: windows::WinSandboxedChild,
    #[cfg(not(windows))]
    _unsupported: (),
    stdin: Option<File>,
    stdout: Option<File>,
    stderr: Option<File>,
    pid: u32,
    isolation: IsolationLevel,
}

impl fmt::Debug for SandboxedChild {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SandboxedChild")
            .field("pid", &self.pid)
            .field("isolation", &self.isolation)
            .finish_non_exhaustive()
    }
}

impl SandboxedChild {
    /// Spawns `exe` with `args` under OS sandbox isolation and piped stdin/stdout/stderr.
    pub fn spawn(
        exe: &Path,
        args: &[String],
        cwd: Option<&Path>,
        cfg: &SandboxConfig,
    ) -> Result<SandboxedChild, SandboxError> {
        if cfg.memory_bytes == 0 {
            return Err(SandboxError {
                code: "invalid_config",
                message: "memory_bytes must be greater than zero".into(),
                os_code: None,
            });
        }
        if cfg.max_processes == 0 {
            return Err(SandboxError {
                code: "invalid_config",
                message: "max_processes must be greater than zero".into(),
                os_code: None,
            });
        }
        if cfg.require_appcontainer && cfg.prefer_restricted_token {
            return Err(SandboxError {
                code: "invalid_config",
                message: "require_appcontainer and prefer_restricted_token cannot both be true".into(),
                os_code: None,
            });
        }
        #[cfg(windows)]
        {
            let (inner, stdin, stdout, stderr, pid, isolation) = windows::spawn(exe, args, cwd, cfg)?;
            Ok(SandboxedChild {
                inner,
                stdin: Some(stdin),
                stdout: Some(stdout),
                stderr: Some(stderr),
                pid,
                isolation,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (exe, args, cwd);
            Err(SandboxError {
                code: "unsupported",
                message: "OS process sandboxing is wired on Windows only so far (macOS/Linux land in Part 13; use specula-wasm for cross-platform untrusted mods)".into(),
                os_code: None,
            })
        }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn isolation(&self) -> IsolationLevel {
        self.isolation
    }

    pub fn take_stdin(&mut self) -> Option<File> {
        self.stdin.take()
    }

    pub fn take_stdout(&mut self) -> Option<File> {
        self.stdout.take()
    }

    pub fn take_stderr(&mut self) -> Option<File> {
        self.stderr.take()
    }

    /// Returns `Ok(Some(exit_code))` if the child has exited, or `Ok(None)` if still running.
    pub fn try_wait(&mut self) -> Result<Option<i32>, SandboxError> {
        #[cfg(windows)]
        {
            self.inner.try_wait()
        }
        #[cfg(not(windows))]
        {
            Err(SandboxError {
                code: "unsupported",
                message: "sandboxed child unsupported on this platform".into(),
                os_code: None,
            })
        }
    }

    /// Blocks until the child process exits and returns its exit code.
    pub fn wait(&mut self) -> Result<i32, SandboxError> {
        #[cfg(windows)]
        {
            self.inner.wait()
        }
        #[cfg(not(windows))]
        {
            Err(SandboxError {
                code: "unsupported",
                message: "sandboxed child unsupported on this platform".into(),
                os_code: None,
            })
        }
    }

    /// Immediately terminates the child process and its entire job object.
    pub fn kill(&mut self) -> Result<(), SandboxError> {
        #[cfg(windows)]
        {
            self.inner.kill()
        }
        #[cfg(not(windows))]
        {
            Ok(())
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::{IsolationLevel, SandboxConfig, SandboxError};
    use crate::dynlib::Library;
    use crate::job::{JobLimits, JobObject};
    use crate::kernel32::{self, ProcessInformation, SecurityAttributes};
    use crate::wide;
    use std::ffi::c_void;
    use std::fs::File;
    use std::mem::size_of;
    use std::os::windows::io::FromRawHandle;
    use std::path::Path;
    use std::sync::OnceLock;

    const HANDLE_FLAG_INHERIT: u32 = 0x0000_0001;
    const STARTF_USESTDHANDLES: u32 = 0x0000_0100;
    const CREATE_SUSPENDED: u32 = 0x0000_0004;
    const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;

    const PROC_THREAD_ATTRIBUTE_HANDLE_LIST: usize = 0x0002_0002;
    const PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES: usize = 0x0002_0009;

    const TOKEN_ASSIGN_PRIMARY: u32 = 0x0001;
    const TOKEN_DUPLICATE: u32 = 0x0002;
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_ADJUST_DEFAULT: u32 = 0x0080;
    const DISABLE_MAX_PRIVILEGE: u32 = 0x0000_0001;
    const TOKEN_INTEGRITY_LEVEL: u32 = 25;
    const TOKEN_MANDATORY_POLICY: u32 = 27;
    const TOKEN_MANDATORY_POLICY_NO_WRITE_UP: u32 = 0x0000_0001;
    const SE_GROUP_INTEGRITY: u32 = 0x0000_0020;
    const SECURITY_MANDATORY_LOW_RID: u32 = 0x0000_1000;
    const ERROR_INVALID_PARAMETER: u32 = 87;

    const WAIT_OBJECT_0: u32 = 0;
    const INFINITE: u32 = 0xFFFF_FFFF;
    const HRESULT_ALREADY_EXISTS: i32 = 0x8007_00B7_u32 as i32;

    #[repr(C)]
    struct StartupInfoW {
        cb: u32,
        lp_reserved: *mut u16,
        lp_desktop: *mut u16,
        lp_title: *mut u16,
        dw_x: u32,
        dw_y: u32,
        dw_x_size: u32,
        dw_y_size: u32,
        dw_x_count_chars: u32,
        dw_y_count_chars: u32,
        dw_fill_attribute: u32,
        dw_flags: u32,
        w_show_window: u16,
        cb_reserved2: u16,
        lp_reserved2: *mut u8,
        h_std_input: *mut c_void,
        h_std_output: *mut c_void,
        h_std_error: *mut c_void,
    }

    impl Default for StartupInfoW {
        fn default() -> StartupInfoW {
            StartupInfoW {
                cb: size_of::<StartupInfoW>() as u32,
                lp_reserved: std::ptr::null_mut(),
                lp_desktop: std::ptr::null_mut(),
                lp_title: std::ptr::null_mut(),
                dw_x: 0,
                dw_y: 0,
                dw_x_size: 0,
                dw_y_size: 0,
                dw_x_count_chars: 0,
                dw_y_count_chars: 0,
                dw_fill_attribute: 0,
                dw_flags: 0,
                w_show_window: 0,
                cb_reserved2: 0,
                lp_reserved2: std::ptr::null_mut(),
                h_std_input: std::ptr::null_mut(),
                h_std_output: std::ptr::null_mut(),
                h_std_error: std::ptr::null_mut(),
            }
        }
    }

    #[repr(C)]
    struct StartupInfoExW {
        startup_info: StartupInfoW,
        lp_attribute_list: *mut c_void,
    }

    #[repr(C)]
    struct SecurityCapabilities {
        app_container_sid: *mut c_void,
        capabilities: *mut c_void,
        capability_count: u32,
        reserved: u32,
    }

    #[repr(C)]
    struct SidAndAttributes {
        sid: *mut c_void,
        attributes: u32,
    }

    #[repr(C)]
    struct TokenMandatoryLabel {
        label: SidAndAttributes,
    }

    type OpenProcessToken = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
    type CreateRestrictedToken = unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        *const c_void,
        u32,
        *const c_void,
        u32,
        *const c_void,
        *mut *mut c_void,
    ) -> i32;
    type ConvertStringSidToSidW = unsafe extern "system" fn(*const u16, *mut *mut c_void) -> i32;
    type GetLengthSid = unsafe extern "system" fn(*mut c_void) -> u32;
    type GetSidSubAuthorityCount = unsafe extern "system" fn(*mut c_void) -> *mut u8;
    type GetSidSubAuthority = unsafe extern "system" fn(*mut c_void, u32) -> *mut u32;
    type FreeSid = unsafe extern "system" fn(*mut c_void) -> *mut c_void;
    type GetTokenInformation = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32, *mut u32) -> i32;
    type SetTokenInformation = unsafe extern "system" fn(*mut c_void, u32, *const c_void, u32) -> i32;
    type CreateProcessAsUserW = unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        *mut u16,
        *const c_void,
        *const c_void,
        i32,
        u32,
        *const c_void,
        *const u16,
        *const c_void,
        *mut ProcessInformation,
    ) -> i32;
    type CreateAppContainerProfile = unsafe extern "system" fn(
        *const u16,
        *const u16,
        *const u16,
        *const c_void,
        u32,
        *mut *mut c_void,
    ) -> i32;
    type DeriveAppContainerSidFromAppContainerName =
        unsafe extern "system" fn(*const u16, *mut *mut c_void) -> i32;

    struct SandboxApi {
        _advapi32: Library,
        _userenv: Option<Library>,
        open_process_token: OpenProcessToken,
        create_restricted_token: CreateRestrictedToken,
        convert_string_sid: ConvertStringSidToSidW,
        get_length_sid: GetLengthSid,
        get_sid_sub_authority_count: GetSidSubAuthorityCount,
        get_sid_sub_authority: GetSidSubAuthority,
        free_sid: FreeSid,
        get_token_info: GetTokenInformation,
        set_token_info: SetTokenInformation,
        create_process_as_user: CreateProcessAsUserW,
        create_ac_profile: Option<CreateAppContainerProfile>,
        derive_ac_sid: Option<DeriveAppContainerSidFromAppContainerName>,
    }

    // SAFETY: holds process-global System32 DLL handles and immutable Win32 function pointers.
    unsafe impl Send for SandboxApi {}
    // SAFETY: Same as above.
    unsafe impl Sync for SandboxApi {}

    fn sym<T>(lib: &Library, name: &str) -> Result<T, SandboxError> {
        let ptr = lib.symbol(name).ok_or_else(|| SandboxError {
            code: "no_symbol",
            message: format!("{} is missing required export {name}", lib.name()),
            os_code: None,
        })?;
        // SAFETY: callers supply exact Win32 `extern "system" fn` signatures; `Library` lives
        // for the entire process inside a `'static` `OnceLock`.
        Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&ptr) })
    }

    fn api() -> Result<&'static SandboxApi, SandboxError> {
        static API: OnceLock<Result<SandboxApi, SandboxError>> = OnceLock::new();
        API.get_or_init(|| {
            let advapi32 = Library::open("advapi32.dll").map_err(|e| SandboxError {
                code: "load_failed",
                message: e.to_string(),
                os_code: e.os_code,
            })?;
            let userenv = Library::open("userenv.dll").ok();
            let create_ac_profile = userenv
                .as_ref()
                .and_then(|l| sym::<CreateAppContainerProfile>(l, "CreateAppContainerProfile").ok());
            let derive_ac_sid = userenv
                .as_ref()
                .and_then(|l| sym::<DeriveAppContainerSidFromAppContainerName>(l, "DeriveAppContainerSidFromAppContainerName").ok());
            Ok(SandboxApi {
                open_process_token: sym(&advapi32, "OpenProcessToken")?,
                create_restricted_token: sym(&advapi32, "CreateRestrictedToken")?,
                convert_string_sid: sym(&advapi32, "ConvertStringSidToSidW")?,
                get_length_sid: sym(&advapi32, "GetLengthSid")?,
                get_sid_sub_authority_count: sym(&advapi32, "GetSidSubAuthorityCount")?,
                get_sid_sub_authority: sym(&advapi32, "GetSidSubAuthority")?,
                free_sid: sym(&advapi32, "FreeSid")?,
                get_token_info: sym(&advapi32, "GetTokenInformation")?,
                set_token_info: sym(&advapi32, "SetTokenInformation")?,
                create_process_as_user: sym(&advapi32, "CreateProcessAsUserW")?,
                create_ac_profile,
                derive_ac_sid,
                _advapi32: advapi32,
                _userenv: userenv,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
    }

    fn last_err() -> u32 {
        // SAFETY: thread-local Win32 error query; no preconditions.
        unsafe { kernel32::GetLastError() }
    }

    /// RAII wrapper for a raw Win32 handle.
    struct OwnedHandle(*mut c_void);

    // SAFETY: Win32 handles are process-wide kernel references closed once in Drop.
    unsafe impl Send for OwnedHandle {}

    impl OwnedHandle {
        fn raw(&self) -> *mut c_void {
            self.0
        }

        fn into_file(self) -> File {
            let h = self.0;
            std::mem::forget(self);
            // SAFETY: transfers ownership of a valid pipe handle to `std::fs::File`.
            unsafe { File::from_raw_handle(h) }
        }
    }

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: closes a valid handle owned exclusively by this wrapper.
                unsafe { kernel32::CloseHandle(self.0) };
                self.0 = std::ptr::null_mut();
            }
        }
    }

    fn make_pipe(parent_reads: bool) -> Result<(OwnedHandle, OwnedHandle), SandboxError> {
        let sa = SecurityAttributes {
            n_length: size_of::<SecurityAttributes>() as u32,
            lp_security_descriptor: std::ptr::null_mut(),
            b_inherit_handle: 1,
        };
        let mut r = std::ptr::null_mut();
        let mut w = std::ptr::null_mut();
        // SAFETY: `sa` has valid size; `r` and `w` receive the newly created pipe handles.
        if unsafe { kernel32::CreatePipe(&mut r, &mut w, &sa, 0) } == 0 {
            return Err(SandboxError {
                code: "pipe_failed",
                message: "CreatePipe failed".into(),
                os_code: Some(last_err()),
            });
        }
        let read_h = OwnedHandle(r);
        let write_h = OwnedHandle(w);
        let (parent, child) = if parent_reads { (read_h, write_h) } else { (write_h, read_h) };
        // Ensure the parent end is NEVER inherited by the sandboxed child.
        // SAFETY: `parent.raw()` is a valid pipe handle created above.
        if unsafe { kernel32::SetHandleInformation(parent.raw(), HANDLE_FLAG_INHERIT, 0) } == 0 {
            return Err(SandboxError {
                code: "pipe_failed",
                message: "SetHandleInformation on parent pipe end failed".into(),
                os_code: Some(last_err()),
            });
        }
        Ok((parent, child))
    }

    /// Quotes a Windows command-line argument according to MSVCRT/CommandLineToArgvW rules.
    fn push_quoted_arg(out: &mut String, arg: &str) {
        if !out.is_empty() {
            out.push(' ');
        }
        let needs_quotes = arg.is_empty() || arg.chars().any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '"'));
        if !needs_quotes {
            out.push_str(arg);
            return;
        }
        out.push('"');
        let mut backslashes = 0usize;
        for ch in arg.chars() {
            if ch == '\\' {
                backslashes += 1;
            } else if ch == '"' {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            } else {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
        for _ in 0..(backslashes * 2) {
            out.push('\\');
        }
        out.push('"');
    }

    fn build_cmdline(exe: &Path, args: &[String]) -> Vec<u16> {
        let mut s = String::new();
        push_quoted_arg(&mut s, &exe.display().to_string());
        for a in args {
            push_quoted_arg(&mut s, a);
        }
        wide(&s)
    }

    /// Builds a minimal UTF-16 double-NUL-terminated environment block containing only
    /// `SystemRoot` and `WINDIR` so parent process secrets never leak into sandboxed children.
    fn build_minimal_env_block() -> Vec<u16> {
        let sys_root = std::env::var("SystemRoot")
            .ok()
            .filter(|v| !v.is_empty() && !v.contains('\0'))
            .unwrap_or_else(|| "C:\\Windows".to_owned());
        let mut block = Vec::new();
        for key in ["SystemRoot", "WINDIR"] {
            block.extend(format!("{key}={sys_root}").encode_utf16());
            block.push(0);
        }
        block.push(0);
        block
    }

    /// Queries the integrity RID of `token` (e.g. `0x1000` Low, `0x2000` Medium, `0x3000` High).
    fn token_integrity_rid(a: &SandboxApi, token: *mut c_void) -> Result<u32, SandboxError> {
        let mut needed: u32 = 0;
        // SAFETY: two-pass `GetTokenInformation(TokenIntegrityLevel)` size query.
        unsafe {
            (a.get_token_info)(token, TOKEN_INTEGRITY_LEVEL, std::ptr::null_mut(), 0, &mut needed);
        }
        if (needed as usize) < size_of::<TokenMandatoryLabel>() {
            return Err(SandboxError {
                code: "token_failed",
                message: "GetTokenInformation(TokenIntegrityLevel) size query failed".into(),
                os_code: Some(last_err()),
            });
        }
        let mut buf = vec![0u64; (needed as usize).div_ceil(size_of::<u64>())];
        let buf_len = (buf.len() * size_of::<u64>()) as u32;
        let mut returned: u32 = 0;
        // SAFETY: `buf` is 8-byte aligned and holds at least `needed` writable bytes.
        let ok = unsafe {
            (a.get_token_info)(
                token,
                TOKEN_INTEGRITY_LEVEL,
                buf.as_mut_ptr().cast(),
                buf_len,
                &mut returned,
            )
        };
        if ok == 0 || (returned as usize) < size_of::<TokenMandatoryLabel>() {
            return Err(SandboxError {
                code: "token_failed",
                message: "GetTokenInformation(TokenIntegrityLevel) failed".into(),
                os_code: Some(last_err()),
            });
        }
        // SAFETY: `buf` was populated with a valid `TOKEN_MANDATORY_LABEL` starting at offset 0.
        let sid = unsafe { (*buf.as_ptr().cast::<TokenMandatoryLabel>()).label.sid };
        if sid.is_null() {
            return Err(SandboxError {
                code: "token_failed",
                message: "TokenIntegrityLevel returned a null SID".into(),
                os_code: None,
            });
        }
        // SAFETY: `sid` points into `buf` and is a valid integrity SID returned by `GetTokenInformation`.
        let count_ptr = unsafe { (a.get_sid_sub_authority_count)(sid) };
        if count_ptr.is_null() {
            return Err(SandboxError {
                code: "token_failed",
                message: "GetSidSubAuthorityCount returned null".into(),
                os_code: None,
            });
        }
        // SAFETY: `count_ptr` is non-null and points to the SID's sub-authority count byte.
        let count = unsafe { *count_ptr };
        if count == 0 {
            return Err(SandboxError {
                code: "token_failed",
                message: "integrity SID has zero sub-authorities".into(),
                os_code: None,
            });
        }
        // SAFETY: `count - 1` is a valid sub-authority index for `sid`.
        let rid_ptr = unsafe { (a.get_sid_sub_authority)(sid, u32::from(count - 1)) };
        if rid_ptr.is_null() {
            return Err(SandboxError {
                code: "token_failed",
                message: "GetSidSubAuthority returned null".into(),
                os_code: None,
            });
        }
        // SAFETY: `rid_ptr` is non-null and points to the integrity RID `DWORD`.
        Ok(unsafe { *rid_ptr })
    }

    struct AttrList {
        buf: Vec<u64>,
    }

    impl AttrList {
        fn new(count: u32) -> Result<AttrList, SandboxError> {
            let mut size: usize = 0;
            // SAFETY: two-pass Win32 `InitializeProcThreadAttributeList` size query.
            unsafe {
                kernel32::InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &mut size);
            }
            if size == 0 {
                return Err(SandboxError {
                    code: "spawn_failed",
                    message: "InitializeProcThreadAttributeList returned 0 bytes".into(),
                    os_code: Some(last_err()),
                });
            }
            let mut buf = vec![0u64; size.div_ceil(size_of::<u64>())];
            // SAFETY: `buf` is 8-byte aligned and holds at least `size` writable bytes.
            if unsafe {
                kernel32::InitializeProcThreadAttributeList(buf.as_mut_ptr().cast(), count, 0, &mut size)
            } == 0
            {
                return Err(SandboxError {
                    code: "spawn_failed",
                    message: "InitializeProcThreadAttributeList failed".into(),
                    os_code: Some(last_err()),
                });
            }
            Ok(AttrList { buf })
        }

        fn as_mut_ptr(&mut self) -> *mut c_void {
            self.buf.as_mut_ptr().cast()
        }

        unsafe fn update(&mut self, attr: usize, val: *mut c_void, size: usize) -> Result<(), SandboxError> {
            // SAFETY: caller guarantees `val` remains valid until `CreateProcess*` finishes.
            if unsafe {
                kernel32::UpdateProcThreadAttribute(
                    self.as_mut_ptr(),
                    0,
                    attr,
                    val,
                    size,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(SandboxError {
                    code: "spawn_failed",
                    message: format!("UpdateProcThreadAttribute({attr:#x}) failed"),
                    os_code: Some(last_err()),
                });
            }
            Ok(())
        }
    }

    impl Drop for AttrList {
        fn drop(&mut self) {
            // SAFETY: initialized in `AttrList::new` and deleted once here.
            unsafe { kernel32::DeleteProcThreadAttributeList(self.as_mut_ptr()) };
        }
    }

    fn obtain_appcontainer_sid(a: &SandboxApi, profile_name: &str) -> Result<*mut c_void, SandboxError> {
        let (Some(create), Some(derive)) = (a.create_ac_profile, a.derive_ac_sid) else {
            return Err(SandboxError {
                code: "appcontainer_failed",
                message: "userenv.dll AppContainer APIs are unavailable on this Windows version".into(),
                os_code: None,
            });
        };
        let name_w = wide(profile_name);
        let disp_w = wide("Specula Sandboxed Mod Host");
        let desc_w = wide("Zero-capability AppContainer for untrusted Specula native mods");
        let mut sid: *mut c_void = std::ptr::null_mut();
        // SAFETY: creates or looks up a zero-capability AppContainer profile; `sid` is freed with `FreeSid`.
        let hr = unsafe {
            create(
                name_w.as_ptr(),
                disp_w.as_ptr(),
                desc_w.as_ptr(),
                std::ptr::null(),
                0,
                &mut sid,
            )
        };
        if hr == 0 && !sid.is_null() {
            return Ok(sid);
        }
        if hr == HRESULT_ALREADY_EXISTS {
            // SAFETY: derives existing AppContainer SID; freed with `FreeSid`.
            let hr2 = unsafe { derive(name_w.as_ptr(), &mut sid) };
            if hr2 == 0 && !sid.is_null() {
                return Ok(sid);
            }
            return Err(SandboxError {
                code: "appcontainer_failed",
                message: "DeriveAppContainerSidFromAppContainerName failed".into(),
                os_code: Some(hr2 as u32),
            });
        }
        Err(SandboxError {
            code: "appcontainer_failed",
            message: "CreateAppContainerProfile failed (often expected when already nested inside an AppContainer)".into(),
            os_code: Some(hr as u32),
        })
    }

    fn try_spawn_appcontainer(
        a: &'static SandboxApi,
        exe_w: &[u16],
        cmdline_base: &[u16],
        env_block: &[u16],
        cwd_ptr: *const u16,
        child_handles: &mut [*mut c_void; 3],
        profile_name: &str,
    ) -> Result<ProcessInformation, SandboxError> {
        let ac_sid = obtain_appcontainer_sid(a, profile_name)?;
        struct SidGuard(&'static SandboxApi, *mut c_void);
        impl Drop for SidGuard {
            fn drop(&mut self) {
                if !self.1.is_null() {
                    // SAFETY: SID returned by `CreateAppContainerProfile` / `DeriveAppContainerSidFromAppContainerName`.
                    unsafe { (self.0.free_sid)(self.1) };
                }
            }
        }
        let _sid_guard = SidGuard(a, ac_sid);

        let mut sec_caps = SecurityCapabilities {
            app_container_sid: ac_sid,
            capabilities: std::ptr::null_mut(),
            capability_count: 0,
            reserved: 0,
        };
        let mut attrs = AttrList::new(2)?;
        // SAFETY: `child_handles` and `sec_caps` remain alive until after `CreateProcessW` returns.
        unsafe {
            attrs.update(
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                child_handles.as_mut_ptr().cast(),
                size_of::<[*mut c_void; 3]>(),
            )?;
            attrs.update(
                PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
                (&mut sec_caps as *mut SecurityCapabilities).cast(),
                size_of::<SecurityCapabilities>(),
            )?;
        }

        let mut si = StartupInfoExW {
            startup_info: StartupInfoW {
                cb: size_of::<StartupInfoExW>() as u32,
                dw_flags: STARTF_USESTDHANDLES,
                h_std_input: child_handles[0],
                h_std_output: child_handles[1],
                h_std_error: child_handles[2],
                ..StartupInfoW::default()
            },
            lp_attribute_list: attrs.as_mut_ptr(),
        };
        let mut cmdline = cmdline_base.to_vec();
        let mut pi = ProcessInformation::default();
        let flags = CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT;

        // SAFETY: all pointers (`exe_w`, `cmdline`, `env_block`, `cwd_ptr`, `si`, `attrs`,
        // `sec_caps`, `child_handles`) stay valid across `CreateProcessW`.
        let ok = unsafe {
            kernel32::CreateProcessW(
                exe_w.as_ptr(),
                cmdline.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                flags,
                env_block.as_ptr().cast(),
                cwd_ptr,
                (&mut si as *mut StartupInfoExW).cast(),
                &mut pi,
            )
        };
        if ok == 0 {
            return Err(SandboxError {
                code: "appcontainer_failed",
                message: "CreateProcessW(AppContainer) failed".into(),
                os_code: Some(last_err()),
            });
        }
        Ok(pi)
    }

    fn spawn_restricted_low_il(
        a: &SandboxApi,
        exe_w: &[u16],
        cmdline_base: &[u16],
        env_block: &[u16],
        cwd_ptr: *const u16,
        child_handles: &mut [*mut c_void; 3],
    ) -> Result<ProcessInformation, SandboxError> {
        let mut cur_token: *mut c_void = std::ptr::null_mut();
        // SAFETY: `GetCurrentProcess` returns a pseudo-handle needing no close; requests rights
        // required to derive a primary restricted token.
        let ok = unsafe {
            (a.open_process_token)(
                kernel32::GetCurrentProcess(),
                TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT,
                &mut cur_token,
            )
        };
        if ok == 0 || cur_token.is_null() {
            return Err(SandboxError {
                code: "token_failed",
                message: "OpenProcessToken failed".into(),
                os_code: Some(last_err()),
            });
        }
        let cur_token = OwnedHandle(cur_token);

        let mut restricted: *mut c_void = std::ptr::null_mut();
        // SAFETY: strips all privileges (`DISABLE_MAX_PRIVILEGE`) into a new restricted token.
        let ok = unsafe {
            (a.create_restricted_token)(
                cur_token.raw(),
                DISABLE_MAX_PRIVILEGE,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                &mut restricted,
            )
        };
        if ok == 0 || restricted.is_null() {
            return Err(SandboxError {
                code: "token_failed",
                message: "CreateRestrictedToken failed".into(),
                os_code: Some(last_err()),
            });
        }
        let restricted = OwnedHandle(restricted);

        // Lower token integrity level to Low (`S-1-16-4096`) and fail closed on any error.
        // The only tolerated failure is `ERROR_INVALID_PARAMETER` when the parent process token
        // is ALREADY at or below Low Integrity (e.g. nested inside an existing sandbox).
        let low_sid_w = wide("S-1-16-4096");
        let mut low_sid: *mut c_void = std::ptr::null_mut();
        // SAFETY: `low_sid_w` is NUL-terminated UTF-16; returned SID is freed with `LocalFree`.
        if unsafe { (a.convert_string_sid)(low_sid_w.as_ptr(), &mut low_sid) } == 0 || low_sid.is_null() {
            return Err(SandboxError {
                code: "token_failed",
                message: "ConvertStringSidToSidW(S-1-16-4096) failed".into(),
                os_code: Some(last_err()),
            });
        }
        struct LocalMemGuard(*mut c_void);
        impl Drop for LocalMemGuard {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    // SAFETY: `self.0` was allocated by `ConvertStringSidToSidW` via `LocalAlloc`.
                    unsafe { kernel32::LocalFree(self.0) };
                }
            }
        }
        let _low_sid_guard = LocalMemGuard(low_sid);

        // SAFETY: `low_sid` is a valid SID allocated by `ConvertStringSidToSidW`.
        let sid_len = unsafe { (a.get_length_sid)(low_sid) };
        if sid_len == 0 {
            return Err(SandboxError {
                code: "token_failed",
                message: "GetLengthSid(S-1-16-4096) returned 0".into(),
                os_code: Some(last_err()),
            });
        }
        let hdr_len = size_of::<TokenMandatoryLabel>();
        let total_len = hdr_len.checked_add(sid_len as usize).ok_or_else(|| SandboxError {
            code: "token_failed",
            message: "Low Integrity TOKEN_MANDATORY_LABEL buffer size overflow".into(),
            os_code: None,
        })?;
        let total_len_u32 = u32::try_from(total_len).map_err(|_| SandboxError {
            code: "token_failed",
            message: "Low Integrity TOKEN_MANDATORY_LABEL exceeds u32 length".into(),
            os_code: None,
        })?;
        // Single 8-byte-aligned contiguous buffer holding `TokenMandatoryLabel` followed
        // immediately inline by the copied SID bytes (as required by `SetTokenInformation`).
        let mut tml_buf = vec![0u64; total_len.div_ceil(size_of::<u64>())];
        let base_ptr: *mut u8 = tml_buf.as_mut_ptr().cast();
        // SAFETY: `tml_buf` is 8-byte aligned with at least `hdr_len + sid_len` writable bytes;
        // `low_sid` has `sid_len` readable bytes; single-provenance `base_ptr` is used for both
        // writing the inline SID + header and passing the contiguous buffer to `SetTokenInformation`.
        let set_il_ok = unsafe {
            let inline_sid = base_ptr.add(hdr_len);
            std::ptr::copy_nonoverlapping(low_sid.cast::<u8>(), inline_sid, sid_len as usize);
            std::ptr::write(
                base_ptr.cast::<TokenMandatoryLabel>(),
                TokenMandatoryLabel {
                    label: SidAndAttributes {
                        sid: inline_sid.cast(),
                        attributes: SE_GROUP_INTEGRITY,
                    },
                },
            );
            (a.set_token_info)(
                restricted.raw(),
                TOKEN_INTEGRITY_LEVEL,
                base_ptr.cast(),
                total_len_u32,
            )
        };
        if set_il_ok == 0 {
            let err = last_err();
            let parent_already_low = err == ERROR_INVALID_PARAMETER
                && token_integrity_rid(a, cur_token.raw())
                    .is_ok_and(|rid| rid <= SECURITY_MANDATORY_LOW_RID);
            if !parent_already_low {
                return Err(SandboxError {
                    code: "token_failed",
                    message: "SetTokenInformation(TokenIntegrityLevel=Low) failed".into(),
                    os_code: Some(err),
                });
            }
        }
        // Explicitly enforce NO_WRITE_UP so a parent token with mandatory policy OFF cannot
        // weaken Low Integrity enforcement on the child. Setting `TokenMandatoryPolicy` (27)
        // requires `SeTcbPrivilege` on Windows, so when a non-elevated token returns
        // `ERROR_PRIVILEGE_NOT_HELD`, query `GetTokenInformation(TokenMandatoryPolicy)` and
        // fail closed unless `TOKEN_MANDATORY_POLICY_NO_WRITE_UP` is already active on the token.
        const ERROR_PRIVILEGE_NOT_HELD: u32 = 1314;
        let no_write_up: u32 = TOKEN_MANDATORY_POLICY_NO_WRITE_UP;
        // SAFETY: `TokenMandatoryPolicy` (27) takes a `TOKEN_MANDATORY_POLICY` (`u32` policy).
        let set_pol_ok = unsafe {
            (a.set_token_info)(
                restricted.raw(),
                TOKEN_MANDATORY_POLICY,
                (&no_write_up as *const u32).cast(),
                size_of::<u32>() as u32,
            )
        };
        if set_pol_ok == 0 {
            let err = last_err();
            let mut active_policy: u32 = 0;
            let mut ret_len: u32 = 0;
            // SAFETY: queries the `TOKEN_MANDATORY_POLICY` (`u32`) enforced on `restricted`.
            let get_pol_ok = unsafe {
                (a.get_token_info)(
                    restricted.raw(),
                    TOKEN_MANDATORY_POLICY,
                    (&mut active_policy as *mut u32).cast(),
                    size_of::<u32>() as u32,
                    &mut ret_len,
                )
            };
            let policy_already_enforced = err == ERROR_PRIVILEGE_NOT_HELD
                && get_pol_ok != 0
                && ret_len as usize >= size_of::<u32>()
                && (active_policy & TOKEN_MANDATORY_POLICY_NO_WRITE_UP) != 0;
            if !policy_already_enforced {
                return Err(SandboxError {
                    code: "token_failed",
                    message: "SetTokenInformation(TokenMandatoryPolicy=NO_WRITE_UP) failed and NO_WRITE_UP is not active on token".into(),
                    os_code: Some(err),
                });
            }
        }

        let mut attrs = AttrList::new(1)?;
        // SAFETY: `child_handles` outlives `CreateProcessAsUserW`.
        unsafe {
            attrs.update(
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                child_handles.as_mut_ptr().cast(),
                size_of::<[*mut c_void; 3]>(),
            )?;
        }

        let mut si = StartupInfoExW {
            startup_info: StartupInfoW {
                cb: size_of::<StartupInfoExW>() as u32,
                dw_flags: STARTF_USESTDHANDLES,
                h_std_input: child_handles[0],
                h_std_output: child_handles[1],
                h_std_error: child_handles[2],
                ..StartupInfoW::default()
            },
            lp_attribute_list: attrs.as_mut_ptr(),
        };
        let mut cmdline = cmdline_base.to_vec();
        let mut pi = ProcessInformation::default();
        let flags = CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT;

        // SAFETY: `restricted` is a live primary restricted token; all pointers (`exe_w`,
        // `cmdline`, `env_block`, `cwd_ptr`, `si`, `attrs`, `child_handles`) outlive the call.
        let ok = unsafe {
            (a.create_process_as_user)(
                restricted.raw(),
                exe_w.as_ptr(),
                cmdline.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                flags,
                env_block.as_ptr().cast(),
                cwd_ptr,
                (&mut si as *mut StartupInfoExW).cast(),
                &mut pi,
            )
        };
        if ok == 0 {
            return Err(SandboxError {
                code: "spawn_failed",
                message: "CreateProcessAsUserW(RestrictedLowIL) failed".into(),
                os_code: Some(last_err()),
            });
        }
        Ok(pi)
    }

    pub(super) struct WinSandboxedChild {
        job: JobObject,
        process: OwnedHandle,
    }

    impl WinSandboxedChild {
        pub(super) fn try_wait(&mut self) -> Result<Option<i32>, SandboxError> {
            // SAFETY: `self.process` is a valid process handle; wait of 0 ms polls state.
            let state = unsafe { kernel32::WaitForSingleObject(self.process.raw(), 0) };
            if state != WAIT_OBJECT_0 {
                return Ok(None);
            }
            let mut code: u32 = 0;
            // SAFETY: process has exited (signalled); reads its exit code.
            if unsafe { kernel32::GetExitCodeProcess(self.process.raw(), &mut code) } == 0 {
                return Err(SandboxError {
                    code: "wait_failed",
                    message: "GetExitCodeProcess failed".into(),
                    os_code: Some(last_err()),
                });
            }
            Ok(Some(code as i32))
        }

        pub(super) fn wait(&mut self) -> Result<i32, SandboxError> {
            // SAFETY: waits until child exits.
            let state = unsafe { kernel32::WaitForSingleObject(self.process.raw(), INFINITE) };
            if state != WAIT_OBJECT_0 {
                return Err(SandboxError {
                    code: "wait_failed",
                    message: "WaitForSingleObject on sandboxed child failed".into(),
                    os_code: Some(last_err()),
                });
            }
            let mut code: u32 = 0;
            // SAFETY: process is signalled; reads its exit code.
            if unsafe { kernel32::GetExitCodeProcess(self.process.raw(), &mut code) } == 0 {
                return Err(SandboxError {
                    code: "wait_failed",
                    message: "GetExitCodeProcess failed".into(),
                    os_code: Some(last_err()),
                });
            }
            Ok(code as i32)
        }

        pub(super) fn kill(&mut self) -> Result<(), SandboxError> {
            self.job.terminate(1).map_err(|e| SandboxError {
                code: "kill_failed",
                message: e.to_string(),
                os_code: e.os_code,
            })
        }
    }

    pub(super) fn spawn(
        exe: &Path,
        args: &[String],
        cwd: Option<&Path>,
        cfg: &SandboxConfig,
    ) -> Result<(WinSandboxedChild, File, File, File, u32, IsolationLevel), SandboxError> {
        let a = api()?;
        let job = JobObject::new(JobLimits {
            kill_on_close: true,
            memory_bytes: Some(cfg.memory_bytes),
            max_processes: Some(cfg.max_processes),
            ui_restrictions: cfg.ui_restrictions,
        })
        .map_err(|e| SandboxError {
            code: "job_failed",
            message: e.to_string(),
            os_code: e.os_code,
        })?;

        let (parent_stdin, child_stdin) = make_pipe(false)?;
        let (parent_stdout, child_stdout) = make_pipe(true)?;
        let (parent_stderr, child_stderr) = make_pipe(true)?;
        let mut child_handles = [child_stdin.raw(), child_stdout.raw(), child_stderr.raw()];

        let exe_w = wide(&exe.display().to_string());
        let cmdline_base = build_cmdline(exe, args);
        let env_block = build_minimal_env_block();
        let cwd_w = cwd.map(|p| wide(&p.display().to_string()));
        let cwd_ptr = cwd_w.as_ref().map_or(std::ptr::null(), |w| w.as_ptr());

        let (pi, isolation) = if cfg.prefer_restricted_token {
            let pi = spawn_restricted_low_il(a, &exe_w, &cmdline_base, &env_block, cwd_ptr, &mut child_handles)?;
            (pi, IsolationLevel::RestrictedLowIl)
        } else {
            match try_spawn_appcontainer(
                a,
                &exe_w,
                &cmdline_base,
                &env_block,
                cwd_ptr,
                &mut child_handles,
                &cfg.profile_name,
            ) {
                Ok(pi) => (pi, IsolationLevel::AppContainer),
                Err(err) if cfg.require_appcontainer => return Err(err),
                Err(_) => {
                    let pi =
                        spawn_restricted_low_il(a, &exe_w, &cmdline_base, &env_block, cwd_ptr, &mut child_handles)?;
                    (pi, IsolationLevel::RestrictedLowIl)
                }
            }
        };

        let proc_handle = OwnedHandle(pi.h_process);
        let thread_handle = OwnedHandle(pi.h_thread);

        // Close our copies of the child pipe ends immediately so EOF propagates cleanly.
        drop(child_stdin);
        drop(child_stdout);
        drop(child_stderr);

        // Assign the SUSPENDED child process to the JobObject BEFORE resuming it (zero race!).
        if let Err(e) = job.assign_raw_handle(proc_handle.raw()) {
            // SAFETY: kill the suspended child before returning error.
            unsafe { kernel32::TerminateProcess(proc_handle.raw(), 1) };
            return Err(SandboxError {
                code: "job_failed",
                message: e.to_string(),
                os_code: e.os_code,
            });
        }

        // SAFETY: `thread_handle` is the live primary thread of the suspended child.
        if unsafe { kernel32::ResumeThread(thread_handle.raw()) } == u32::MAX {
            let err = last_err();
            // SAFETY: kill the unresumed child on error.
            unsafe { kernel32::TerminateProcess(proc_handle.raw(), 1) };
            return Err(SandboxError {
                code: "resume_failed",
                message: "ResumeThread on sandboxed child failed".into(),
                os_code: Some(err),
            });
        }
        drop(thread_handle);

        Ok((
            WinSandboxedChild {
                job,
                process: proc_handle,
            },
            parent_stdin.into_file(),
            parent_stdout.into_file(),
            parent_stderr.into_file(),
            pi.dw_process_id,
            isolation,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use std::io::Read;

    #[test]
    fn rejects_zero_memory_or_process_limits() {
        let exe = Path::new("cmd.exe");
        let err = SandboxedChild::spawn(
            exe,
            &[],
            None,
            &SandboxConfig {
                memory_bytes: 0,
                ..SandboxConfig::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code, "invalid_config");

        let err = SandboxedChild::spawn(
            exe,
            &[],
            None,
            &SandboxConfig {
                max_processes: 0,
                ..SandboxConfig::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code, "invalid_config");
    }

    #[cfg(windows)]
    fn system_cmd() -> std::path::PathBuf {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        std::path::PathBuf::from(root).join("System32").join("cmd.exe")
    }

    #[cfg(windows)]
    #[test]
    fn spawns_isolated_child_with_piped_stdout_and_reports_isolation_level() {
        let mut child = SandboxedChild::spawn(
            &system_cmd(),
            &["/C".into(), "echo".into(), "specula_sandbox_ok".into()],
            None,
            &SandboxConfig {
                memory_bytes: 64 * 1024 * 1024,
                max_processes: 1,
                ui_restrictions: true,
                require_appcontainer: false,
                prefer_restricted_token: false,
                profile_name: "Specula.ModHost.Test".into(),
            },
        )
        .expect("spawn sandboxed cmd.exe");
        assert!(
            matches!(child.isolation(), IsolationLevel::AppContainer | IsolationLevel::RestrictedLowIl),
            "unexpected isolation level {:?}",
            child.isolation()
        );
        let mut out = String::new();
        child.take_stdout().unwrap().read_to_string(&mut out).unwrap();
        let code = child.wait().expect("wait");
        assert_eq!(code, 0);
        assert_eq!(out.trim(), "specula_sandbox_ok");
    }

    #[cfg(windows)]
    #[test]
    fn max_processes_one_blocks_child_spawning_and_kill_terminates_immediately() {
        // Attempt to spawn a nested `cmd.exe /C echo escaped` when max_processes == 1.
        let mut child = SandboxedChild::spawn(
            &system_cmd(),
            &["/C".into(), "cmd.exe".into(), "/C".into(), "echo".into(), "escaped".into()],
            None,
            &SandboxConfig {
                memory_bytes: 64 * 1024 * 1024,
                max_processes: 1,
                ui_restrictions: true,
                require_appcontainer: false,
                prefer_restricted_token: true,
                profile_name: "Specula.ModHost.Test".into(),
            },
        )
        .expect("spawn nested test");
        let mut out = String::new();
        child.take_stdout().unwrap().read_to_string(&mut out).unwrap();
        let _ = child.wait();
        assert!(!out.contains("escaped"), "max_processes=1 must prevent child from spawning sub-processes, got: {out:?}");

        // Verify kill() terminates a long-running blocked child cleanly.
        let mut waiter = SandboxedChild::spawn(
            &system_cmd(),
            &["/C".into(), "pause".into()],
            None,
            &SandboxConfig {
                memory_bytes: 64 * 1024 * 1024,
                max_processes: 1,
                ui_restrictions: true,
                require_appcontainer: false,
                prefer_restricted_token: true,
                profile_name: "Specula.ModHost.Test".into(),
            },
        )
        .expect("spawn blocked child");
        let pid = waiter.pid();
        assert!(crate::process_is_running(pid));
        waiter.kill().expect("kill sandboxed job");
        let _ = waiter.wait();
        assert!(!crate::process_is_running(pid));
    }

    #[cfg(windows)]
    #[test]
    fn parent_environment_secrets_do_not_leak_to_sandboxed_child() {
        const SECRET_KEY: &str = "SPECULA_SANDBOX_SECRET_TEST";
        const SECRET_VAL: &str = "should_not_leak_9f3c2a";
        std::env::set_var(SECRET_KEY, SECRET_VAL);

        for prefer_restricted_token in [false, true] {
            let mut child = SandboxedChild::spawn(
                &system_cmd(),
                &["/C".into(), "echo".into(), format!("%{SECRET_KEY}%")],
                None,
                &SandboxConfig {
                    memory_bytes: 64 * 1024 * 1024,
                    max_processes: 1,
                    ui_restrictions: true,
                    require_appcontainer: false,
                    prefer_restricted_token,
                    profile_name: "Specula.ModHost.Test".into(),
                },
            )
            .expect("spawn env isolation check");
            let mut out = String::new();
            child.take_stdout().unwrap().read_to_string(&mut out).unwrap();
            let code = child.wait().expect("wait");
            assert_eq!(code, 0);
            assert!(
                !out.contains(SECRET_VAL),
                "parent env secret leaked into sandboxed child (prefer_restricted_token={prefer_restricted_token}): {out:?}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn restricted_low_il_enforces_low_integrity_token() {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let whoami = std::path::PathBuf::from(root).join("System32").join("whoami.exe");
        let mut child = SandboxedChild::spawn(
            &whoami,
            &["/groups".into()],
            None,
            &SandboxConfig {
                memory_bytes: 64 * 1024 * 1024,
                max_processes: 1,
                ui_restrictions: true,
                require_appcontainer: false,
                prefer_restricted_token: true,
                profile_name: "Specula.ModHost.Test".into(),
            },
        )
        .expect("spawn whoami under RestrictedLowIl");
        assert_eq!(child.isolation(), IsolationLevel::RestrictedLowIl);
        let mut out = String::new();
        child.take_stdout().unwrap().read_to_string(&mut out).unwrap();
        let code = child.wait().expect("wait whoami");
        assert_eq!(code, 0, "whoami /groups exited with {code}, stdout: {out:?}");
        assert!(
            out.contains("S-1-16-4096") || out.contains("S-1-16-0"),
            "expected Low (S-1-16-4096) or Untrusted (S-1-16-0) mandatory integrity label, got:\n{out}"
        );
    }
}
