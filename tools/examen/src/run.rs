//! Running a step: a process whose whole output goes to a log as it is written, stopped with
//! what it started when it outlives its limit.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::testlog::Exit;
use specula_sys::job::{JobLimits, JobObject};

/// The repository's root: two folders above this crate.
pub fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.parent().and_then(Path::parent).unwrap_or(here).to_path_buf()
}

/// Where cargo builds: `CARGO_TARGET_DIR`, or the checkout's `target`.
pub fn target_dir() -> PathBuf {
    match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => root().join("target"),
    }
}

/// Resolves `path` against the current working directory when it is relative, without requiring
/// it to exist yet or introducing Windows `\\?\` verbatim prefixes.
pub fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    std::path::absolute(path)
        .or_else(|_| std::env::current_dir().map(|cwd| cwd.join(path)))
        .unwrap_or_else(|_| path.to_path_buf())
}

fn command(cmd: &[String], cwd: &Path, env: &[(&str, String)]) -> Command {
    let mut c = Command::new(&cmd[0]);
    c.args(&cmd[1..]).current_dir(cwd).stdin(Stdio::null());
    for (k, v) in env {
        c.env(k, v);
    }
    // A group of its own, so that stopping it stops the test binaries it started too.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c
}

/// Stops a process that outlived its limit, with what it started (by its own process id:
/// nothing else on the machine is touched). Returns immediately when `child` has already exited,
/// and bounds the OS killer helper so a stalled `taskkill` can never hang shutdown.
pub fn stop_tree(child: &mut Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    let pid = child.id().to_string();
    #[cfg(windows)]
    let killer = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    #[cfg(not(windows))]
    let killer = Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut stopped = false;
    if let Ok(mut k) = killer {
        let killer_until = Instant::now() + Duration::from_secs(5);
        loop {
            match k.try_wait() {
                Ok(Some(s)) => {
                    stopped = s.success();
                    break;
                }
                Ok(None) if Instant::now() >= killer_until => {
                    let _ = k.kill();
                    let _ = k.wait();
                    break;
                }
                Ok(None) => {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        let _ = k.kill();
                        let _ = k.wait();
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => break,
            }
        }
    }
    if !stopped {
        let _ = child.kill();
    }
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
}

/// Terminates a child process tree via its [`JobObject`] when attached, falling back to
/// [`stop_tree`] if no job was attached or the child did not exit promptly. Returns immediately
/// when `child` has already exited.
pub fn stop_with_job(child: &mut Child, job: Option<&JobObject>) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    if let Some(j) = job {
        if j.terminate(1).is_ok() {
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }
    stop_tree(child);
}

/// Waits for `child` until `limit` has passed since `started`.
fn wait(child: &mut Child, job: Option<&JobObject>, started: Instant, limit: Duration) -> Exit {
    loop {
        match child.try_wait() {
            // (A process ended by a signal has no code.)
            Ok(Some(status)) => return Exit::Code(status.code().unwrap_or(-1)),
            Ok(None) => {}
            Err(_) => return Exit::Code(-1),
        }
        if started.elapsed() >= limit {
            stop_with_job(child, job);
            return Exit::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// What a step's run gave.
pub struct Ran {
    pub exit: Exit,
    /// The whole log, read back.
    pub log: String,
    pub seconds: f64,
}

/// Runs `cmd` in `cwd` with its whole output going to `log` as it is written. A run past
/// `limit` is stopped. A command that cannot be started is a run that exited with 127, and its
/// log says why.
pub fn run(cmd: &[String], cwd: &Path, log: &Path, env: &[(&str, String)], limit: Duration) -> Ran {
    let started = Instant::now();
    let exit = match File::create(log).and_then(|f| Ok((f.try_clone()?, f))) {
        Ok((out, err)) => match command(cmd, cwd, env).stdout(out).stderr(err).spawn() {
            Ok(mut child) => {
                let job = JobObject::new(JobLimits::kill_on_close()).ok();
                let assigned = job.as_ref().filter(|j| j.assign_child(&child).is_ok());
                wait(&mut child, assigned, started, limit)
            }
            Err(e) => {
                let _ = std::fs::write(log, format!("could not start {:?}: {e}\n", cmd[0]));
                Exit::Code(127)
            }
        },
        Err(_) => Exit::Code(127),
    };
    let text = std::fs::read(log).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
    Ran { exit, log: text, seconds: started.elapsed().as_secs_f64() }
}

/// What `cmd` wrote to its standard output, with its exit code, or `None` when it could not be
/// started or did not end within `limit` (it is stopped then). Its standard error is dropped.
pub fn said(cmd: &[&str], cwd: &Path, limit: Duration) -> Option<(i32, Vec<u8>)> {
    let owned: Vec<String> = cmd.iter().map(|s| (*s).to_owned()).collect();
    let mut child = command(&owned, cwd, &[]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let job = JobObject::new(JobLimits::kill_on_close()).ok();
    let assigned = job.as_ref().filter(|j| j.assign_child(&child).is_ok());
    let mut pipe = child.stdout.take()?;
    // Read on a thread: a child that writes more than a pipe holds would never end otherwise.
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    });
    let exit = wait(&mut child, assigned, Instant::now(), limit);
    drop(job);
    match exit {
        Exit::Code(code) => reader.join().ok().map(|bytes| (code, bytes)),
        Exit::TimedOut => None,
    }
}

/// `said`, as text, when the command ended with 0.
pub fn said_text(cmd: &[&str], cwd: &Path, limit: Duration) -> Option<String> {
    match said(cmd, cwd, limit)? {
        (0, bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("examen-run-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn cargo(args: &[&str]) -> Vec<String> {
        std::iter::once("cargo").chain(args.iter().copied()).map(str::to_owned).collect()
    }

    #[test]
    fn a_runs_whole_output_is_in_its_log_with_its_exit_code() {
        let dir = scratch("log");
        let ran = run(&cargo(&["--version"]), &root(), &dir.join("v.log"), &[], Duration::from_secs(120));
        assert!(ran.exit.ok() && ran.log.starts_with("cargo "), "{:?}: {}", ran.exit, ran.log);
        // (Cargo answers an unknown command on its standard error: both streams are in the log.)
        let ran = run(&cargo(&["no-such-command-of-cargo"]), &root(), &dir.join("x.log"), &[], Duration::from_secs(120));
        assert!(matches!(ran.exit, Exit::Code(c) if c != 0) && ran.log.contains("no-such-command-of-cargo"), "{:?}: {}", ran.exit, ran.log);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_command_that_cannot_start_is_a_failed_run_that_says_why() {
        let dir = scratch("missing");
        let ran = run(&["examen-no-such-program".to_owned()], &root(), &dir.join("m.log"), &[], Duration::from_secs(5));
        assert_eq!(ran.exit, Exit::Code(127));
        assert!(ran.log.contains("could not start"), "{}", ran.log);
        assert!(said(&["examen-no-such-program"], &root(), Duration::from_secs(5)).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_a_command_said_is_read_whole() {
        let text = said_text(&["cargo", "--version"], &root(), Duration::from_secs(120)).expect("cargo runs: it is running this test");
        assert!(text.starts_with("cargo "), "{text}");
        // More than a pipe holds (64 KB): the workspace's own description of its packages. A
        // reader that waited for the process to end before reading would never see it end.
        let (code, bytes) = said(&["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"], &root(), Duration::from_secs(120)).expect("cargo metadata ended within its limit");
        assert!(code == 0 && bytes.len() > 65_536 && bytes.trim_ascii_end().ends_with(b"}"), "exit {code}, {} bytes", bytes.len());
    }

    /// What the waiter looks for among its arguments. To the test harness it is one more filter,
    /// which names no test.
    const WAITS: &str = "examen-run-waits-a-minute";

    /// Waits a minute when this test binary was started by [`waiter`], and at once otherwise.
    #[test]
    fn the_waiter_waits_when_asked() {
        if std::env::args().any(|a| a == WAITS) {
            std::thread::sleep(Duration::from_secs(60));
        }
    }

    /// A command that runs for a minute and needs nothing of the machine but this test binary:
    /// the binary itself, started again with the waiter's name as its filter and [`WAITS`].
    ///
    /// It was `ping -n 60 127.0.0.1` on Windows until 2026-12-17. `ping` ends at once with 1
    /// ("Unable to contact IP driver. General failure.") whenever it cannot open the IP driver,
    /// and the test below then read a step that had ended by itself, `Code(1)`, where it wanted
    /// one stopped at its limit: seventeen runs between 2026-12-14 and 2026-12-16, each with
    /// that one line in the log it left. Why the driver could not be opened in those runs was
    /// not found (`ping` answered from the same machine between them); the test no longer asks.
    /// A waiter that ended by itself would still fail the test, with `Code(0)`.
    fn waiter() -> Vec<String> {
        let exe = std::env::current_exe().expect("the test binary has a path");
        vec![exe.to_string_lossy().into_owned(), "run::tests::the_waiter_waits_when_asked".to_owned(), WAITS.to_owned(), "--test-threads=1".to_owned()]
    }

    /// A step past its limit is stopped, and the run says so.
    #[test]
    fn a_run_past_its_limit_is_stopped() {
        let dir = scratch("limit");
        let cmd = waiter();
        let wait: Vec<&str> = cmd.iter().map(String::as_str).collect();
        let started = Instant::now();
        let ran = run(&cmd, &root(), &dir.join("w.log"), &[], Duration::from_secs(1));
        assert_eq!(ran.exit, Exit::TimedOut, "the waiter's log: {}", ran.log);
        assert!(started.elapsed() < Duration::from_secs(45), "stopped, not waited for: {:?}", started.elapsed());
        assert!(said(&wait, &root(), Duration::from_secs(1)).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn absolute_path_resolves_relative_paths_and_keeps_absolute() {
        let rel = Path::new("target/examen-rel-check");
        let abs = absolute_path(rel);
        assert!(abs.is_absolute(), "expected absolute path, got {}", abs.display());
        assert!(abs.ends_with(Path::new("target").join("examen-rel-check")), "got {}", abs.display());
        assert_eq!(absolute_path(&abs), abs);
    }

    #[test]
    fn stop_tree_returns_immediately_for_exited_child() {
        let exe = std::env::current_exe().expect("test binary path");
        let mut child = Command::new(exe)
            .args(["run::tests::the_waiter_waits_when_asked", "--exact"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn test binary");
        let _ = child.wait();
        let started = Instant::now();
        stop_tree(&mut child);
        assert!(started.elapsed() < Duration::from_secs(2), "stop_tree on exited child took {:?}", started.elapsed());
    }
}
