//! A socket to a server, plain or TLS, for the clients whose socket Datardo opens itself; and the errors of the system
//! with the code Node gave them (`ECONNREFUSED`, `ENOTFOUND`), which the runner reads (`runner.error`).

use crate::error::EngineError;
use rustls::ClientConfig;
use rustls::pki_types::ServerName;
use std::io;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;

/// A socket that reads and writes, plain or TLS.
pub(crate) trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

/// A socket, whatever it runs on.
pub(crate) type BoxStream = Box<dyn Stream>;

/// What a TLS socket is opened with: its configuration and the host its certificate is checked against.
#[derive(Clone)]
pub(crate) struct TlsSetup {
    pub(crate) config: Arc<ClientConfig>,
    pub(crate) server_name: ServerName<'static>,
}

/// An error of the system as Node said it: `connect ECONNREFUSED 127.0.0.1:6379`, with its code.
pub(crate) fn io_error(error: &io::Error, host: &str, port: u16) -> EngineError {
    let text = error.to_string();
    let code = match error.kind() {
        io::ErrorKind::ConnectionRefused => Some("ECONNREFUSED"),
        io::ErrorKind::ConnectionReset => Some("ECONNRESET"),
        io::ErrorKind::HostUnreachable | io::ErrorKind::NetworkUnreachable => Some("EHOSTUNREACH"),
        io::ErrorKind::TimedOut => Some("ETIMEDOUT"),
        _ if text.contains("lookup address") || text.contains("Name or service not known") => Some("ENOTFOUND"),
        _ => None,
    };
    match code {
        Some("ENOTFOUND") => EngineError::with_code(format!("getaddrinfo ENOTFOUND {host}"), "ENOTFOUND"),
        Some(code) => EngineError::with_code(format!("connect {code} {host}:{port}"), code),
        None => EngineError::new(format!("{host}:{port}: {text}")),
    }
}

/// Opens a socket to the server, and its TLS when there is one.
pub(crate) async fn open_stream(host: &str, port: u16, tls: Option<TlsSetup>) -> Result<BoxStream, EngineError> {
    let socket = TcpStream::connect((host, port)).await.map_err(|error| io_error(&error, host, port))?;
    // Commands are small and answered at once: they are not held back to be sent together.
    socket.set_nodelay(true).map_err(|error| io_error(&error, host, port))?;
    match tls {
        None => Ok(Box::new(socket)),
        Some(setup) => {
            let connector = tokio_rustls::TlsConnector::from(setup.config);
            let stream = connector
                .connect(setup.server_name, socket)
                .await
                .map_err(|error| EngineError::new(format!("TLS: {error}")))?;
            Ok(Box::new(stream))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_of_the_system_has_the_code_node_gave_it() {
        let refused = io_error(&io::Error::from(io::ErrorKind::ConnectionRefused), "127.0.0.1", 1);
        assert_eq!(refused.message, "connect ECONNREFUSED 127.0.0.1:1");
        assert_eq!(refused.code, Some("ECONNREFUSED".into()));
    }
}
