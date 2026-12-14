//! Process-tree lifetime and resource limits.
//!
//! A [`JobObject`] owns a group of child processes so that killing or dropping the handle ends
//! the whole tree (the direct child **and** every grandchild it spawned: `rustc`, linkers,
//! test binaries, helper engines), even if the parent exits abruptly.
//!
//! - On Windows this wraps a Win32 Job Object (`CreateJobObjectW`, `SetInformationJobObject`
//!   with `JobObjectExtendedLimitInformation` and `JobObjectBasicUIRestrictions`,
//!   `AssignProcessToJobObject`, `TerminateJobObject`).
//! - Elsewhere it tracks assigned process ids and sends `SIGKILL` to each process group
//!   (`kill -KILL -- -<pid>`, falling back to the single pid), matching the same API so callers
//!   compile identically on every platform (AGENTS rule 4).

use std::fmt;
use std::process::{Child, Command};

/// Resource, lifetime and UI limits applied to a [`JobObject`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JobLimits {
    /// Terminate every process in the job when the [`JobObject`] is dropped
    /// (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`).
    pub kill_on_close: bool,
    /// Whole-job committed memory ceiling in bytes (`JOB_OBJECT_LIMIT_JOB_MEMORY`).
    pub memory_bytes: Option<usize>,
    /// Maximum simultaneous active processes in the job (`JOB_OBJECT_LIMIT_ACTIVE_PROCESS`).
    pub max_processes: Option<u32>,
    /// Apply `JobObjectBasicUIRestrictions` (desktop, clipboard, system parameters, display
    /// settings, global atoms, exit-windows, and external USER handles).
    pub ui_restrictions: bool,
}

impl JobLimits {
    /// Lifetime-only preset: close the handle to terminate the whole child tree.
    pub const fn kill_on_close() -> JobLimits {
        JobLimits {
            kill_on_close: true,
            memory_bytes: None,
            max_processes: None,
            ui_restrictions: false,
        }
    }
}

/// Structured error returned by [`JobObject`] operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobError {
    /// Machine-readable cause: `invalid_limit`, `create_failed`, `limits_failed`,
    /// `ui_restrictions_failed`, `open_process_failed`, `assign_failed`, or `terminate_failed`.
    pub code: &'static str,
    pub message: String,
    /// The OS error code, when available.
    pub os_code: Option<u32>,
}

impl fmt::Display for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(c) = self.os_code {
            write!(f, " (OS error {c})")?;
        }
        Ok(())
    }
}

impl std::error::Error for JobError {}

/// Prepares a [`Command`] so that on Unix it starts in a process group of its own (so
/// [`JobObject::terminate`] can signal the whole tree with `-<pid>`). No-op on Windows, where
/// job membership is inherited automatically by child processes.
pub fn prepare_command(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    {
        let _ = cmd;
    }
}

fn validate_limits(limits: JobLimits) -> Result<(), JobError> {
    if limits.memory_bytes == Some(0) {
        return Err(JobError {
            code: "invalid_limit",
            message: "memory_bytes must be greater than zero when set".into(),
            os_code: None,
        });
    }
    if limits.max_processes == Some(0) {
        return Err(JobError {
            code: "invalid_limit",
            message: "max_processes must be greater than zero when set".into(),
            os_code: None,
        });
    }
    Ok(())
}

/// RAII handle to an OS job object (Windows) or tracked process-group set (non-Windows).
pub struct JobObject {
    #[cfg(windows)]
    inner: windows::WinJob,
    #[cfg(not(windows))]
    inner: unix::UnixJob,
}

impl fmt::Debug for JobObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JobObject").finish_non_exhaustive()
    }
}

impl JobObject {
    /// Creates a job configured with `limits`.
    pub fn new(limits: JobLimits) -> Result<JobObject, JobError> {
        validate_limits(limits)?;
        #[cfg(windows)]
        {
            Ok(JobObject { inner: windows::WinJob::new(limits)? })
        }
        #[cfg(not(windows))]
        {
            Ok(JobObject { inner: unix::UnixJob::new(limits) })
        }
    }

