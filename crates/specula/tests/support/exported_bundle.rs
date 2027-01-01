//! What the tests of an exported bundle share: the `specula` command under test, a short temporary
//! folder, and a launch of the standalone runtime that holds it to no listening TCP port.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub fn specula_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_specula"))
}

pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        // Keep paths short on Windows so module linker command lines stay well under limits.
        let dir = std::env::temp_dir().join(format!("sp8-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        TempDir(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Spawns a standalone executable, monitors OS TCP listeners while it runs to guarantee 0 bound
/// listening TCP ports, and returns `(exit_code, stderr_text)`.
pub fn run_standalone_and_assert_zero_tcp(exe: &Path, cwd: &Path, args: &[&str]) -> (i32, String) {
    let mut child = Command::new(exe)
        .current_dir(cwd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("failed to spawn {}: {e}", exe.display()));
    let pid = child.id();
    let started = Instant::now();
    let mut observed_ports: Vec<u16> = Vec::new();

    let status = loop {
        if let Ok(listeners) = specula_sys::net::tcp_listeners() {
            for (port, owner_pid) in listeners {
                if owner_pid == pid && !observed_ports.contains(&port) {
                    observed_ports.push(port);
                }
            }
        }
        if let Some(st) = child.try_wait().expect("try_wait child") {
            break st;
        }
        assert!(
            started.elapsed() < specula_core::HANG_BOUND,
            "standalone binary {} hung past HANG_BOUND",
            exe.display()
        );
        std::thread::sleep(Duration::from_millis(15));
    };

    let output = child.wait_with_output().expect("wait_with_output");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        observed_ports.is_empty(),
        "stripped binary {} MUST bind 0 TCP ports, but bound ports {:?}",
        exe.display(),
        observed_ports
    );
    (status.code().unwrap_or(-1), stderr)
}
