//! Operating-system TLS transport (AGENTS.md rule 12: cryptography is never hand-rolled).
//!
//! - **Windows:** SChannel (`secur32.dll`, `crypt32.dll`, `advapi32.dll`), runtime-loaded from
//!   `System32` only ([`crate::dynlib::Library::open`]). Enforces TLS 1.2+ with strong crypto.
//!   Production servers load a certificate + private key by SHA-1 or SHA-256 thumbprint from the
//!   Windows `MY` certificate store (`CurrentUser` or `LocalMachine`); automated tests can create
//!   an ephemeral self-signed certificate backed by a temporary uniquely-named CNG key (deleted in
//!   `Drop`, never written to the Windows `MY` cert store).
//! - **macOS:** Part 13 carryover (`Network.framework`).
//! - **Linux:** Tunnel-only (`SSH` / `WireGuard` / `Tailscale`), per `docs/design/CLOUD_SWARMS.md`.
//!
//! On non-Windows targets this module compiles cleanly and returns a structured `unsupported`
//! error at runtime (AGENTS.md rule 4).

use std::fmt;
use std::io::{self, Read, Write};

/// Maximum encrypted bytes buffered during a TLS handshake (64 KiB).
pub const MAX_HANDSHAKE_BYTES: usize = 64 * 1024;
/// Maximum handshake round-trip iterations before aborting a stalled/hostile peer.
pub const MAX_HANDSHAKE_STEPS: usize = 32;
/// Maximum consecutive zero-plaintext TLS records allowed before aborting the stream.
pub const MAX_EMPTY_RECORDS: usize = 8;
/// Maximum incomplete-record read steps per `read()` call before yielding `WouldBlock` so
/// callers always regain control to check deadlines and shutdown flags.
pub const MAX_INCOMPLETE_STEPS: usize = 16;

/// Structured error from OS TLS setup, handshake, or stream I/O.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsError {
    /// Machine-readable cause: `unsupported`, `load_failed`, `no_symbol`, `invalid_thumbprint`,
    /// `cert_store_failed`, `cert_not_found`, `cert_create_failed`, `cred_failed`,
    /// `handshake_failed`, `handshake_timeout`, `weak_protocol`, `handshake_too_large`,
    /// `io_error`, or `stream_error`.
    pub code: &'static str,
    pub message: String,
    /// Win32 / SECURITY_STATUS / OS error code when available.
    pub os_code: Option<u32>,
}

impl fmt::Display for TlsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(c) = self.os_code {
            write!(f, " (OS code {c:#x})")?;
        }
        Ok(())
    }
}

impl std::error::Error for TlsError {}

/// Which Windows certificate store (`MY`) holds the server certificate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CertStore {
    CurrentUser,
    LocalMachine,
}

impl CertStore {
    pub fn parse(s: &str) -> Option<CertStore> {
        match s.trim().to_ascii_lowercase().as_str() {
            "user" | "current_user" | "currentuser" => Some(CertStore::CurrentUser),
            "machine" | "local_machine" | "localmachine" => Some(CertStore::LocalMachine),
            _ => None,
        }
    }
}

/// How the TLS server obtains its certificate and private key from the operating system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerCertConfig {
    /// Look up a certificate by SHA-1 (40 hex chars) or SHA-256 (64 hex chars) thumbprint in the
    /// Windows `MY` certificate store.
    StoreThumbprint {
        store: CertStore,
        thumbprint_hex: String,
    },
    /// Create an ephemeral self-signed RSA-2048 certificate backed by a temporary uniquely-named
    /// CNG key (deleted in `Drop`, never written to the Windows `MY` cert store). Intended for
    /// automated tests and loopback checks.
    EphemeralSelfSigned {
        common_name: String,
    },
}

/// Client TLS options (used for loopback TLS tests and verified outbound connections).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TlsClientConfig {
    /// Expected server DNS name / SNI (`None` omits SNI).
    pub server_name: Option<String>,
    /// Skip OS certificate chain and hostname validation. **Test-only** (for ephemeral
    /// self-signed server certificates in automated tests).
    pub accept_invalid_certs_for_test: bool,
}

/// Parses a hex thumbprint (allowing optional `:` or whitespace) into 20 (SHA-1) or 32 (SHA-256)
/// raw bytes.
pub fn parse_thumbprint_hex(raw: &str) -> Result<Vec<u8>, TlsError> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, ':' | ' ' | '\t' | '-'))
        .collect();
    if cleaned.len() != 40 && cleaned.len() != 64 {
        return Err(TlsError {
            code: "invalid_thumbprint",
            message: format!(
                "TLS certificate thumbprint must be 40 hex chars (SHA-1) or 64 hex chars (SHA-256), got {} chars",
                cleaned.len()
            ),
            os_code: None,
        });
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    let bytes = cleaned.as_bytes();
    let (pairs, _) = bytes.as_chunks::<2>();
    for pair in pairs {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, TlsError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(TlsError {
            code: "invalid_thumbprint",
            message: format!("invalid hex character {:?} in TLS certificate thumbprint", b as char),
            os_code: None,
        }),
    }
}

/// Configured OS TLS server acceptor (holds the server credential handle and certificate context).
#[derive(Clone)]
pub struct TlsServerAcceptor {
    #[cfg(windows)]
    inner: std::sync::Arc<windows::ServerCreds>,
    #[cfg(not(windows))]
    _unsupported: (),
}

impl fmt::Debug for TlsServerAcceptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TlsServerAcceptor").finish_non_exhaustive()
    }
}

impl TlsServerAcceptor {
    /// Initializes OS TLS server credentials for `config`.
    pub fn new(config: &ServerCertConfig) -> Result<TlsServerAcceptor, TlsError> {
        // Validate thumbprint syntax eagerly on every platform for consistent diagnostics.
        if let ServerCertConfig::StoreThumbprint { thumbprint_hex, .. } = config {
            let _ = parse_thumbprint_hex(thumbprint_hex)?;
        }
        #[cfg(windows)]
        {
            let creds = windows::ServerCreds::new(config)?;
            Ok(TlsServerAcceptor { inner: std::sync::Arc::new(creds) })
        }
        #[cfg(not(windows))]
        {
            let _ = config;
            Err(TlsError {
                code: "unsupported",
                message: "OS TLS is currently wired on Windows (SChannel) only; use an SSH/WireGuard/Tailscale tunnel on Linux, or Network.framework in Part 13 on macOS".into(),
                os_code: None,
            })
        }
    }

    /// Performs a blocking OS TLS server handshake over `stream` and returns an encrypted stream.
    pub fn accept<S: Read + Write>(&self, stream: S) -> Result<TlsStream<S>, TlsError> {
        self.accept_with_deadline(stream, None)
    }

    /// Performs a blocking OS TLS server handshake over `stream`, aborting with
    /// `TlsError { code: "handshake_timeout", .. }` if `deadline` is reached before completion.
    pub fn accept_with_deadline<S: Read + Write>(
        &self,
        stream: S,
        deadline: Option<std::time::Instant>,
    ) -> Result<TlsStream<S>, TlsError> {
        #[cfg(windows)]
        {
            let inner = windows::SchannelStream::accept(std::sync::Arc::clone(&self.inner), stream, deadline)?;
            Ok(TlsStream { inner })
        }
        #[cfg(not(windows))]
        {
            let _ = (stream, deadline);
            Err(TlsError {
                code: "unsupported",
                message: "OS TLS is not implemented on this platform yet".into(),
                os_code: None,
            })
        }
    }
}

/// An established OS-encrypted TLS 1.2/1.3 stream wrapping an underlying transport `S`.
pub struct TlsStream<S: Read + Write> {
    #[cfg(windows)]
    inner: windows::SchannelStream<S>,
    #[cfg(not(windows))]
    inner: S,
}

impl<S: Read + Write> TlsStream<S> {
    /// Performs a blocking OS TLS client handshake over `stream`.
    pub fn connect_client(stream: S, config: &TlsClientConfig) -> Result<TlsStream<S>, TlsError> {
        Self::connect_client_with_deadline(stream, config, None)
    }

    /// Performs a blocking OS TLS client handshake over `stream`, aborting with
    /// `TlsError { code: "handshake_timeout", .. }` if `deadline` is reached before completion.
    pub fn connect_client_with_deadline(
        stream: S,
        config: &TlsClientConfig,
        deadline: Option<std::time::Instant>,
    ) -> Result<TlsStream<S>, TlsError> {
        if !config.accept_invalid_certs_for_test {
            let valid_name = config
                .server_name
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty() && !s.contains('\0'));
            if !valid_name {
                return Err(TlsError {
                    code: "invalid_config",
                    message: "TLS client requires a non-empty server_name for hostname verification unless accept_invalid_certs_for_test is true".into(),
                    os_code: None,
                });
            }
        }
        #[cfg(windows)]
        {
            let inner = windows::SchannelStream::connect_client(stream, config, deadline)?;
            Ok(TlsStream { inner })
        }
        #[cfg(not(windows))]
        {
            let _ = (stream, config, deadline);
            Err(TlsError {
                code: "unsupported",
                message: "OS TLS client is wired on Windows (SChannel) only so far".into(),
                os_code: None,
            })
        }
    }

    /// Sends a TLS `close_notify` alert to cleanly terminate the encrypted session.
    pub fn shutdown(&mut self) -> io::Result<()> {
        #[cfg(windows)]
        {
            self.inner.shutdown()
        }
        #[cfg(not(windows))]
        {
            Ok(())
        }
    }

    /// Borrows the underlying transport stream.
    pub fn get_ref(&self) -> &S {
        #[cfg(windows)]
        {
            self.inner.get_ref()
        }
        #[cfg(not(windows))]
        {
            &self.inner
        }
    }

    /// Mutably borrows the underlying transport stream.
    pub fn get_mut(&mut self) -> &mut S {
        #[cfg(windows)]
        {
            self.inner.get_mut()
        }
        #[cfg(not(windows))]
        {
            &mut self.inner
        }
    }

    /// Unwraps and returns the underlying transport stream.
    pub fn into_inner(self) -> S {
        #[cfg(windows)]
        {
            self.inner.into_inner()
        }
        #[cfg(not(windows))]
        {
            self.inner
        }
    }
}

impl<S: Read + Write> Read for TlsStream<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        #[cfg(windows)]
        {
            self.inner.read(buf)
        }
        #[cfg(not(windows))]
        {
            let _ = buf;
            Err(io::Error::new(io::ErrorKind::Unsupported, "OS TLS unsupported on this platform"))
        }
    }
}

