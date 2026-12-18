//! Shared core for TinyPanel.
//!
//! Everything in this crate must be pure (no I/O) so it is easy to unit test
//! and safe to reuse from the agent, the CLI and future cloud services.

pub mod base64;
pub mod compose;
pub mod diagnose;
pub mod format;
pub mod kb;
pub mod prompt;
pub mod redact;
pub mod x509;

/// Crate version, exposed for `tiny version` and the health endpoint.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
