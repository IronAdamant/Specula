//! Authentication seam for the MCP server (Part 9 `P9-B`).
//!
//! By default ([`LoopbackOpen`]), loopback connections carry an empty [`SessionAuth`] (all fields
//! `None`) and existing loopback behavior is unchanged. Token-based and remote transports plug in
//! a custom [`Authenticator`] via [`crate::ServerConfig::authenticator`] without changing the
//! protocol layer or the engine's authority gate.

use std::fmt;

/// Verified authentication attributes attached to a [`crate::SessionInfo`].
///
/// Populated exclusively by the server's [`Authenticator`] (never from JSON-RPC params or
/// agent-supplied fields). Under [`LoopbackOpen`] all fields are `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionAuth {
    /// Stable identifier of the presented token (never the raw secret).
    pub token_id: Option<String>,
    /// Operator-verified authority role granted to this token (e.g. `owner`, `lead`, `reviewer`).
    pub granted_role: Option<String>,
    /// Optional agent name this token is bound to (the session may only act as this name).
    pub bound_name: Option<String>,
}

/// Why an [`Authenticator`] rejected an HTTP request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthError {
    /// HTTP status code (`401` Unauthorized or `403` Forbidden).
    pub status: u16,
    /// Secret-free error message returned to the client.
    pub message: String,
}

impl AuthError {
    pub fn unauthorized(message: impl Into<String>) -> AuthError {
        AuthError { status: 401, message: message.into() }
    }

    pub fn forbidden(message: impl Into<String>) -> AuthError {
        AuthError { status: 403, message: message.into() }
    }
}

impl fmt::Display for AuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HTTP {}: {}", self.status, self.message)
    }
}

impl std::error::Error for AuthError {}

/// Verifies incoming MCP HTTP requests from their `Authorization` header.
///
/// Implementations must never log or echo raw tokens or secrets in [`AuthError::message`] or
/// [`SessionAuth::token_id`].
pub trait Authenticator: Send + Sync {
    fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError>;
}

/// Default loopback authenticator: admits every request with empty [`SessionAuth`].
#[derive(Clone, Copy, Debug, Default)]
pub struct LoopbackOpen;

impl Authenticator for LoopbackOpen {
    fn authenticate(&self, _authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
        Ok(SessionAuth::default())
    }
}