impl<S: Read + Write> Write for TlsStream<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        #[cfg(windows)]
        {
            self.inner.write(buf)
        }
        #[cfg(not(windows))]
        {
            let _ = buf;
            Err(io::Error::new(io::ErrorKind::Unsupported, "OS TLS unsupported on this platform"))
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        #[cfg(windows)]
        {
            self.inner.flush()
        }
        #[cfg(not(windows))]
        {
            Ok(())
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::{
        parse_thumbprint_hex, CertStore, ServerCertConfig, TlsClientConfig, TlsError, MAX_EMPTY_RECORDS,
        MAX_HANDSHAKE_BYTES, MAX_HANDSHAKE_STEPS, MAX_INCOMPLETE_STEPS,
    };
    use crate::dynlib::Library;
    use crate::random::constant_time_eq;
    use crate::wide;
    use std::ffi::c_void;
    use std::io::{self, Read, Write};
    use std::mem::size_of;
    use std::sync::{Arc, OnceLock};
    use std::time::Instant;

    // ── Win32 SChannel / SSPI constants ──────────────────────────────────────────────────────────
    const SEC_E_OK: i32 = 0;
    const SEC_I_CONTINUE_NEEDED: i32 = 0x0009_0312;
    const SEC_I_COMPLETE_NEEDED: i32 = 0x0009_0313;
    const SEC_I_COMPLETE_AND_CONTINUE: i32 = 0x0009_0314;
    const SEC_I_CONTEXT_EXPIRED: i32 = 0x0009_0317;
    const SEC_I_RENEGOTIATE: i32 = 0x0009_0321;
    const SEC_E_INCOMPLETE_MESSAGE: i32 = 0x8009_0318_u32 as i32;

    const SECBUFFER_VERSION: u32 = 0;
    const SECBUFFER_EMPTY: u32 = 0;
    const SECBUFFER_DATA: u32 = 1;
    const SECBUFFER_TOKEN: u32 = 2;
    const SECBUFFER_EXTRA: u32 = 5;
    const SECBUFFER_STREAM_TRAILER: u32 = 6;
    const SECBUFFER_STREAM_HEADER: u32 = 7;

    const SECPKG_CRED_INBOUND: u32 = 1;
    const SECPKG_CRED_OUTBOUND: u32 = 2;
    const SECURITY_NATIVE_DREP: u32 = 0x0000_0010;

    const ASC_REQ_REPLAY_DETECT: u32 = 0x0000_0004;
    const ASC_REQ_SEQUENCE_DETECT: u32 = 0x0000_0008;
    const ASC_REQ_CONFIDENTIALITY: u32 = 0x0000_0010;
    const ASC_REQ_ALLOCATE_MEMORY: u32 = 0x0000_0100;
    const ASC_REQ_STREAM: u32 = 0x0001_0000;

    const ISC_REQ_REPLAY_DETECT: u32 = 0x0000_0004;
    const ISC_REQ_SEQUENCE_DETECT: u32 = 0x0000_0008;
    const ISC_REQ_CONFIDENTIALITY: u32 = 0x0000_0010;
    const ISC_REQ_ALLOCATE_MEMORY: u32 = 0x0000_0100;
    const ISC_REQ_STREAM: u32 = 0x0000_8000;
    const ISC_REQ_MANUAL_CRED_VALIDATION: u32 = 0x0008_0000;

    const SECPKG_ATTR_STREAM_SIZES: u32 = 4;
    const SECPKG_ATTR_CONNECTION_INFO: u32 = 0x5A;

    const SCHANNEL_CRED_VERSION: u32 = 4;
    const SCHANNEL_SHUTDOWN: u32 = 1;
    const SCH_CRED_NO_SERVERNAME_CHECK: u32 = 0x0000_0004;
    const SCH_CRED_MANUAL_CRED_VALIDATION: u32 = 0x0000_0008;
    const SCH_CRED_NO_DEFAULT_CREDS: u32 = 0x0000_0010;
    const SCH_CRED_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT: u32 = 0x0000_0400;
    const SCH_USE_STRONG_CRYPTO: u32 = 0x0040_0000;

    const SP_PROT_TLS1_2_SERVER: u32 = 0x0000_0400;
    const SP_PROT_TLS1_2_CLIENT: u32 = 0x0000_0800;
    const SP_PROT_TLS1_3_SERVER: u32 = 0x0000_1000;
    const SP_PROT_TLS1_3_CLIENT: u32 = 0x0000_2000;
    const TLS12_PLUS_MASK: u32 = SP_PROT_TLS1_2_SERVER | SP_PROT_TLS1_2_CLIENT | SP_PROT_TLS1_3_SERVER | SP_PROT_TLS1_3_CLIENT;

    // ── Crypt32 & CNG NCrypt constants ───────────────────────────────────────────────────────────
    const X509_ASN_ENCODING: u32 = 0x0000_0001;
    const CERT_X500_NAME_STR: u32 = 3;
    const CERT_STORE_PROV_SYSTEM_W: *const c_void = 10 as *const c_void;
    const CERT_SYSTEM_STORE_CURRENT_USER: u32 = 1 << 16;
    const CERT_SYSTEM_STORE_LOCAL_MACHINE: u32 = 2 << 16;
    const CERT_STORE_OPEN_EXISTING_FLAG: u32 = 0x0000_4000;
    const CERT_STORE_READONLY_FLAG: u32 = 0x0000_8000;
    const CERT_SHA1_HASH_PROP_ID: u32 = 3;
    const NCRYPT_ALLOW_SIGNING_FLAG: u32 = 0x0000_0002;
    const NCRYPT_ALLOW_DECRYPT_FLAG: u32 = 0x0000_0001;
    const NCRYPT_SILENT_FLAG: u32 = 0x0000_0040;

    const MAX_ENCRYPTED_BUF: usize = 256 * 1024;

    // ── Win32 ABI structs ────────────────────────────────────────────────────────────────────────
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SecHandle {
        dw_lower: usize,
        dw_upper: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SecBuffer {
        cb_buffer: u32,
        buffer_type: u32,
        pv_buffer: *mut c_void,
    }

    impl SecBuffer {
        const EMPTY: SecBuffer = SecBuffer {
            cb_buffer: 0,
            buffer_type: SECBUFFER_EMPTY,
            pv_buffer: std::ptr::null_mut(),
        };
    }

    #[repr(C)]
    struct SecBufferDesc {
        ul_version: u32,
        c_buffers: u32,
        p_buffers: *mut SecBuffer,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SecPkgContextStreamSizes {
        cb_header: u32,
        cb_trailer: u32,
        cb_maximum_message: u32,
        c_buffers: u32,
        cb_block_size: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SecPkgContextConnectionInfo {
        dw_protocol: u32,
        ai_cipher: u32,
        dw_cipher_strength: u32,
        ai_hash: u32,
        dw_hash_strength: u32,
        ai_exch: u32,
        dw_exch_strength: u32,
    }

    #[repr(C)]
    struct CertContext {
        dw_cert_encoding_type: u32,
        pb_cert_encoded: *const u8,
        cb_cert_encoded: u32,
        p_cert_info: *const c_void,
        h_cert_store: *mut c_void,
    }

    #[repr(C)]
    struct SchannelCred {
        dw_version: u32,
        c_creds: u32,
        pa_cred: *const *const CertContext,
        h_root_store: *mut c_void,
        c_mappers: u32,
        aph_mappers: *mut *mut c_void,
        c_supported_algs: u32,
        palg_supported_algs: *const u32,
        grbit_enabled_protocols: u32,
        dw_minimum_cipher_strength: u32,
        dw_maximum_cipher_strength: u32,
        dw_session_lifespan: u32,
        dw_flags: u32,
        dw_cred_format: u32,
    }

    #[repr(C)]
    struct CryptoapiBlob {
        cb_data: u32,
        pb_data: *const u8,
    }

    #[repr(C)]
    struct CryptAlgorithmIdentifier {
        psz_obj_id: *const u8,
        parameters: CryptoapiBlob,
    }

    // ── Runtime-loaded System32 function tables ──────────────────────────────────────────────────
    type AcquireCredentialsHandleW = unsafe extern "system" fn(
        *const u16,
        *const u16,
        u32,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut SecHandle,
        *mut i64,
    ) -> i32;
    type AcceptSecurityContext = unsafe extern "system" fn(
        *mut SecHandle,
        *mut SecHandle,
        *mut SecBufferDesc,
        u32,
        u32,
        *mut SecHandle,
        *mut SecBufferDesc,
        *mut u32,
        *mut i64,
    ) -> i32;
    type InitializeSecurityContextW = unsafe extern "system" fn(
        *mut SecHandle,
        *mut SecHandle,
        *const u16,
        u32,
        u32,
        u32,
        *mut SecBufferDesc,
        u32,
        *mut SecHandle,
        *mut SecBufferDesc,
        *mut u32,
        *mut i64,
    ) -> i32;
    type DecryptMessage = unsafe extern "system" fn(*mut SecHandle, *mut SecBufferDesc, u32, *mut u32) -> i32;
    type EncryptMessage = unsafe extern "system" fn(*mut SecHandle, u32, *mut SecBufferDesc, u32) -> i32;
    type QueryContextAttributesW = unsafe extern "system" fn(*mut SecHandle, u32, *mut c_void) -> i32;
    type ApplyControlToken = unsafe extern "system" fn(*mut SecHandle, *mut SecBufferDesc) -> i32;
    type DeleteSecurityContext = unsafe extern "system" fn(*mut SecHandle) -> i32;
    type FreeCredentialsHandle = unsafe extern "system" fn(*mut SecHandle) -> i32;
    type FreeContextBuffer = unsafe extern "system" fn(*mut c_void) -> i32;

    type CertOpenStore = unsafe extern "system" fn(*const c_void, u32, usize, u32, *const c_void) -> *mut c_void;
    type CertCloseStore = unsafe extern "system" fn(*mut c_void, u32) -> i32;
    type CertEnumCertificatesInStore = unsafe extern "system" fn(*mut c_void, *const CertContext) -> *const CertContext;
    type CertDuplicateCertificateContext = unsafe extern "system" fn(*const CertContext) -> *const CertContext;
    type CertFreeCertificateContext = unsafe extern "system" fn(*const CertContext) -> i32;
    type CertGetCertificateContextProperty = unsafe extern "system" fn(*const CertContext, u32, *mut c_void, *mut u32) -> i32;
    type CertStrToNameW = unsafe extern "system" fn(u32, *const u16, u32, *mut c_void, *mut u8, *mut u32, *mut *const u16) -> i32;
    type CertCreateSelfSignCertificate = unsafe extern "system" fn(
        usize,
        *const CryptoapiBlob,
        u32,
        *const c_void,
        *const CryptAlgorithmIdentifier,
        *const c_void,
        *const c_void,
        *const c_void,
    ) -> *const CertContext;

    type NCryptOpenStorageProvider = unsafe extern "system" fn(*mut usize, *const u16, u32) -> i32;
    type NCryptCreatePersistedKey = unsafe extern "system" fn(usize, *mut usize, *const u16, *const u16, u32, u32) -> i32;
    type NCryptSetProperty = unsafe extern "system" fn(usize, *const u16, *const u8, u32, u32) -> i32;
    type NCryptFinalizeKey = unsafe extern "system" fn(usize, u32) -> i32;
    type NCryptDeleteKey = unsafe extern "system" fn(usize, u32) -> i32;
    type NCryptFreeObject = unsafe extern "system" fn(usize) -> i32;

    struct SspiApi {
        _secur32: Library,
        _crypt32: Library,
        _ncrypt: Library,
        acquire_creds: AcquireCredentialsHandleW,
        accept_ctx: AcceptSecurityContext,
        init_ctx: InitializeSecurityContextW,
        decrypt: DecryptMessage,
        encrypt: EncryptMessage,
        query_attr: QueryContextAttributesW,
        apply_ctrl: ApplyControlToken,
        delete_ctx: DeleteSecurityContext,
        free_creds: FreeCredentialsHandle,
        free_buf: FreeContextBuffer,
        cert_open_store: CertOpenStore,
        cert_close_store: CertCloseStore,
        cert_enum: CertEnumCertificatesInStore,
        cert_dup: CertDuplicateCertificateContext,
        cert_free: CertFreeCertificateContext,
        cert_get_prop: CertGetCertificateContextProperty,
        cert_str_to_name: CertStrToNameW,
        cert_create_self_sign: CertCreateSelfSignCertificate,
        ncrypt_open_prov: NCryptOpenStorageProvider,
        ncrypt_create_key: NCryptCreatePersistedKey,
        ncrypt_set_prop: NCryptSetProperty,
        ncrypt_finalize_key: NCryptFinalizeKey,
        ncrypt_delete_key: NCryptDeleteKey,
        ncrypt_free: NCryptFreeObject,
    }

    // SAFETY: SspiApi holds process-global System32 DLL handles and immutable function pointers.
    unsafe impl Send for SspiApi {}
    // SAFETY: Same as above — Win32 SSPI/Crypt32 function pointers are safe to invoke concurrently.
    unsafe impl Sync for SspiApi {}

    fn sym<T>(lib: &Library, name: &str) -> Result<T, TlsError> {
        let ptr = lib.symbol(name).ok_or_else(|| TlsError {
            code: "no_symbol",
            message: format!("{} is missing required export {name}", lib.name()),
            os_code: None,
        })?;
        // SAFETY: callers supply the exact documented Win32 `extern "system" fn` type for `name`,
        // and the owning `Library` stays alive in a `'static` `OnceLock` for the process lifetime.
        Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&ptr) })
    }

    fn api() -> Result<&'static SspiApi, TlsError> {
        static API: OnceLock<Result<SspiApi, TlsError>> = OnceLock::new();
        API.get_or_init(|| {
            let open = |dll: &str| {
                Library::open(dll).map_err(|e| TlsError {
                    code: "load_failed",
                    message: e.to_string(),
                    os_code: e.os_code,
                })
            };
            let secur32 = open("secur32.dll")?;
            let crypt32 = open("crypt32.dll")?;
            let ncrypt = open("ncrypt.dll")?;
            Ok(SspiApi {
                acquire_creds: sym(&secur32, "AcquireCredentialsHandleW")?,
                accept_ctx: sym(&secur32, "AcceptSecurityContext")?,
                init_ctx: sym(&secur32, "InitializeSecurityContextW")?,
                decrypt: sym(&secur32, "DecryptMessage")?,
                encrypt: sym(&secur32, "EncryptMessage")?,
                query_attr: sym(&secur32, "QueryContextAttributesW")?,
                apply_ctrl: sym(&secur32, "ApplyControlToken")?,
                delete_ctx: sym(&secur32, "DeleteSecurityContext")?,
                free_creds: sym(&secur32, "FreeCredentialsHandle")?,
                free_buf: sym(&secur32, "FreeContextBuffer")?,
                cert_open_store: sym(&crypt32, "CertOpenStore")?,
                cert_close_store: sym(&crypt32, "CertCloseStore")?,
                cert_enum: sym(&crypt32, "CertEnumCertificatesInStore")?,
                cert_dup: sym(&crypt32, "CertDuplicateCertificateContext")?,
                cert_free: sym(&crypt32, "CertFreeCertificateContext")?,
                cert_get_prop: sym(&crypt32, "CertGetCertificateContextProperty")?,
                cert_str_to_name: sym(&crypt32, "CertStrToNameW")?,
                cert_create_self_sign: sym(&crypt32, "CertCreateSelfSignCertificate")?,
                ncrypt_open_prov: sym(&ncrypt, "NCryptOpenStorageProvider")?,
                ncrypt_create_key: sym(&ncrypt, "NCryptCreatePersistedKey")?,
                ncrypt_set_prop: sym(&ncrypt, "NCryptSetProperty")?,
                ncrypt_finalize_key: sym(&ncrypt, "NCryptFinalizeKey")?,
                ncrypt_delete_key: sym(&ncrypt, "NCryptDeleteKey")?,
                ncrypt_free: sym(&ncrypt, "NCryptFreeObject")?,
                _secur32: secur32,
                _crypt32: crypt32,
                _ncrypt: ncrypt,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
    }

    fn last_err() -> u32 {
        // SAFETY: reads thread-local Win32 error value; no preconditions.
        unsafe { crate::kernel32::GetLastError() }
    }

    fn delete_or_free_cng_key(a: &SspiApi, hkey: usize) {
        if hkey != 0 {
            // SAFETY: `NCryptDeleteKey` deletes a finalized temporary CNG key and frees its handle
            // on success; if it returns non-zero (e.g. an unfinalized key handle), fall back to
            // `NCryptFreeObject` so the handle never leaks.
            let status = unsafe { (a.ncrypt_delete_key)(hkey, 0) };
            if status != 0 {
                // SAFETY: `NCryptDeleteKey` failed and did not release `hkey`; free via `NCryptFreeObject`.
                unsafe { (a.ncrypt_free)(hkey) };
            }
        }
    }

    /// Holds an OS certificate context and any temporary CNG key/provider backing it.
    struct OwnedCert {
        cert: *const CertContext,
        ephemeral_key: usize,
        ephemeral_prov: usize,
    }

    // SAFETY: `CERT_CONTEXT` and CNG provider handles are process-global Win32 handles
    // freed strictly once in `Drop` after all credentials referencing them are released.
    unsafe impl Send for OwnedCert {}
    // SAFETY: Same as above; SChannel reads the certificate context concurrently during handshakes.
    unsafe impl Sync for OwnedCert {}

    impl Drop for OwnedCert {
        fn drop(&mut self) {
            if let Ok(a) = api() {
                if !self.cert.is_null() {
                    // SAFETY: `cert` is owned exclusively by this struct and freed once here.
                    unsafe { (a.cert_free)(self.cert) };
                }
                delete_or_free_cng_key(a, self.ephemeral_key);
                if self.ephemeral_prov != 0 {
                    // SAFETY: `ephemeral_prov` came from `NCryptOpenStorageProvider`.
                    unsafe { (a.ncrypt_free)(self.ephemeral_prov) };
                }
            }
        }
    }

    fn load_store_cert(store: CertStore, thumbprint_hex: &str) -> Result<OwnedCert, TlsError> {
        let a = api()?;
        let target = parse_thumbprint_hex(thumbprint_hex)?;
        let store_flags = match store {
            CertStore::CurrentUser => CERT_SYSTEM_STORE_CURRENT_USER,
            CertStore::LocalMachine => CERT_SYSTEM_STORE_LOCAL_MACHINE,
        } | CERT_STORE_OPEN_EXISTING_FLAG
            | CERT_STORE_READONLY_FLAG;
        let my_w = wide("MY");
        // SAFETY: `my_w` is NUL-terminated UTF-16; flags request read-only existing system store.
        let hstore = unsafe {
            (a.cert_open_store)(
                CERT_STORE_PROV_SYSTEM_W,
                0,
                0,
                store_flags,
                my_w.as_ptr().cast(),
            )
        };
        if hstore.is_null() {
            return Err(TlsError {
                code: "cert_store_failed",
                message: format!("CertOpenStore(MY, {store:?}) failed"),
                os_code: Some(last_err()),
            });
        }

        let mut prev: *const CertContext = std::ptr::null();
        let mut found: *const CertContext = std::ptr::null();
        loop {
            // SAFETY: `hstore` is a live store handle; `prev` is null or the previous returned cert.
            let cur = unsafe { (a.cert_enum)(hstore, prev) };
            if cur.is_null() {
                break;
            }
            prev = cur;
            let matched = if target.len() == 20 {
                let mut hash = [0u8; 20];
                let mut len = 20u32;
                // SAFETY: `cur` is valid during enumeration; `hash` holds 20 writable bytes.
                let ok = unsafe {
                    (a.cert_get_prop)(cur, CERT_SHA1_HASH_PROP_ID, hash.as_mut_ptr().cast(), &mut len)
                };
                ok != 0 && len == 20 && constant_time_eq(&hash, &target)
            } else {
                // SAFETY: `cur` is a non-null `CERT_CONTEXT` returned by `CertEnumCertificatesInStore`.
                let (pb, cb) = unsafe { ((*cur).pb_cert_encoded, (*cur).cb_cert_encoded) };
                if pb.is_null() || cb == 0 {
                    false
                } else {
                    // SAFETY: `pb` is verified non-null and `cb > 0` bytes of DER certificate owned by `cur`.
                    let der = unsafe { std::slice::from_raw_parts(pb, cb as usize) };
                    crate::digest::sha256(der)
                        .map(|d| constant_time_eq(&d, &target))
                        .unwrap_or(false)
                }
            };
            if matched {
                // SAFETY: duplicates `cur` so it outlives closing `hstore` and continuing cleanup.
                found = unsafe { (a.cert_dup)(cur) };
                // SAFETY: free the enumerator's own reference before breaking out.
                unsafe { (a.cert_free)(cur) };
                break;
            }
        }
        // SAFETY: `hstore` was opened above and is closed once here.
        unsafe { (a.cert_close_store)(hstore, 0) };

        if found.is_null() {
            return Err(TlsError {
                code: "cert_not_found",
                message: format!("no certificate matching thumbprint found in {store:?}\\MY store"),
                os_code: None,
            });
        }
        Ok(OwnedCert {
            cert: found,
            ephemeral_key: 0,
            ephemeral_prov: 0,
        })
    }

    fn create_ephemeral_self_signed(common_name: &str) -> Result<OwnedCert, TlsError> {
        let a = api()?;
        let mut hprov: usize = 0;
        let ksp = wide("Microsoft Software Key Storage Provider");
        // SAFETY: opens the OS CNG Software Key Storage Provider.
        let status = unsafe { (a.ncrypt_open_prov)(&mut hprov, ksp.as_ptr(), 0) };
        if status != 0 || hprov == 0 {
            return Err(TlsError {
                code: "cert_create_failed",
                message: "NCryptOpenStorageProvider failed".into(),
                os_code: Some(status as u32),
            });
        }
        let rand: [u8; 8] = crate::random::bytes().unwrap_or([0x5A; 8]);
        let hex: String = rand.iter().map(|b| format!("{b:02x}")).collect();
        let key_name = wide(&format!("specula-test-ephemeral-{}-{hex}", std::process::id()));
        let mut hkey: usize = 0;
        let alg = wide("RSA");
        // SAFETY: SChannel runs in LSASS and resolves the server private key via
        // `CERT_KEY_PROV_INFO_PROP_ID`, so we create a uniquely named temporary CNG key that is
        // unconditionally deleted in `Drop` via `NCryptDeleteKey` (zero cert-store writes).
        let status = unsafe { (a.ncrypt_create_key)(hprov, &mut hkey, alg.as_ptr(), key_name.as_ptr(), 0, 0) };
        if status != 0 || hkey == 0 {
            // SAFETY: release `hprov` on error.
            unsafe { (a.ncrypt_free)(hprov) };
            return Err(TlsError {
                code: "cert_create_failed",
                message: "NCryptCreatePersistedKey (temporary RSA) failed".into(),
                os_code: Some(status as u32),
            });
        }
        let bits: u32 = 2048;
        let prop_len = wide("Length");
        let usage: u32 = NCRYPT_ALLOW_SIGNING_FLAG | NCRYPT_ALLOW_DECRYPT_FLAG;
        let prop_usage = wide("Key Usage");
        // SAFETY: sets key length (2048 bits) on the unfinalized key handle.
        let s1 = unsafe { (a.ncrypt_set_prop)(hkey, prop_len.as_ptr(), bits.to_ne_bytes().as_ptr(), 4, 0) };
        // SAFETY: sets key usage (sign + decrypt) on the unfinalized key handle.
        let s2 = unsafe { (a.ncrypt_set_prop)(hkey, prop_usage.as_ptr(), usage.to_ne_bytes().as_ptr(), 4, 0) };
        let s3 = if s1 == 0 && s2 == 0 {
            // SAFETY: finalizes the temporary RSA-2048 key silently.
            unsafe { (a.ncrypt_finalize_key)(hkey, NCRYPT_SILENT_FLAG) }
        } else if s1 != 0 {
            s1
        } else {
            s2
        };
        if s3 != 0 {
            delete_or_free_cng_key(a, hkey);
            // SAFETY: free provider handle on error.
            unsafe { (a.ncrypt_free)(hprov) };
            return Err(TlsError {
                code: "cert_create_failed",
                message: "NCryptFinalizeKey (temporary RSA-2048) failed".into(),
                os_code: Some(s3 as u32),
            });
        }

        let x500 = wide(&format!("CN={common_name}"));
        let mut name_len: u32 = 0;
        // SAFETY: two-pass `CertStrToNameW` query for encoded X.500 subject length.
        let ok = unsafe {
            (a.cert_str_to_name)(
                X509_ASN_ENCODING,
                x500.as_ptr(),
                CERT_X500_NAME_STR,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut name_len,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || name_len == 0 {
            let err = last_err();
            delete_or_free_cng_key(a, hkey);
            // SAFETY: free provider handle on error.
            unsafe { (a.ncrypt_free)(hprov) };
            return Err(TlsError {
                code: "cert_create_failed",
                message: format!("CertStrToNameW failed for CN={common_name:?}"),
                os_code: Some(err),
            });
        }
        let mut encoded_name = vec![0u8; name_len as usize];
        // SAFETY: `encoded_name` holds `name_len` writable bytes.
        let ok = unsafe {
            (a.cert_str_to_name)(
                X509_ASN_ENCODING,
                x500.as_ptr(),
                CERT_X500_NAME_STR,
                std::ptr::null_mut(),
                encoded_name.as_mut_ptr(),
                &mut name_len,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            let err = last_err();
            delete_or_free_cng_key(a, hkey);
            // SAFETY: free provider handle on error.
            unsafe { (a.ncrypt_free)(hprov) };
            return Err(TlsError {
                code: "cert_create_failed",
                message: "CertStrToNameW encoding failed".into(),
                os_code: Some(err),
            });
        }

        let subject = CryptoapiBlob {
            cb_data: name_len,
            pb_data: encoded_name.as_ptr(),
        };
        let oid = b"1.2.840.113549.1.1.11\0"; // sha256RSA
        let sig_alg = CryptAlgorithmIdentifier {
            psz_obj_id: oid.as_ptr(),
            parameters: CryptoapiBlob {
                cb_data: 0,
                pb_data: std::ptr::null(),
            },
        };
        // SAFETY: `hkey` is a finalized temporary `NCRYPT_KEY_HANDLE`; `dwFlags = 0` lets Windows
        // populate `CERT_KEY_PROV_INFO_PROP_ID` pointing to `key_name` so LSASS SChannel can use it.
        let cert = unsafe {
            (a.cert_create_self_sign)(
                hkey,
                &subject,
                0,
                std::ptr::null(),
                &sig_alg,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if cert.is_null() {
            let err = last_err();
            delete_or_free_cng_key(a, hkey);
            // SAFETY: free provider handle on error.
            unsafe { (a.ncrypt_free)(hprov) };
            return Err(TlsError {
                code: "cert_create_failed",
                message: "CertCreateSelfSignCertificate (CNG) failed".into(),
                os_code: Some(err),
            });
        }

        Ok(OwnedCert {
            cert,
            ephemeral_key: hkey,
            ephemeral_prov: hprov,
        })
    }

    /// Server SChannel credential handle owning its backing certificate context.
    pub(super) struct ServerCreds {
        cred: SecHandle,
        // Kept alive until AFTER `FreeCredentialsHandle` runs in Drop!
        _cert: OwnedCert,
    }

    // SAFETY: SChannel inbound `CredHandle` is documented as thread-safe across concurrent
    // `AcceptSecurityContext` handshakes and freed strictly once when the last `Arc` drops.
    unsafe impl Send for ServerCreds {}
    // SAFETY: Same as above.
    unsafe impl Sync for ServerCreds {}

    impl ServerCreds {
        pub(super) fn new(config: &ServerCertConfig) -> Result<ServerCreds, TlsError> {
            let a = api()?;
            let owned_cert = match config {
                ServerCertConfig::StoreThumbprint { store, thumbprint_hex } => {
                    load_store_cert(*store, thumbprint_hex)?
                }
                ServerCertConfig::EphemeralSelfSigned { common_name } => {
                    create_ephemeral_self_signed(common_name)?
                }
            };
            let cert_ptr = owned_cert.cert;
            let mut schannel = SchannelCred {
                dw_version: SCHANNEL_CRED_VERSION,
                c_creds: 1,
                pa_cred: &cert_ptr,
                h_root_store: std::ptr::null_mut(),
                c_mappers: 0,
                aph_mappers: std::ptr::null_mut(),
                c_supported_algs: 0,
                palg_supported_algs: std::ptr::null(),
                // Let OS strong crypto negotiate TLS 1.3 or TLS 1.2 (OS default strong suite);
                // verified post-handshake via `SECPKG_ATTR_CONNECTION_INFO` against `TLS12_PLUS_MASK`.
                grbit_enabled_protocols: 0,
                dw_minimum_cipher_strength: 0,
                dw_maximum_cipher_strength: 0,
                dw_session_lifespan: 0,
                dw_flags: SCH_CRED_NO_DEFAULT_CREDS | SCH_USE_STRONG_CRYPTO,
                dw_cred_format: 0,
            };
            let pkg = wide("Microsoft Unified Security Protocol Provider");
            let mut cred = SecHandle::default();
            let mut expiry = 0i64;
            // SAFETY: `pkg` is NUL-terminated UTF-16; `schannel` matches `SCHANNEL_CRED` v4 with a
            // valid `cert_ptr`; `cred` and `expiry` are writable outputs.
            let status = unsafe {
                (a.acquire_creds)(
                    std::ptr::null(),
                    pkg.as_ptr(),
                    SECPKG_CRED_INBOUND,
                    std::ptr::null_mut(),
                    (&mut schannel as *mut SchannelCred).cast(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut cred,
                    &mut expiry,
                )
            };
            if status != SEC_E_OK {
                return Err(TlsError {
                    code: "cred_failed",
                    message: "AcquireCredentialsHandleW (SChannel server) failed".into(),
                    os_code: Some(status as u32),
                });
            }
            Ok(ServerCreds { cred, _cert: owned_cert })
        }
    }

    impl Drop for ServerCreds {
        fn drop(&mut self) {
            if let Ok(a) = api() {
                // SAFETY: `self.cred` was created by `AcquireCredentialsHandleW` and is freed
                // before `_cert` drops (Rust drops fields in declaration order after `Drop::drop`).
                unsafe { (a.free_creds)(&mut self.cred) };
            }
        }
    }

    struct ClientCreds {
        cred: SecHandle,
    }

    impl ClientCreds {
        fn new(cfg: &TlsClientConfig) -> Result<ClientCreds, TlsError> {
            let a = api()?;
            let mut flags = SCH_CRED_NO_DEFAULT_CREDS | SCH_USE_STRONG_CRYPTO;
            if cfg.accept_invalid_certs_for_test {
                flags |= SCH_CRED_MANUAL_CRED_VALIDATION | SCH_CRED_NO_SERVERNAME_CHECK;
            } else {
                flags |= SCH_CRED_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT;
            }
            let mut schannel = SchannelCred {
                dw_version: SCHANNEL_CRED_VERSION,
                c_creds: 0,
                pa_cred: std::ptr::null(),
                h_root_store: std::ptr::null_mut(),
                c_mappers: 0,
                aph_mappers: std::ptr::null_mut(),
                c_supported_algs: 0,
                palg_supported_algs: std::ptr::null(),
                // Let OS strong crypto negotiate TLS 1.3 or TLS 1.2; verified post-handshake
                // against `TLS12_PLUS_MASK`.
                grbit_enabled_protocols: 0,
                dw_minimum_cipher_strength: 0,
                dw_maximum_cipher_strength: 0,
                dw_session_lifespan: 0,
                dw_flags: flags,
                dw_cred_format: 0,
            };
            let pkg = wide("Microsoft Unified Security Protocol Provider");
            let mut cred = SecHandle::default();
            let mut expiry = 0i64;
            // SAFETY: `pkg` is NUL-terminated UTF-16; `schannel` matches `SCHANNEL_CRED` v4.
            let status = unsafe {
                (a.acquire_creds)(
                    std::ptr::null(),
                    pkg.as_ptr(),
                    SECPKG_CRED_OUTBOUND,
                    std::ptr::null_mut(),
                    (&mut schannel as *mut SchannelCred).cast(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut cred,
                    &mut expiry,
                )
            };
            if status != SEC_E_OK {
                return Err(TlsError {
                    code: "cred_failed",
                    message: "AcquireCredentialsHandleW (SChannel client) failed".into(),
                    os_code: Some(status as u32),
                });
            }
            Ok(ClientCreds { cred })
        }
    }

    impl Drop for ClientCreds {
        fn drop(&mut self) {
            if let Ok(a) = api() {
                // SAFETY: `self.cred` was acquired in `ClientCreds::new` and freed once here.
                unsafe { (a.free_creds)(&mut self.cred) };
            }
        }
    }

    enum CredOwner {
        Server(Arc<ServerCreds>),
        Client(ClientCreds),
    }

    impl CredOwner {
        fn handle_ptr(&self) -> *mut SecHandle {
            match self {
                CredOwner::Server(s) => (&s.cred as *const SecHandle).cast_mut(),
                CredOwner::Client(c) => (&c.cred as *const SecHandle).cast_mut(),
            }
        }

        fn is_server(&self) -> bool {
            matches!(self, CredOwner::Server(_))
        }
    }

    /// RAII guard for an in-progress SChannel `CtxtHandle` so `DeleteSecurityContext` ALWAYS runs
    /// on any error, timeout, EOF, or step-limit exit unless explicitly disarmed via [`CtxGuard::take`].
    struct CtxGuard {
        api: &'static SspiApi,
        ctx: SecHandle,
        active: bool,
    }

    impl CtxGuard {
        fn new(api: &'static SspiApi) -> Self {
            Self {
                api,
                ctx: SecHandle::default(),
                active: false,
            }
        }

        fn handle_ptrs(&mut self) -> (*mut SecHandle, *mut SecHandle) {
            let out: *mut SecHandle = &mut self.ctx;
            let prev = if self.active { out } else { std::ptr::null_mut() };
            (prev, out)
        }

        fn is_active(&self) -> bool {
            self.active
        }

        fn mark_active(&mut self) {
            self.active = true;
        }

        fn ctx_mut(&mut self) -> &mut SecHandle {
            &mut self.ctx
        }

        fn take(mut self) -> SecHandle {
            self.active = false;
            self.ctx
        }
    }

    impl Drop for CtxGuard {
        fn drop(&mut self) {
            if self.active {
                // SAFETY: `self.ctx` was created by `AcceptSecurityContext` or
                // `InitializeSecurityContextW` and is deleted once on any early exit.
                unsafe { (self.api.delete_ctx)(&mut self.ctx) };
                self.active = false;
            }
        }
    }

    pub(super) struct SchannelStream<S: Read + Write> {
        stream: S,
        ctx: SecHandle,
        has_ctx: bool,
        sizes: SecPkgContextStreamSizes,
        /// Encrypted bytes read from `stream` awaiting decryption.
        enc_buf: Vec<u8>,
        /// True after `SEC_E_INCOMPLETE_MESSAGE` until more encrypted bytes are appended so
        /// retrying `read()` after a short socket timeout does not spin on `DecryptMessage`.
        need_more_input: bool,
        /// Consecutive `SEC_E_OK` records that yielded zero plaintext bytes (reset on any plaintext).
        consecutive_empty_records: usize,
        /// Decrypted plaintext awaiting `Read::read`.
        dec_buf: Vec<u8>,
        dec_pos: usize,
        eof: bool,
        creds: CredOwner,
    }

    impl<S: Read + Write> Drop for SchannelStream<S> {
        fn drop(&mut self) {
            if self.has_ctx {
                if let Ok(a) = api() {
                    // SAFETY: `self.ctx` was created by `AcceptSecurityContext` or
                    // `InitializeSecurityContextW` and is deleted strictly once before `creds` drops.
                    unsafe { (a.delete_ctx)(&mut self.ctx) };
                }
                self.has_ctx = false;
            }
        }
    }

    impl<S: Read + Write> SchannelStream<S> {
        pub(super) fn accept(
            creds: Arc<ServerCreds>,
            mut stream: S,
            deadline: Option<Instant>,
        ) -> Result<SchannelStream<S>, TlsError> {
            let a = api()?;
            let mut ctx_guard = CtxGuard::new(a);
            let mut enc_buf: Vec<u8> = Vec::new();
            let mut temp = [0u8; 8192];

            let flags = ASC_REQ_REPLAY_DETECT
                | ASC_REQ_SEQUENCE_DETECT
                | ASC_REQ_CONFIDENTIALITY
                | ASC_REQ_ALLOCATE_MEMORY
                | ASC_REQ_STREAM;

            for _step in 0..MAX_HANDSHAKE_STEPS {
                check_deadline(deadline)?;
                if enc_buf.is_empty() {
                    let n = read_more(&mut stream, &mut temp, &mut enc_buf, MAX_HANDSHAKE_BYTES, deadline)?;
                    if n == 0 {
                        return Err(TlsError {
                            code: "handshake_failed",
                            message: "peer closed connection during TLS handshake".into(),
                            os_code: None,
                        });
                    }
                }
                let mut in_bufs = [
                    SecBuffer {
                        cb_buffer: enc_buf.len() as u32,
                        buffer_type: SECBUFFER_TOKEN,
                        pv_buffer: enc_buf.as_mut_ptr().cast(),
                    },
                    SecBuffer::EMPTY,
                ];
                let mut in_desc = SecBufferDesc {
                    ul_version: SECBUFFER_VERSION,
                    c_buffers: 2,
                    p_buffers: in_bufs.as_mut_ptr(),
                };
                let mut out_bufs = [
                    SecBuffer {
                        cb_buffer: 0,
                        buffer_type: SECBUFFER_TOKEN,
                        pv_buffer: std::ptr::null_mut(),
                    },
                    SecBuffer::EMPTY,
                ];
                let mut out_desc = SecBufferDesc {
                    ul_version: SECBUFFER_VERSION,
                    c_buffers: 2,
                    p_buffers: out_bufs.as_mut_ptr(),
                };
                let mut out_attrs = 0u32;
                let mut expiry = 0i64;
                let (prev_ctx, out_ctx) = ctx_guard.handle_ptrs();

                // SAFETY: `creds.cred` is valid; `in_desc`/`out_desc` point to live `SecBuffer` arrays;
                // `AcceptSecurityContext` allocates `out_bufs[0]` which we free below.
                let status = unsafe {
                    (a.accept_ctx)(
                        (&creds.cred as *const SecHandle).cast_mut(),
                        prev_ctx,
                        &mut in_desc,
                        flags,
                        SECURITY_NATIVE_DREP,
                        out_ctx,
                        &mut out_desc,
                        &mut out_attrs,
                        &mut expiry,
                    )
                };

                if status == SEC_E_INCOMPLETE_MESSAGE {
                    free_sec_buffers(a, &mut out_bufs);
                    let n = read_more(&mut stream, &mut temp, &mut enc_buf, MAX_HANDSHAKE_BYTES, deadline)?;
                    if n == 0 {
                        return Err(TlsError {
                            code: "handshake_failed",
                            message: "unexpected EOF mid-TLS handshake record".into(),
                            os_code: None,
                        });
                    }
                    continue;
                }

                if matches!(
                    status,
                    SEC_E_OK | SEC_I_CONTINUE_NEEDED | SEC_I_COMPLETE_NEEDED | SEC_I_COMPLETE_AND_CONTINUE
                ) {
                    ctx_guard.mark_active();
                }

                // Write any handshake response token SChannel produced before handling status.
                let write_res = write_sec_token(a, &mut stream, &mut out_bufs);
                free_sec_buffers(a, &mut out_bufs);
                write_res?;

                // Preserve any `SECBUFFER_EXTRA` trailing bytes (e.g., pipelined application data).
                consume_input_keeping_extra(&mut enc_buf, &in_bufs);

                match status {
                    SEC_E_OK => {
                        let sizes = finish_handshake(a, ctx_guard.ctx_mut())?;
                        let ctx = ctx_guard.take();
                        return Ok(SchannelStream {
                            stream,
                            ctx,
                            has_ctx: true,
                            sizes,
                            enc_buf,
                            need_more_input: false,
                            consecutive_empty_records: 0,
                            dec_buf: Vec::new(),
                            dec_pos: 0,
                            eof: false,
                            creds: CredOwner::Server(creds),
                        });
                    }
                    SEC_I_CONTINUE_NEEDED => continue,
                    other => {
                        return Err(TlsError {
                            code: "handshake_failed",
                            message: "AcceptSecurityContext failed".into(),
                            os_code: Some(other as u32),
                        });
                    }
                }
            }

            Err(TlsError {
                code: "handshake_failed",
                message: "TLS server handshake exceeded maximum step limit".into(),
                os_code: None,
            })
        }

        pub(super) fn connect_client(
            mut stream: S,
            config: &TlsClientConfig,
            deadline: Option<Instant>,
        ) -> Result<SchannelStream<S>, TlsError> {
            if !config.accept_invalid_certs_for_test
                && config
                    .server_name
                    .as_deref()
                    .map(str::trim)
                    .is_none_or(|s| s.is_empty() || s.contains('\0'))
            {
                return Err(TlsError {
                    code: "invalid_config",
                    message: "SChannel client requires server_name when certificate validation is enabled".into(),
                    os_code: None,
                });
            }
            let a = api()?;
            let creds = ClientCreds::new(config)?;
            let mut ctx_guard = CtxGuard::new(a);
            let mut enc_buf: Vec<u8> = Vec::new();
            let mut temp = [0u8; 8192];
            let target_w = config.server_name.as_deref().map(wide);
            let target_ptr = target_w.as_ref().map_or(std::ptr::null(), |w| w.as_ptr());

            let mut flags = ISC_REQ_REPLAY_DETECT
                | ISC_REQ_SEQUENCE_DETECT
                | ISC_REQ_CONFIDENTIALITY
                | ISC_REQ_ALLOCATE_MEMORY
                | ISC_REQ_STREAM;
            if config.accept_invalid_certs_for_test {
                flags |= ISC_REQ_MANUAL_CRED_VALIDATION;
            }

            for step in 0..MAX_HANDSHAKE_STEPS {
                check_deadline(deadline)?;
                let mut in_bufs = [
                    SecBuffer {
                        cb_buffer: enc_buf.len() as u32,
                        buffer_type: SECBUFFER_TOKEN,
                        pv_buffer: enc_buf.as_mut_ptr().cast(),
                    },
                    SecBuffer::EMPTY,
                ];
                let mut in_desc = SecBufferDesc {
                    ul_version: SECBUFFER_VERSION,
                    c_buffers: 2,
                    p_buffers: in_bufs.as_mut_ptr(),
                };
                let mut out_bufs = [
                    SecBuffer {
                        cb_buffer: 0,
                        buffer_type: SECBUFFER_TOKEN,
                        pv_buffer: std::ptr::null_mut(),
                    },
                    SecBuffer::EMPTY,
                ];
                let mut out_desc = SecBufferDesc {
                    ul_version: SECBUFFER_VERSION,
                    c_buffers: 2,
                    p_buffers: out_bufs.as_mut_ptr(),
                };
                let mut out_attrs = 0u32;
                let mut expiry = 0i64;
                let in_ptr = if ctx_guard.is_active() {
                    &mut in_desc as *mut SecBufferDesc
                } else {
                    std::ptr::null_mut()
                };
                let (prev_ctx, out_ctx) = ctx_guard.handle_ptrs();

                // SAFETY: `creds.cred` is valid; `target_ptr` is null or NUL-terminated UTF-16;
                // input/output buffer descriptors are valid for the call.
                let status = unsafe {
                    (a.init_ctx)(
                        (&creds.cred as *const SecHandle).cast_mut(),
                        prev_ctx,
                        target_ptr,
                        flags,
                        0,
                        SECURITY_NATIVE_DREP,
                        in_ptr,
                        0,
                        out_ctx,
                        &mut out_desc,
                        &mut out_attrs,
                        &mut expiry,
                    )
                };

                if status == SEC_E_INCOMPLETE_MESSAGE {
                    free_sec_buffers(a, &mut out_bufs);
                    let n = read_more(&mut stream, &mut temp, &mut enc_buf, MAX_HANDSHAKE_BYTES, deadline)?;
                    if n == 0 {
                        return Err(TlsError {
                            code: "handshake_failed",
                            message: "server closed connection mid-TLS handshake".into(),
                            os_code: None,
                        });
                    }
                    continue;
                }

                if matches!(
                    status,
                    SEC_E_OK | SEC_I_CONTINUE_NEEDED | SEC_I_COMPLETE_NEEDED | SEC_I_COMPLETE_AND_CONTINUE
                ) {
                    ctx_guard.mark_active();
                }

                let write_res = write_sec_token(a, &mut stream, &mut out_bufs);
                free_sec_buffers(a, &mut out_bufs);
                write_res?;

                if step > 0 {
                    consume_input_keeping_extra(&mut enc_buf, &in_bufs);
                }

                match status {
                    SEC_E_OK => {
                        let sizes = finish_handshake(a, ctx_guard.ctx_mut())?;
                        let ctx = ctx_guard.take();
                        return Ok(SchannelStream {
                            stream,
                            ctx,
                            has_ctx: true,
                            sizes,
                            enc_buf,
                            need_more_input: false,
                            consecutive_empty_records: 0,
                            dec_buf: Vec::new(),
                            dec_pos: 0,
                            eof: false,
                            creds: CredOwner::Client(creds),
                        });
                    }
                    SEC_I_CONTINUE_NEEDED => {
                        if enc_buf.is_empty() {
                            let n = read_more(&mut stream, &mut temp, &mut enc_buf, MAX_HANDSHAKE_BYTES, deadline)?;
                            if n == 0 {
                                return Err(TlsError {
                                    code: "handshake_failed",
                                    message: "server closed connection awaiting next TLS handshake flight".into(),
                                    os_code: None,
                                });
                            }
                        }
                    }
                    other => {
                        return Err(TlsError {
                            code: "handshake_failed",
                            message: "InitializeSecurityContextW failed".into(),
                            os_code: Some(other as u32),
                        });
                    }
                }
            }

            Err(TlsError {
                code: "handshake_failed",
                message: "TLS client handshake exceeded maximum step limit".into(),
                os_code: None,
            })
        }

        pub(super) fn get_ref(&self) -> &S {
            &self.stream
        }

        pub(super) fn get_mut(&mut self) -> &mut S {
            &mut self.stream
        }

        pub(super) fn into_inner(mut self) -> S {
            if self.has_ctx {
                if let Ok(a) = api() {
                    // SAFETY: delete context before moving `self.stream` out; `has_ctx` becomes false.
                    unsafe { (a.delete_ctx)(&mut self.ctx) };
                }
                self.has_ctx = false;
            }
            // SAFETY: extract `stream` while ensuring `Drop` sees `has_ctx == false` (we can't
            // move out of a `Drop` type directly without replacing `stream`, so we use `ManuallyDrop`).
            let mut this = std::mem::ManuallyDrop::new(self);
            // SAFETY: read `stream` and drop `creds`/`enc_buf`/`dec_buf` exactly once.
            unsafe {
                let stream = std::ptr::read(&this.stream);
                std::ptr::drop_in_place(&mut this.enc_buf);
                std::ptr::drop_in_place(&mut this.dec_buf);
                std::ptr::drop_in_place(&mut this.creds);
                stream
            }
        }

        pub(super) fn shutdown(&mut self) -> io::Result<()> {
            if !self.has_ctx {
                return Ok(());
            }
            let a = api().map_err(|e| io::Error::other(e.to_string()))?;
            let mut token = SCHANNEL_SHUTDOWN;
            let mut ctrl_buf = [SecBuffer {
                cb_buffer: size_of::<u32>() as u32,
                buffer_type: SECBUFFER_TOKEN,
                pv_buffer: (&mut token as *mut u32).cast(),
            }];
            let mut ctrl_desc = SecBufferDesc {
                ul_version: SECBUFFER_VERSION,
                c_buffers: 1,
                p_buffers: ctrl_buf.as_mut_ptr(),
            };
            // SAFETY: `self.ctx` is live; `ctrl_desc` points to the 4-byte `SCHANNEL_SHUTDOWN` token.
            let status = unsafe { (a.apply_ctrl)(&mut self.ctx, &mut ctrl_desc) };
            if status != SEC_E_OK {
                return Err(io::Error::other(format!("ApplyControlToken(SCHANNEL_SHUTDOWN) failed: {status:#x}")));
            }
            let mut out_bufs = [
                SecBuffer {
                    cb_buffer: 0,
                    buffer_type: SECBUFFER_TOKEN,
                    pv_buffer: std::ptr::null_mut(),
                },
                SecBuffer::EMPTY,
            ];
            let mut out_desc = SecBufferDesc {
                ul_version: SECBUFFER_VERSION,
                c_buffers: 2,
                p_buffers: out_bufs.as_mut_ptr(),
            };
            let mut attrs = 0u32;
            let mut expiry = 0i64;
            // Derive a single raw context pointer so we never form two aliasing `&mut self.ctx`
            // references in the same FFI call.
            let ctx_ptr: *mut SecHandle = &mut self.ctx;
            let status = if self.creds.is_server() {
                // SAFETY: generates the TLS `close_notify` alert token for an active server
                // context; `ctx_ptr` is derived once and valid for the duration of the call.
                unsafe {
                    (a.accept_ctx)(
                        self.creds.handle_ptr(),
                        ctx_ptr,
                        std::ptr::null_mut(),
                        ASC_REQ_ALLOCATE_MEMORY | ASC_REQ_STREAM,
                        SECURITY_NATIVE_DREP,
                        ctx_ptr,
                        &mut out_desc,
                        &mut attrs,
                        &mut expiry,
                    )
                }
            } else {
                // SAFETY: generates the TLS `close_notify` alert token for an active client
                // context; `ctx_ptr` is derived once and valid for the duration of the call.
                unsafe {
                    (a.init_ctx)(
                        self.creds.handle_ptr(),
                        ctx_ptr,
                        std::ptr::null(),
                        ISC_REQ_ALLOCATE_MEMORY | ISC_REQ_STREAM,
                        0,
                        SECURITY_NATIVE_DREP,
                        std::ptr::null_mut(),
                        0,
                        ctx_ptr,
                        &mut out_desc,
                        &mut attrs,
                        &mut expiry,
                    )
                }
            };
            let res = if status == SEC_E_OK || status == SEC_I_CONTEXT_EXPIRED {
                write_sec_token(a, &mut self.stream, &mut out_bufs).map_err(|e| io::Error::other(e.to_string()))
            } else {
                Ok(())
            };
            free_sec_buffers(a, &mut out_bufs);
            res
        }

        pub(super) fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if out.is_empty() {
                return Ok(0);
            }
            let mut incomplete_steps: usize = 0;
            loop {
                if self.dec_pos < self.dec_buf.len() {
                    let avail = self.dec_buf.len() - self.dec_pos;
                    let n = avail.min(out.len());
                    out[..n].copy_from_slice(&self.dec_buf[self.dec_pos..self.dec_pos + n]);
                    self.dec_pos += n;
                    if self.dec_pos == self.dec_buf.len() {
                        self.dec_buf.clear();
                        self.dec_pos = 0;
                    }
                    return Ok(n);
                }
                if self.eof {
                    return Ok(0);
                }
                if self.enc_buf.is_empty() || self.need_more_input {
                    if self.enc_buf.len() >= MAX_ENCRYPTED_BUF {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "TLS record exceeds maximum encrypted buffer size",
                        ));
                    }
                    let mut tmp = [0u8; 8192];
                    let take = tmp.len().min(MAX_ENCRYPTED_BUF - self.enc_buf.len());
                    let n = self.stream.read(&mut tmp[..take])?;
                    if n == 0 {
                        if self.enc_buf.is_empty() {
                            self.eof = true;
                            return Ok(0);
                        }
                        return Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "peer closed connection mid-TLS record",
                        ));
                    }
                    self.enc_buf.extend_from_slice(&tmp[..n]);
                    self.need_more_input = false;
                }

                let a = api().map_err(|e| io::Error::other(e.to_string()))?;
                let mut bufs = [
                    SecBuffer {
                        cb_buffer: self.enc_buf.len() as u32,
                        buffer_type: SECBUFFER_DATA,
                        pv_buffer: self.enc_buf.as_mut_ptr().cast(),
                    },
                    SecBuffer::EMPTY,
                    SecBuffer::EMPTY,
                    SecBuffer::EMPTY,
                ];
                let mut desc = SecBufferDesc {
                    ul_version: SECBUFFER_VERSION,
                    c_buffers: 4,
                    p_buffers: bufs.as_mut_ptr(),
                };
                // SAFETY: `self.ctx` is an established SChannel context; `bufs[0]` points to
                // `self.enc_buf` which stays live for the duration of `DecryptMessage`.
                let status = unsafe { (a.decrypt)(&mut self.ctx, &mut desc, 0, std::ptr::null_mut()) };
                match status {
                    SEC_E_OK => {
                        let mut extra_range: Option<(usize, usize)> = None;
                        let mut produced_plain: usize = 0;
                        let base = self.enc_buf.as_ptr() as usize;
                        let buf_len = self.enc_buf.len();
                        for b in &bufs {
                            if b.buffer_type == SECBUFFER_DATA && b.cb_buffer > 0 {
                                let Some((off, end)) = checked_subslice_range(base, buf_len, b.pv_buffer, b.cb_buffer)
                                else {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        "SChannel DecryptMessage returned out-of-range SECBUFFER_DATA buffer",
                                    ));
                                };
                                self.dec_buf.extend_from_slice(&self.enc_buf[off..end]);
                                produced_plain += end - off;
                            } else if b.buffer_type == SECBUFFER_EXTRA && b.cb_buffer > 0 {
                                let Some((off, end)) = checked_subslice_range(base, buf_len, b.pv_buffer, b.cb_buffer)
                                else {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        "SChannel DecryptMessage returned out-of-range SECBUFFER_EXTRA buffer",
                                    ));
                                };
                                extra_range = Some((off, end - off));
                            }
                        }
                        if let Some((off, len)) = extra_range {
                            self.enc_buf.copy_within(off..off + len, 0);
                            self.enc_buf.truncate(len);
                        } else {
                            self.enc_buf.clear();
                        }
                        if produced_plain > 0 {
                            self.consecutive_empty_records = 0;
                        } else {
                            self.consecutive_empty_records += 1;
                            if self.consecutive_empty_records > MAX_EMPTY_RECORDS {
                                return Err(io::Error::new(
                                    io::ErrorKind::InvalidData,
                                    "too many consecutive empty TLS records",
                                ));
                            }
                        }
                    }
                    SEC_E_INCOMPLETE_MESSAGE => {
                        if self.enc_buf.len() >= MAX_ENCRYPTED_BUF {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "TLS record exceeds maximum encrypted buffer size",
                            ));
                        }
                        self.need_more_input = true;
                        incomplete_steps += 1;
                        if incomplete_steps >= MAX_INCOMPLETE_STEPS {
                            return Err(io::Error::new(
                                io::ErrorKind::WouldBlock,
                                "incomplete TLS record; yield for deadline check",
                            ));
                        }
                    }
                    SEC_I_CONTEXT_EXPIRED => {
                        self.enc_buf.clear();
                        self.eof = true;
                        return Ok(0);
                    }
                    SEC_I_RENEGOTIATE => {
                        // Refuse mid-stream renegotiation cleanly (fail closed on HTTP/1.1 MCP).
                        return Err(io::Error::new(
                            io::ErrorKind::ConnectionAborted,
                            "TLS renegotiation is not supported on this connection",
                        ));
                    }
                    other => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("SChannel DecryptMessage failed ({other:#x})"),
                        ));
                    }
                }
            }
        }

        pub(super) fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            let a = api().map_err(|e| io::Error::other(e.to_string()))?;
            let max_msg = (self.sizes.cb_maximum_message as usize).max(1);
            let chunk = &buf[..buf.len().min(max_msg)];
            let hdr = self.sizes.cb_header as usize;
            let trl = self.sizes.cb_trailer as usize;
            let mut frame = vec![0u8; hdr + chunk.len() + trl];
            frame[hdr..hdr + chunk.len()].copy_from_slice(chunk);

            let mut bufs = [
                SecBuffer {
                    cb_buffer: hdr as u32,
                    buffer_type: SECBUFFER_STREAM_HEADER,
                    pv_buffer: frame.as_mut_ptr().cast(),
                },
                SecBuffer {
                    cb_buffer: chunk.len() as u32,
                    buffer_type: SECBUFFER_DATA,
                    // SAFETY: `hdr <= frame.len()`.
                    pv_buffer: unsafe { frame.as_mut_ptr().add(hdr) }.cast(),
                },
                SecBuffer {
                    cb_buffer: trl as u32,
                    buffer_type: SECBUFFER_STREAM_TRAILER,
                    // SAFETY: `hdr + chunk.len() <= frame.len()`.
                    pv_buffer: unsafe { frame.as_mut_ptr().add(hdr + chunk.len()) }.cast(),
                },
                SecBuffer::EMPTY,
            ];
            let mut desc = SecBufferDesc {
                ul_version: SECBUFFER_VERSION,
                c_buffers: 4,
                p_buffers: bufs.as_mut_ptr(),
            };
            // SAFETY: `self.ctx` is established; the 3 buffers partition `frame` with exact
            // header/data/trailer sizes returned by `SECPKG_ATTR_STREAM_SIZES`.
            let status = unsafe { (a.encrypt)(&mut self.ctx, 0, &mut desc, 0) };
            if status != SEC_E_OK {
                return Err(io::Error::other(format!("SChannel EncryptMessage failed ({status:#x})")));
            }
            let b0 = bufs[0].cb_buffer as usize;
            let b1 = bufs[1].cb_buffer as usize;
            let b2 = bufs[2].cb_buffer as usize;
            if b0 > hdr || b1 > chunk.len() || b2 > trl {
                return Err(io::Error::other(
                    "SChannel EncryptMessage returned out-of-bounds buffer length",
                ));
            }
            self.stream.write_all(&frame[..b0])?;
            self.stream.write_all(&frame[hdr..hdr + b1])?;
            self.stream.write_all(&frame[hdr + chunk.len()..hdr + chunk.len() + b2])?;
            Ok(chunk.len())
        }

        pub(super) fn flush(&mut self) -> io::Result<()> {
            self.stream.flush()
        }

        #[cfg(test)]
        pub(super) fn write_empty_record_for_test(&mut self) -> io::Result<()> {
            let a = api().map_err(|e| io::Error::other(e.to_string()))?;
            let hdr = self.sizes.cb_header as usize;
            let trl = self.sizes.cb_trailer as usize;
            let mut frame = vec![0u8; hdr + trl];
            let mut bufs = [
                SecBuffer {
                    cb_buffer: hdr as u32,
                    buffer_type: SECBUFFER_STREAM_HEADER,
                    pv_buffer: frame.as_mut_ptr().cast(),
                },
                SecBuffer {
                    cb_buffer: 0,
                    buffer_type: SECBUFFER_DATA,
                    // SAFETY: `hdr <= frame.len()`.
                    pv_buffer: unsafe { frame.as_mut_ptr().add(hdr) }.cast(),
                },
                SecBuffer {
                    cb_buffer: trl as u32,
                    buffer_type: SECBUFFER_STREAM_TRAILER,
                    // SAFETY: `hdr <= frame.len()`.
                    pv_buffer: unsafe { frame.as_mut_ptr().add(hdr) }.cast(),
                },
                SecBuffer::EMPTY,
            ];
            let mut desc = SecBufferDesc {
                ul_version: SECBUFFER_VERSION,
                c_buffers: 4,
                p_buffers: bufs.as_mut_ptr(),
            };
            // SAFETY: `self.ctx` is established; the 3 buffers partition `frame` with header/0-byte data/trailer.
            let status = unsafe { (a.encrypt)(&mut self.ctx, 0, &mut desc, 0) };
            if status != SEC_E_OK {
                return Err(io::Error::other(format!("SChannel EncryptMessage(empty) failed ({status:#x})")));
            }
            let b0 = bufs[0].cb_buffer as usize;
            let b1 = bufs[1].cb_buffer as usize;
            let b2 = bufs[2].cb_buffer as usize;
            if b0 > hdr || b1 > 0 || b2 > trl {
                return Err(io::Error::other("SChannel EncryptMessage(empty) returned out-of-bounds buffer length"));
            }
            self.stream.write_all(&frame[..b0])?;
            self.stream.write_all(&frame[hdr..hdr + b2])?;
            self.stream.flush()
        }
    }

    /// Validates that an in-place SSPI buffer pointer/length lies completely within
    /// `[base, base + buf_len]` without overflow, returning `(offset, end)` for safe slicing.
    pub(super) fn checked_subslice_range(
        base: usize,
        buf_len: usize,
        pv_buffer: *mut c_void,
        cb_buffer: u32,
    ) -> Option<(usize, usize)> {
        if pv_buffer.is_null() {
            return None;
        }
        let len = cb_buffer as usize;
        let off = (pv_buffer as usize).checked_sub(base)?;
        let end = off.checked_add(len)?;
        (end <= buf_len).then_some((off, end))
    }

    fn check_deadline(deadline: Option<Instant>) -> Result<(), TlsError> {
        if let Some(d) = deadline {
            if Instant::now() >= d {
                return Err(TlsError {
                    code: "handshake_timeout",
                    message: "TLS handshake exceeded cumulative deadline".into(),
                    os_code: None,
                });
            }
        }
        Ok(())
    }

    fn finish_handshake(a: &SspiApi, ctx: &mut SecHandle) -> Result<SecPkgContextStreamSizes, TlsError> {
        let mut conn_info = SecPkgContextConnectionInfo::default();
        // SAFETY: queries `SECPKG_ATTR_CONNECTION_INFO` into properly sized struct.
        let status = unsafe {
            (a.query_attr)(
                ctx,
                SECPKG_ATTR_CONNECTION_INFO,
                (&mut conn_info as *mut SecPkgContextConnectionInfo).cast(),
            )
        };
        if status != SEC_E_OK {
            return Err(TlsError {
                code: "handshake_failed",
                message: "QueryContextAttributesW(CONNECTION_INFO) failed".into(),
                os_code: Some(status as u32),
            });
        }
        if conn_info.dw_protocol & TLS12_PLUS_MASK == 0 {
            return Err(TlsError {
                code: "weak_protocol",
                message: format!("refused TLS protocol {:#x}: TLS 1.2 or 1.3 required", conn_info.dw_protocol),
                os_code: None,
            });
        }

        let mut sizes = SecPkgContextStreamSizes::default();
        // SAFETY: queries `SECPKG_ATTR_STREAM_SIZES` into properly sized struct.
        let status = unsafe {
            (a.query_attr)(
                ctx,
                SECPKG_ATTR_STREAM_SIZES,
                (&mut sizes as *mut SecPkgContextStreamSizes).cast(),
            )
        };
        if status != SEC_E_OK || sizes.cb_maximum_message == 0 {
            return Err(TlsError {
                code: "handshake_failed",
                message: "QueryContextAttributesW(STREAM_SIZES) failed".into(),
                os_code: Some(status as u32),
            });
        }
        Ok(sizes)
    }

    fn read_more<S: Read>(
        stream: &mut S,
        tmp: &mut [u8],
        buf: &mut Vec<u8>,
        max: usize,
        deadline: Option<Instant>,
    ) -> Result<usize, TlsError> {
        check_deadline(deadline)?;
        if buf.len() >= max {
            return Err(TlsError {
                code: "handshake_too_large",
                message: format!("TLS handshake exceeded {max}-byte ceiling"),
                os_code: None,
            });
        }
        let take = tmp.len().min(max - buf.len());
        loop {
            check_deadline(deadline)?;
            match stream.read(&mut tmp[..take]) {
                Ok(n) => {
                    buf.extend_from_slice(&tmp[..n]);
                    return Ok(n);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {
                    if deadline.is_some_and(|d| Instant::now() >= d) {
                        return Err(TlsError {
                            code: "handshake_timeout",
                            message: "TLS handshake exceeded cumulative deadline".into(),
                            os_code: e.raw_os_error().map(|c| c as u32),
                        });
                    }
                    return Err(TlsError {
                        code: "io_error",
                        message: format!("TLS handshake read failed: {e}"),
                        os_code: e.raw_os_error().map(|c| c as u32),
                    });
                }
                Err(e) => {
                    return Err(TlsError {
                        code: "io_error",
                        message: format!("TLS handshake read failed: {e}"),
                        os_code: e.raw_os_error().map(|c| c as u32),
                    });
                }
            }
        }
    }

    fn write_sec_token<S: Write>(_a: &SspiApi, stream: &mut S, out_bufs: &mut [SecBuffer]) -> Result<(), TlsError> {
        for b in out_bufs.iter() {
            if b.buffer_type == SECBUFFER_TOKEN && b.cb_buffer > 0 && !b.pv_buffer.is_null() {
                // SAFETY: `AcceptSecurityContext` / `InitializeSecurityContextW` allocated
                // `cb_buffer` readable bytes at `pv_buffer`.
                let slice = unsafe { std::slice::from_raw_parts(b.pv_buffer.cast::<u8>(), b.cb_buffer as usize) };
                stream.write_all(slice).map_err(|e| TlsError {
                    code: "io_error",
                    message: format!("TLS handshake write failed: {e}"),
                    os_code: e.raw_os_error().map(|c| c as u32),
                })?;
                stream.flush().map_err(|e| TlsError {
                    code: "io_error",
                    message: format!("TLS handshake flush failed: {e}"),
                    os_code: e.raw_os_error().map(|c| c as u32),
                })?;
            }
        }
        Ok(())
    }

    fn free_sec_buffers(a: &SspiApi, out_bufs: &mut [SecBuffer]) {
        for b in out_bufs.iter_mut() {
            if !b.pv_buffer.is_null() {
                // SAFETY: buffer was allocated by SChannel (`*_REQ_ALLOCATE_MEMORY`) and is freed once.
                unsafe { (a.free_buf)(b.pv_buffer) };
                b.pv_buffer = std::ptr::null_mut();
                b.cb_buffer = 0;
            }
        }
    }

    fn consume_input_keeping_extra(enc_buf: &mut Vec<u8>, in_bufs: &[SecBuffer]) {
        if let Some(extra) = in_bufs.iter().find(|b| b.buffer_type == SECBUFFER_EXTRA && b.cb_buffer > 0) {
            let extra_len = extra.cb_buffer as usize;
            if extra_len < enc_buf.len() {
                let start = enc_buf.len() - extra_len;
                enc_buf.copy_within(start.., 0);
                enc_buf.truncate(extra_len);
                return;
            }
        }
        enc_buf.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbprint_parser_accepts_sha1_and_sha256_and_rejects_bad() {
        let sha1 = parse_thumbprint_hex("aa:bb:cc:dd:ee:00:11:22:33:44:55:66:77:88:99:aa:bb:cc:dd:ee").unwrap();
        assert_eq!(sha1.len(), 20);
        assert_eq!(sha1[0], 0xaa);
        assert_eq!(sha1[19], 0xee);

        let sha256 = parse_thumbprint_hex(&"ab".repeat(32)).unwrap();
        assert_eq!(sha256.len(), 32);

        assert_eq!(parse_thumbprint_hex("1234").unwrap_err().code, "invalid_thumbprint");
        assert_eq!(parse_thumbprint_hex(&"zz".repeat(20)).unwrap_err().code, "invalid_thumbprint");
    }

    #[cfg(windows)]
    #[test]
    fn schannel_tls_roundtrip_small_and_multichunk() {
        use std::net::{TcpListener, TcpStream};
        use std::thread;

        let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
            common_name: "localhost".into(),
        })
        .expect("ephemeral SChannel acceptor");

        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("loopback listener");
        let addr = listener.local_addr().unwrap();

        // Transfer > 32 KiB (multiple SChannel TLS records) in both directions.
        let payload: Vec<u8> = (0..40_000usize).map(|i| ((i * 31 + 7) & 0xff) as u8).collect();
        let expected = payload.clone();

        let server_handle = thread::spawn(move || {
            let (tcp, _) = listener.accept().expect("accept tcp");
            let mut tls = acceptor.accept(tcp).expect("SChannel server accept");
            let mut received = vec![0u8; expected.len()];
            tls.read_exact(&mut received).expect("server read_exact");
            assert_eq!(received, expected);
            tls.write_all(&received).expect("server echo write_all");
            tls.flush().expect("server flush");
            tls.shutdown().expect("server close_notify");
        });

        let tcp = TcpStream::connect(addr).expect("connect tcp");
        let mut client = TlsStream::connect_client(
            tcp,
            &TlsClientConfig {
                server_name: Some("localhost".into()),
                accept_invalid_certs_for_test: true,
            },
        )
        .expect("SChannel client connect");
        client.write_all(&payload).expect("client write_all");
        client.flush().expect("client flush");

        let mut echoed = vec![0u8; payload.len()];
        client.read_exact(&mut echoed).expect("client read_exact");
        assert_eq!(echoed, payload);
        client.shutdown().expect("client close_notify");
        server_handle.join().expect("server thread joined");
    }

    #[cfg(windows)]
    #[test]
    fn schannel_rejects_untrusted_self_signed_cert_by_default() {
        use std::net::{TcpListener, TcpStream};
        use std::thread;

        let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
            common_name: "localhost".into(),
        })
        .expect("ephemeral SChannel acceptor");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            if let Ok((tcp, _)) = listener.accept() {
                let _ = acceptor.accept(tcp);
            }
        });

        let tcp = TcpStream::connect(addr).unwrap();
        let err = TlsStream::connect_client(
            tcp,
            &TlsClientConfig {
                server_name: Some("localhost".into()),
                accept_invalid_certs_for_test: false,
            },
        )
        .err()
        .expect("untrusted self-signed cert must be rejected when validation is enabled");
        assert_eq!(err.code, "handshake_failed");
        let _ = server.join();
    }

    #[test]
    fn connect_client_requires_server_name_unless_invalid_certs_allowed() {
        let cursor = std::io::Cursor::new(Vec::<u8>::new());
        let err = TlsStream::connect_client(
            cursor,
            &TlsClientConfig {
                server_name: None,
                accept_invalid_certs_for_test: false,
            },
        )
        .err()
        .expect("missing server_name must fail closed");
        assert_eq!(err.code, "invalid_config");

        let cursor2 = std::io::Cursor::new(Vec::<u8>::new());
        let err2 = TlsStream::connect_client(
            cursor2,
            &TlsClientConfig {
                server_name: Some("   ".into()),
                accept_invalid_certs_for_test: false,
            },
        )
        .err()
        .expect("blank server_name must fail closed");
        assert_eq!(err2.code, "invalid_config");
    }

    #[cfg(windows)]
    #[test]
    fn schannel_accept_with_deadline_kills_slow_loris_handshake() {
        use std::net::{TcpListener, TcpStream};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use std::thread;
        use std::time::{Duration, Instant};

        let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
            common_name: "localhost".into(),
        })
        .expect("ephemeral SChannel acceptor");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_client = Arc::clone(&stop);

        // Slow-loris peer trickles 1 byte of a partial TLS record header every 40ms.
        let client = thread::spawn(move || {
            let mut tcp = TcpStream::connect(addr).unwrap();
            let header = [0x16u8, 0x03, 0x01, 0x00, 0x40];
            for i in 0..50usize {
                if stop_client.load(Ordering::SeqCst) {
                    break;
                }
                let b = header.get(i).copied().unwrap_or(0x00);
                if tcp.write_all(&[b]).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(40));
            }
        });

        let (tcp, _) = listener.accept().unwrap();
        tcp.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        let deadline = Instant::now() + Duration::from_millis(180);
        let err = acceptor
            .accept_with_deadline(tcp, Some(deadline))
            .err()
            .expect("slow-loris handshake must fail with handshake_timeout");
        stop.store(true, Ordering::SeqCst);
        assert_eq!(err.code, "handshake_timeout", "unexpected error: {err}");
        let _ = client.join();
    }

    #[cfg(windows)]
    #[test]
    fn checked_subslice_range_validates_bounds() {
        use std::ffi::c_void;

        let buf = [0u8; 64];
        let base = buf.as_ptr() as usize;
        assert_eq!(windows::checked_subslice_range(base, 64, (base + 8) as *mut c_void, 16), Some((8, 24)));
        assert_eq!(windows::checked_subslice_range(base, 64, base as *mut c_void, 64), Some((0, 64)));
        assert_eq!(windows::checked_subslice_range(base, 64, std::ptr::null_mut(), 4), None);
        assert_eq!(windows::checked_subslice_range(base, 64, (base - 1) as *mut c_void, 4), None);
        assert_eq!(windows::checked_subslice_range(base, 64, (base + 60) as *mut c_void, 5), None);
        assert_eq!(windows::checked_subslice_range(base, 64, usize::MAX as *mut c_void, 16), None);
    }

    #[cfg(windows)]
    #[test]
    fn schannel_rejects_excessive_consecutive_empty_tls_records() {
        use std::net::{TcpListener, TcpStream};
        use std::thread;
        use std::time::Duration;

        let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
            common_name: "localhost".into(),
        })
        .expect("ephemeral SChannel acceptor");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut tls = acceptor.accept(tcp).expect("server accept");
            let mut buf = [0u8; 64];
            tls.read(&mut buf)
        });

        let tcp = TcpStream::connect(addr).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        tcp.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut client = TlsStream::connect_client(
            tcp,
            &TlsClientConfig {
                server_name: Some("localhost".into()),
                accept_invalid_certs_for_test: true,
            },
        )
        .expect("client connect");
        for _ in 0..=MAX_EMPTY_RECORDS + 2 {
            if client.inner.write_empty_record_for_test().is_err() {
                break;
            }
        }
        let err = server.join().unwrap().expect_err("consecutive empty TLS records must be rejected");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData, "unexpected error: {err}");
        assert!(err.to_string().contains("empty TLS records"), "{err}");
    }

    #[cfg(windows)]
    #[test]
    fn schannel_yields_would_block_after_max_incomplete_steps_and_resumes() {
        use std::net::{TcpListener, TcpStream};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use std::thread;
        use std::time::Duration;

        struct DripStream {
            inner: TcpStream,
            drip: Arc<AtomicBool>,
        }
        impl Read for DripStream {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                let take = if self.drip.load(Ordering::SeqCst) { buf.len().min(1) } else { buf.len() };
                self.inner.read(&mut buf[..take])
            }
        }
        impl Write for DripStream {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.inner.write(buf)
            }
            fn flush(&mut self) -> io::Result<()> {
                self.inner.flush()
            }
        }

        let acceptor = TlsServerAcceptor::new(&ServerCertConfig::EphemeralSelfSigned {
            common_name: "localhost".into(),
        })
        .expect("ephemeral SChannel acceptor");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let payload = b"hello after incomplete TLS yield!";

        let server = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let drip = Arc::new(AtomicBool::new(false));
            let mut tls = acceptor
                .accept(DripStream { inner: tcp, drip: Arc::clone(&drip) })
                .expect("server accept");
            drip.store(true, Ordering::SeqCst);

            let mut out = [0u8; 64];
            let first = tls.read(&mut out).expect_err("first drip read must yield WouldBlock");
            assert_eq!(first.kind(), io::ErrorKind::WouldBlock, "unexpected error: {first}");

            let mut got = Vec::new();
            while got.len() < payload.len() {
                match tls.read(&mut out) {
                    Ok(0) => break,
                    Ok(n) => got.extend_from_slice(&out[..n]),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                    Err(e) => panic!("unexpected read error: {e}"),
                }
            }
            got
        });

        let tcp = TcpStream::connect(addr).unwrap();
        let mut client = TlsStream::connect_client(
            tcp,
            &TlsClientConfig {
                server_name: Some("localhost".into()),
                accept_invalid_certs_for_test: true,
            },
        )
        .expect("client connect");
        client.write_all(payload).unwrap();
        client.flush().unwrap();
        let got = server.join().unwrap();
        assert_eq!(got, payload);
        let _ = client.shutdown();
    }
}
