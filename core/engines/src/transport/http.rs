//! One `GET` over HTTP/1.1, on tokio and rustls with the system's authorities, for the only request Datardo sends to
//! the network by itself: the check for a newer version (`window.check-update`, R14.9). Ported from what `fetch` did
//! for `src/main/check-update.ts`: the headers given and no other (no cookie, no credentials), the redirects followed,
//! and at most `largest` bytes of the body read. No HTTP crate is used (D80).

use super::tls::tls_config;
use crate::settings::ClientTls;
use rustls::pki_types::ServerName;
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

/// How many redirects are followed, as `fetch` follows at most 20.
const MOST_REDIRECTS: usize = 20;

/// The reply of a `GET`: its status and its body as text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HttpReply {
    /// The status.
    pub status: u16,
    /// The body, as UTF-8 (lossy).
    pub body: String,
}

/// Why a `GET` has no reply.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HttpFailure {
    /// The time limit passed.
    TimedOut,
    /// The body is larger than allowed.
    TooLarge,
    /// The address, the network, TLS or the server's reply.
    Network,
}

/// An address split into what a request needs.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Address {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

/// Splits `http://host:port/path` or `https://…`; none for anything else.
fn address_of(url: &str) -> Option<Address> {
    let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
        (true, rest)
    } else {
        (false, url.strip_prefix("http://")?)
    };
    let (authority, path) = rest.find('/').map_or((rest, "/"), |at| (&rest[..at], &rest[at..]));
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(']') || authority.starts_with('[') => (host, port.parse().ok()?),
        _ => (authority, if secure { 443 } else { 80 }),
    };
    if host.is_empty() {
        return None;
    }
    let host = host.trim_start_matches('[').trim_end_matches(']').to_owned();
    Some(Address { secure, host, port, path: path.split('#').next().unwrap_or("/").to_owned() })
}

/// The address a redirect leads to, from the one it came from; none from `https` to `http`, which would send the rest
/// of the exchange in clear.
fn redirected(from: &Address, location: &str) -> Option<String> {
    if location.starts_with("http://") {
        return (!from.secure).then(|| location.to_owned());
    }
    if location.starts_with("https://") {
        return Some(location.to_owned());
    }
    let scheme = if from.secure { "https" } else { "http" };
    let path = if location.starts_with('/') {
        location.to_owned()
    } else {
        let folder = from.path.rsplit_once('/').map_or("", |(folder, _)| folder);
        format!("{folder}/{location}")
    };
    Some(format!("{scheme}://{}:{}{path}", from.host, from.port))
}

/// Sends `GET` to `url` with the headers given, following redirects, and reads at most `largest` bytes of the body,
/// within `time_limit`.
///
/// # Errors
/// [`HttpFailure`]: the time limit, a body too large, or anything else as [`HttpFailure::Network`].
pub async fn get(
    url: &str,
    headers: &[(&str, &str)],
    largest: u64,
    time_limit: Duration,
) -> Result<HttpReply, HttpFailure> {
    tokio::time::timeout(time_limit, follow(url, headers, largest)).await.map_err(|_| HttpFailure::TimedOut)?
}

async fn follow(url: &str, headers: &[(&str, &str)], largest: u64) -> Result<HttpReply, HttpFailure> {
    let mut url = url.to_owned();
    for _ in 0..=MOST_REDIRECTS {
        let address = address_of(&url).ok_or(HttpFailure::Network)?;
        let (status, location, body) = once(&address, headers, largest).await?;
        match (status, location) {
            (301 | 302 | 303 | 307 | 308, Some(location)) => {
                url = redirected(&address, &location).ok_or(HttpFailure::Network)?;
            }
            _ => return Ok(HttpReply { status, body: String::from_utf8_lossy(&body).into_owned() }),
        }
    }
    Err(HttpFailure::Network)
}

/// One request on its own connection: the status, the `Location`, and the body.
async fn once(
    address: &Address,
    headers: &[(&str, &str)],
    largest: u64,
) -> Result<(u16, Option<String>, Vec<u8>), HttpFailure> {
    let stream = TcpStream::connect((address.host.as_str(), address.port)).await.map_err(|_| HttpFailure::Network)?;
    if !address.secure {
        return exchange(stream, address, headers, largest).await;
    }
    let config = tls_config(&ClientTls::default()).await.map_err(|_| HttpFailure::Network)?;
    let name = ServerName::try_from(address.host.clone()).map_err(|_| HttpFailure::Network)?;
    let stream =
        tokio_rustls::TlsConnector::from(config).connect(name, stream).await.map_err(|_| HttpFailure::Network)?;
    exchange(stream, address, headers, largest).await
}