    /// Assigns a spawned child process (and its future descendants) to this job.
    pub fn assign_child(&self, child: &Child) -> Result<(), JobError> {
        self.inner.assign_child(child)
    }

    /// Assigns an existing process by id to this job.
    pub fn assign_pid(&self, pid: u32) -> Result<(), JobError> {
        self.inner.assign_pid(pid)
    }

    /// Assigns a raw Win32 process handle (e.g. a freshly created suspended child) directly to
    /// this job without a PID lookup race.
    #[cfg(windows)]
    pub(crate) fn assign_raw_handle(&self, process: *mut std::ffi::c_void) -> Result<(), JobError> {
        self.inner.assign_raw_handle(process)
    }

    /// Terminates every process currently in this job with `exit_code`.
    pub fn terminate(&self, exit_code: u32) -> Result<(), JobError> {
        self.inner.terminate(exit_code)
    }
}

#[cfg(windows)]
mod windows {
    use super::{JobError, JobLimits};
    use crate::kernel32;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    /// `JobObjectBasicUIRestrictions` information class.
    const JOB_OBJECT_BASIC_UI_RESTRICTIONS: u32 = 4;
    /// `JobObjectExtendedLimitInformation` information class.
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: u32 = 9;

    const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
    const JOB_OBJECT_LIMIT_JOB_MEMORY: u32 = 0x0000_0200;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

    /// Restrict handles, clipboard read/write, system parameters, display settings, global atoms,
    /// desktop creation/switching, and exit-windows.
    const UI_RESTRICTIONS_ALL: u32 =
        0x0000_0001 | 0x0000_0002 | 0x0000_0004 | 0x0000_0008 | 0x0000_0010 | 0x0000_0020 | 0x0000_0040 | 0x0000_0080;

    /// Rights required by `AssignProcessToJobObject`.
    const PROCESS_TERMINATE: u32 = 0x0001;
    const PROCESS_SET_QUOTA: u32 = 0x0100;

