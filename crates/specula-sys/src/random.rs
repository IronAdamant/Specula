//! Cryptographically secure random bytes from the operating system, plus constant-time byte
//! comparison (AGENTS.md rule 12: cryptography is never hand-rolled).
//!
//! - On Windows this runtime-loads `bcrypt.dll` from `System32` ([`crate::dynlib::Library::open`])
//!   and calls `BCryptGenRandom` with `BCRYPT_USE_SYSTEM_PREFERRED_RNG`.
//! - On Unix it reads from `/dev/urandom`.
//! - Elsewhere it returns a structured `unsupported` error.

use std::fmt;

/// Why the OS could not supply random bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RandomError {
    /// `unsupported`, `load_failed`, `no_symbol`, or `rng_failed`.
    pub code: &'static str,
    pub message: String,
    /// OS NTSTATUS / errno / Win32 error code when available.
    pub os_code: Option<u32>,
}

impl fmt::Display for RandomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(c) = self.os_code {
            write!(f, " (OS code {c:#x})")?;
        }
        Ok(())
    }
}

impl std::error::Error for RandomError {}

/// Fills `buf` with cryptographically secure random bytes from the operating system.
pub fn fill(buf: &mut [u8]) -> Result<(), RandomError> {
    if buf.is_empty() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        windows::fill(buf)
    }
    #[cfg(unix)]
    {
        unix::fill(buf)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = buf;
        Err(RandomError {
            code: "unsupported",
            message: "OS CSPRNG is not implemented on this platform yet".into(),
            os_code: None,
        })
    }
}

/// Returns `N` cryptographically secure random bytes from the operating system.
pub fn bytes<const N: usize>() -> Result<[u8; N], RandomError> {
    let mut out = [0u8; N];
    fill(&mut out)?;
    Ok(out)
}

/// Constant-time equality comparison for secret/digest byte slices.
///
/// Returns `false` if lengths differ; when lengths match, inspects every byte without
/// short-circuiting so timing does not leak prefix matches.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

#[cfg(windows)]
mod windows {
    use super::RandomError;
    use crate::dynlib::Library;
    use std::ffi::c_void;
    use std::sync::OnceLock;

    /// `NTSTATUS BCryptGenRandom(BCRYPT_ALG_HANDLE, PUCHAR pbBuffer, ULONG cbBuffer, ULONG dwFlags)`.
    type BCryptGenRandom = unsafe extern "system" fn(*mut c_void, *mut u8, u32, u32) -> i32;
    /// Use the OS-preferred RNG algorithm without opening an algorithm provider handle.
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;

    fn rng_fn() -> Result<BCryptGenRandom, RandomError> {
        static LIB: OnceLock<Result<Library, RandomError>> = OnceLock::new();
        let lib = LIB
            .get_or_init(|| {
                Library::open("bcrypt.dll").map_err(|e| RandomError {
                    code: "load_failed",
                    message: e.to_string(),
                    os_code: e.os_code,
                })
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let sym = lib.symbol("BCryptGenRandom").ok_or_else(|| RandomError {
            code: "no_symbol",
            message: "bcrypt.dll has no BCryptGenRandom".into(),
            os_code: None,
        })?;
        // SAFETY: `BCryptGenRandom` matches the signature above; `lib` is stored in a `'static`
        // `OnceLock` and stays loaded for the lifetime of the process.
        Ok(unsafe { std::mem::transmute::<*mut c_void, BCryptGenRandom>(sym) })
    }

    pub fn fill(buf: &mut [u8]) -> Result<(), RandomError> {
        let gen = rng_fn()?;
        // Chunk by at most 1 GiB so every length fits in `u32`.
        const CHUNK: usize = 1 << 30;
        for part in buf.chunks_mut(CHUNK) {
            // SAFETY: null algorithm handle is required with `BCRYPT_USE_SYSTEM_PREFERRED_RNG`;
            // `part` is writable for `part.len()` bytes (<= 1 GiB <= u32::MAX).
            let status = unsafe {
                gen(
                    std::ptr::null_mut(),
                    part.as_mut_ptr(),
                    part.len() as u32,
                    BCRYPT_USE_SYSTEM_PREFERRED_RNG,
                )
            };
            if status != 0 {
                return Err(RandomError {
                    code: "rng_failed",
                    message: "BCryptGenRandom failed".into(),
                    os_code: Some(status as u32),
                });
            }
        }
        Ok(())
    }
}

#[cfg(unix)]
mod unix {
    use super::RandomError;
    use std::fs::File;
    use std::io::{ErrorKind, Read};

    pub fn fill(buf: &mut [u8]) -> Result<(), RandomError> {
        let mut f = File::open("/dev/urandom").map_err(|e| RandomError {
            code: "rng_failed",
            message: format!("cannot open /dev/urandom: {e}"),
            os_code: e.raw_os_error().map(|c| c as u32),
        })?;
        let mut pos = 0;
        while pos < buf.len() {
            match f.read(&mut buf[pos..]) {
                Ok(0) => {
                    return Err(RandomError {
                        code: "rng_failed",
                        message: "unexpected EOF reading /dev/urandom".into(),
                        os_code: None,
                    });
                }
                Ok(n) => pos += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => {
                    return Err(RandomError {
                        code: "rng_failed",
                        message: format!("failed reading /dev/urandom: {e}"),
                        os_code: e.raw_os_error().map(|c| c as u32),
                    });
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_random_produces_distinct_non_zero_draws() {
        let a: [u8; 32] = bytes().expect("OS CSPRNG draw a");
        let b: [u8; 32] = bytes().expect("OS CSPRNG draw b");
        assert!(a.iter().any(|&x| x != 0), "32 random bytes were all zero");
        assert!(b.iter().any(|&x| x != 0), "32 random bytes were all zero");
        assert_ne!(a, b, "two 256-bit OS CSPRNG draws collided");
        let mut empty = [];
        fill(&mut empty).expect("empty slice fill succeeds");
    }

    #[test]
    fn constant_time_eq_checks_content_and_length() {
        assert!(constant_time_eq(b"", b""));
        assert!(constant_time_eq(b"spc_abc_123", b"spc_abc_123"));
        assert!(!constant_time_eq(b"spc_abc_123", b"spc_abc_124"));
        assert!(!constant_time_eq(b"spc_abc_123", b"spc_abc_12"));
        assert!(!constant_time_eq(b"a", b""));
    }
}