async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    address: &Address,
    headers: &[(&str, &str)],
    largest: u64,
) -> Result<(u16, Option<String>, Vec<u8>), HttpFailure> {
    let default_port = if address.secure { 443 } else { 80 };
    let host =
        if address.port == default_port { address.host.clone() } else { format!("{}:{}", address.host, address.port) };
    let mut head = format!("GET {} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n", address.path);
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await.map_err(|_| HttpFailure::Network)?;
    let mut reader = BufReader::new(stream);
    let status_line = line(&mut reader).await?;
    let status = status_line.split(' ').nth(1).and_then(|code| code.parse::<u16>().ok()).ok_or(HttpFailure::Network)?;
    let (mut length, mut chunked, mut location) = (None, false, None);
    loop {
        let header = line(&mut reader).await?;
        if header.is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else { continue };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        match name.as_str() {
            "content-length" => length = value.parse::<u64>().ok(),
            "transfer-encoding" => chunked = value.to_ascii_lowercase().contains("chunked"),
            "location" => location = Some(value.to_owned()),
            _ => {}
        }
    }
    let body = if chunked {
        chunks(&mut reader, largest).await?
    } else {
        if length.is_some_and(|length| length > largest) {
            return Err(HttpFailure::TooLarge);
        }
        at_most(&mut reader, length, largest).await?
    };
    Ok((status, location, body))
}

/// One line of the head, without its end.
async fn line<R: AsyncBufRead + Unpin>(reader: &mut R) -> Result<String, HttpFailure> {
    let mut bytes = Vec::new();
    (&mut *reader).take(16 * 1024).read_until(b'\n', &mut bytes).await.map_err(|_| HttpFailure::Network)?;
    if bytes.last() != Some(&b'\n') {
        return Err(HttpFailure::Network);
    }
    Ok(String::from_utf8_lossy(&bytes).trim_end_matches(['\r', '\n']).to_owned())
}

/// The body up to its length, or to the end of the connection; [`HttpFailure::TooLarge`] past `largest`.
async fn at_most<R: AsyncRead + Unpin>(
    reader: &mut R,
    length: Option<u64>,
    largest: u64,
) -> Result<Vec<u8>, HttpFailure> {
    let mut body = Vec::new();
    let most = length.unwrap_or(largest + 1);
    (&mut *reader).take(most).read_to_end(&mut body).await.map_err(|_| HttpFailure::Network)?;
    if body.len() as u64 > largest {
        return Err(HttpFailure::TooLarge);
    }
    Ok(body)
}

/// A body sent in chunks; [`HttpFailure::TooLarge`] past `largest`.
async fn chunks<R: AsyncBufRead + Unpin>(reader: &mut R, largest: u64) -> Result<Vec<u8>, HttpFailure> {
    let mut body = Vec::new();
    loop {
        let size = line(reader).await?;
        let size = u64::from_str_radix(size.split(';').next().unwrap_or_default().trim(), 16)
            .map_err(|_| HttpFailure::Network)?;
        if size == 0 {
            return Ok(body);
        }
        if body.len() as u64 + size > largest {
            return Err(HttpFailure::TooLarge);
        }
        let mut chunk = Vec::new();
        (&mut *reader).take(size).read_to_end(&mut chunk).await.map_err(|_| HttpFailure::Network)?;
        body.extend_from_slice(&chunk);
        line(reader).await?;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn reads_the_parts_of_an_address() {
        let github = address_of("https://api.github.com/repos/a/b/releases/latest").unwrap();
        assert_eq!((github.secure, github.port, github.path.as_str()), (true, 443, "/repos/a/b/releases/latest"));
        let local = address_of("http://127.0.0.1:9/").unwrap();
        assert_eq!((local.host.as_str(), local.port), ("127.0.0.1", 9));
        assert_eq!(address_of("file:///etc/passwd"), None);
        assert_eq!(redirected(&local, "/x").as_deref(), Some("http://127.0.0.1:9/x"));
        assert_eq!(redirected(&github, "http://example.com/"), None, "never from https to http");
        assert_eq!(redirected(&github, "https://example.com/").as_deref(), Some("https://example.com/"));
    }

    async fn serve(reply: &'static str) -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut seen = vec![0; 4096];
            let _ = stream.read(&mut seen).await;
            stream.write_all(reply.as_bytes()).await.unwrap();
        });
        format!("http://127.0.0.1:{port}/")
    }

    #[tokio::test]
    async fn gives_the_status_and_the_body_with_a_length_or_in_chunks() {
        let url = serve("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").await;
        let reply = get(&url, &[("Accept", "x")], 100, Duration::from_secs(5)).await.unwrap();
        assert_eq!(reply, HttpReply { status: 200, body: "{}".to_owned() });
        let url = serve("HTTP/1.1 404 Not Found\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n0\r\n\r\n").await;
        let reply = get(&url, &[], 100, Duration::from_secs(5)).await.unwrap();
        assert_eq!(reply, HttpReply { status: 404, body: "ab".to_owned() });
    }

    #[tokio::test]
    async fn refuses_a_body_larger_than_allowed_and_says_when_nothing_answers() {
        let url = serve("HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n01234567890123456789").await;
        assert_eq!(get(&url, &[], 10, Duration::from_secs(5)).await, Err(HttpFailure::TooLarge));
        assert_eq!(get("http://127.0.0.1:9/", &[], 10, Duration::from_secs(5)).await, Err(HttpFailure::Network));
    }
}