    #[repr(C)]
    #[derive(Default)]
    pub(super) struct IoCounters {
        pub read_operation_count: u64,
        pub write_operation_count: u64,
        pub other_operation_count: u64,
        pub read_transfer_count: u64,
        pub write_transfer_count: u64,
        pub other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    pub(super) struct JobObjectBasicLimitInformation {
        pub per_process_user_time_limit: i64,
        pub per_job_user_time_limit: i64,
        pub limit_flags: u32,
        pub minimum_working_set_size: usize,
        pub maximum_working_set_size: usize,
        pub active_process_limit: u32,
        pub affinity: usize,
        pub priority_class: u32,
        pub scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    pub(super) struct JobObjectExtendedLimitInformation {
        pub basic_limit_information: JobObjectBasicLimitInformation,
        pub io_info: IoCounters,
        pub process_memory_limit: usize,
        pub job_memory_limit: usize,
        pub peak_process_memory_used: usize,
        pub peak_job_memory_used: usize,
    }

    #[repr(C)]
    #[derive(Default)]
    pub(super) struct JobObjectBasicUiRestrictions {
        pub ui_restrictions_class: u32,
    }

    pub(super) struct WinJob {
        handle: *mut c_void,
    }

    // SAFETY: A Win32 job handle is an OS-synchronized kernel object; operations on it are
    // thread-safe kernel calls, and `CloseHandle` only runs in `Drop` with exclusive `&mut self`.
    unsafe impl Send for WinJob {}
    // SAFETY: Same as `Send`: Win32 job handles are synchronized by the kernel.
    unsafe impl Sync for WinJob {}

    impl WinJob {
        pub(super) fn new(limits: JobLimits) -> Result<WinJob, JobError> {
            // SAFETY: null security attributes and null name create an unnamed job with default
            // security; a null return is checked immediately.
            let handle = unsafe { kernel32::CreateJobObjectW(std::ptr::null_mut(), std::ptr::null()) };
            if handle.is_null() {
                // SAFETY: reads the calling thread's last-error value; no preconditions.
                let code = unsafe { kernel32::GetLastError() };
                return Err(JobError {
                    code: "create_failed",
                    message: "CreateJobObjectW failed".into(),
                    os_code: Some(code),
                });
            }
            // Wrap immediately so any later failure closes the handle in Drop.
            let job = WinJob { handle };

            let mut ext = JobObjectExtendedLimitInformation::default();
            if limits.kill_on_close {
                ext.basic_limit_information.limit_flags |= JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            }
            if let Some(bytes) = limits.memory_bytes {
                ext.basic_limit_information.limit_flags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
                ext.job_memory_limit = bytes;
            }
            if let Some(max) = limits.max_processes {
                ext.basic_limit_information.limit_flags |= JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
                ext.basic_limit_information.active_process_limit = max;
            }
            if ext.basic_limit_information.limit_flags != 0 {
                // SAFETY: `job.handle` is a valid job handle, and `ext` matches the documented
                // `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` layout and size for class 9.
                let ok = unsafe {
                    kernel32::SetInformationJobObject(
                        job.handle,
                        JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                        (&ext as *const JobObjectExtendedLimitInformation).cast(),
                        size_of::<JobObjectExtendedLimitInformation>() as u32,
                    )
                };
                if ok == 0 {
                    // SAFETY: reads the calling thread's last-error value; no preconditions.
                    let code = unsafe { kernel32::GetLastError() };
                    return Err(JobError {
                        code: "limits_failed",
                        message: "SetInformationJobObject (extended limits) failed".into(),
                        os_code: Some(code),
                    });
                }
            }

            if limits.ui_restrictions {
                let ui = JobObjectBasicUiRestrictions { ui_restrictions_class: UI_RESTRICTIONS_ALL };
                // SAFETY: `job.handle` is a valid job handle, and `ui` matches the documented
                // `JOBOBJECT_BASIC_UI_RESTRICTIONS` layout and size for class 4.
                let ok = unsafe {
                    kernel32::SetInformationJobObject(
                        job.handle,
                        JOB_OBJECT_BASIC_UI_RESTRICTIONS,
                        (&ui as *const JobObjectBasicUiRestrictions).cast(),
                        size_of::<JobObjectBasicUiRestrictions>() as u32,
                    )
                };
                if ok == 0 {
                    // SAFETY: reads the calling thread's last-error value; no preconditions.
                    let code = unsafe { kernel32::GetLastError() };
                    return Err(JobError {
                        code: "ui_restrictions_failed",
                        message: "SetInformationJobObject (UI restrictions) failed".into(),
                        os_code: Some(code),
                    });
                }
            }

            Ok(job)
        }

        pub(super) fn assign_raw_handle(&self, proc_handle: *mut c_void) -> Result<(), JobError> {
            // SAFETY: `self.handle` is a live job handle and caller passes a live process handle.
            let ok = unsafe { kernel32::AssignProcessToJobObject(self.handle, proc_handle) };
            if ok == 0 {
                // SAFETY: reads the calling thread's last-error value; no preconditions.
                let code = unsafe { kernel32::GetLastError() };
                return Err(JobError {
                    code: "assign_failed",
                    message: "AssignProcessToJobObject failed for process handle".into(),
                    os_code: Some(code),
                });
            }
            Ok(())
        }

        pub(super) fn assign_child(&self, child: &Child) -> Result<(), JobError> {
            let proc_handle = child.as_raw_handle();
            // SAFETY: `self.handle` is a live job handle and `proc_handle` is a live process
            // handle owned by `child` for the duration of this borrow.
            let ok = unsafe { kernel32::AssignProcessToJobObject(self.handle, proc_handle) };
            if ok == 0 {
                // SAFETY: reads the calling thread's last-error value; no preconditions.
                let code = unsafe { kernel32::GetLastError() };
                return Err(JobError {
                    code: "assign_failed",
                    message: format!("AssignProcessToJobObject failed for child pid {}", child.id()),
                    os_code: Some(code),
                });
            }
            Ok(())
        }

        pub(super) fn assign_pid(&self, pid: u32) -> Result<(), JobError> {
            // SAFETY: plain OpenProcess call with the exact rights required by
            // AssignProcessToJobObject; null is checked immediately.
            let proc_handle = unsafe { kernel32::OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
            if proc_handle.is_null() {
                // SAFETY: reads the calling thread's last-error value; no preconditions.
                let code = unsafe { kernel32::GetLastError() };
                return Err(JobError {
                    code: "open_process_failed",
                    message: format!("OpenProcess failed for pid {pid}"),
                    os_code: Some(code),
                });
            }
            // SAFETY: both `self.handle` and `proc_handle` are valid kernel handles; `proc_handle`
            // is closed unconditionally right after the call.
            let (ok, err) = unsafe {
                let ok = kernel32::AssignProcessToJobObject(self.handle, proc_handle);
                let err = if ok == 0 { kernel32::GetLastError() } else { 0 };
                kernel32::CloseHandle(proc_handle);
                (ok, err)
            };
            if ok == 0 {
                return Err(JobError {
                    code: "assign_failed",
                    message: format!("AssignProcessToJobObject failed for pid {pid}"),
                    os_code: Some(err),
                });
            }
            Ok(())
        }

        pub(super) fn terminate(&self, exit_code: u32) -> Result<(), JobError> {
            // SAFETY: `self.handle` is a live job handle; exit_code is a plain u32.
            let ok = unsafe { kernel32::TerminateJobObject(self.handle, exit_code) };
            if ok == 0 {
                // SAFETY: reads the calling thread's last-error value; no preconditions.
                let code = unsafe { kernel32::GetLastError() };
                return Err(JobError {
                    code: "terminate_failed",
                    message: "TerminateJobObject failed".into(),
                    os_code: Some(code),
                });
            }
            Ok(())
        }
    }

    impl Drop for WinJob {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                // SAFETY: `self.handle` is owned exclusively by this `WinJob` and closed once.
                unsafe {
                    kernel32::CloseHandle(self.handle);
                }
                self.handle = std::ptr::null_mut();
            }
        }
    }
}

#[cfg(not(windows))]
mod unix {
    use super::{JobError, JobLimits};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    pub(super) struct UnixJob {
        kill_on_close: bool,
        pids: Mutex<Vec<u32>>,
        terminated: AtomicBool,
    }

