//! What the engines share to reach a server: TLS, SSH tunnels, sockets, and the masking of secrets in errors.

pub mod http;
pub mod mask;
pub(crate) mod socket;
pub(crate) mod tls;
pub mod tunnel;