    fn kill_group(pid: u32) {
        // Kill the whole process group (-pid); fall back to the single pid if not a group leader.
        let group = Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !group.is_ok_and(|s| s.success()) {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    impl UnixJob {
        pub(super) fn new(limits: JobLimits) -> UnixJob {
            UnixJob {
                kill_on_close: limits.kill_on_close,
                pids: Mutex::new(Vec::new()),
                terminated: AtomicBool::new(false),
            }
        }

        pub(super) fn assign_child(&self, child: &Child) -> Result<(), JobError> {
            self.assign_pid(child.id())
        }

        pub(super) fn assign_pid(&self, pid: u32) -> Result<(), JobError> {
            if self.terminated.load(Ordering::SeqCst) {
                kill_group(pid);
                return Ok(());
            }
            let mut pids = self.pids.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !pids.contains(&pid) {
                pids.push(pid);
            }
            Ok(())
        }

        pub(super) fn terminate(&self, _exit_code: u32) -> Result<(), JobError> {
            self.terminated.store(true, Ordering::SeqCst);
            let pids = {
                let guard = self.pids.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.clone()
            };
            for pid in pids {
                kill_group(pid);
            }
            Ok(())
        }
    }

    impl Drop for UnixJob {
        fn drop(&mut self) {
            if self.kill_on_close && !self.terminated.load(Ordering::SeqCst) {
                let _ = self.terminate(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_resource_limits() {
        let e = JobObject::new(JobLimits { memory_bytes: Some(0), ..JobLimits::default() }).unwrap_err();
        assert_eq!(e.code, "invalid_limit");
        let e = JobObject::new(JobLimits { max_processes: Some(0), ..JobLimits::default() }).unwrap_err();
        assert_eq!(e.code, "invalid_limit");
    }

    #[test]
    fn creates_jobs_with_memory_process_and_ui_limits() {
        let _kill = JobObject::new(JobLimits::kill_on_close()).expect("kill_on_close job");
        let _mem = JobObject::new(JobLimits { memory_bytes: Some(256 * 1024 * 1024), ..JobLimits::default() }).expect("memory_bytes job");
        let _procs = JobObject::new(JobLimits { max_processes: Some(4), ..JobLimits::default() }).expect("max_processes job");
        let _ui = JobObject::new(JobLimits { ui_restrictions: true, ..JobLimits::default() }).expect("ui_restrictions job");
        let _all = JobObject::new(JobLimits {
            kill_on_close: true,
            memory_bytes: Some(256 * 1024 * 1024),
            max_processes: Some(4),
            ui_restrictions: true,
        })
        .expect("combined limits job");
    }

    #[cfg(windows)]
    #[test]
    fn windows_struct_layouts_match_win32_abi() {
        let expected_ext = if cfg!(target_pointer_width = "64") { 144 } else { 112 };
        assert_eq!(std::mem::size_of::<windows::JobObjectExtendedLimitInformation>(), expected_ext);
        assert_eq!(std::mem::size_of::<windows::JobObjectBasicUiRestrictions>(), 4);
    }

    /// Spawns a parent process assigned to a `JobObject` with `kill_on_close: true`, waits until
    /// it spawns a grandchild (which inherits job membership), drops the `JobObject`, and verifies
    /// that **both** the parent and the grandchild terminate.
    #[cfg(windows)]
    #[test]
    fn dropping_kill_on_close_job_terminates_parent_and_grandchild() {
        use std::io::{BufRead, BufReader, Write};
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};

        // Parent blocks on stdin until AFTER it is assigned to the job, then spawns a sleeping
        // grandchild (which atomically inherits job membership), prints the grandchild's PID, and
        // stays alive until killed by the job closing.
        let script = "$null = [Console]::In.ReadLine(); \
            $gc = Start-Process -FilePath powershell.exe -ArgumentList '-NoProfile','-NonInteractive','-Command','Start-Sleep -Seconds 60' -WindowStyle Hidden -PassThru; \
            [Console]::Out.WriteLine($gc.Id); \
            [Console]::Out.Flush(); \
            Start-Sleep -Seconds 60";
        let mut parent = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn parent powershell");

        let parent_pid = parent.id();
        let job = JobObject::new(JobLimits::kill_on_close()).expect("create kill_on_close job");
        job.assign_child(&parent).expect("assign parent to job");

        // Release parent now that it is inside the job.
        {
            let mut stdin = parent.stdin.take().expect("parent stdin");
            stdin.write_all(b"go\n").expect("signal parent");
            stdin.flush().expect("flush stdin");
        }

        let stdout = parent.stdout.take().expect("parent stdout");
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line).expect("read grandchild pid");
        let grandchild_pid: u32 = line.trim().parse().expect("parse grandchild pid");

        assert!(crate::process_is_running(parent_pid), "parent {parent_pid} should still be running");
        assert!(crate::process_is_running(grandchild_pid), "grandchild {grandchild_pid} should still be running");

        // Dropping the job closes its handle -> KILL_ON_JOB_CLOSE ends both processes.
        drop(job);

        let deadline = Instant::now() + Duration::from_secs(30);
        while crate::process_is_running(parent_pid) || crate::process_is_running(grandchild_pid) {
            if Instant::now() >= deadline {
                let _ = parent.kill();
                panic!(
                    "processes survived JobObject drop: parent_alive={} grandchild_alive={}",
                    crate::process_is_running(parent_pid),
                    crate::process_is_running(grandchild_pid)
                );
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = parent.wait();
    }
}
