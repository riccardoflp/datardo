//! One `GET`, for the only request Datardo sends to the network by itself: the check for a newer version
//! (`window.check-update`, R14.9), through `reqwest` (D83) on the `rustls` configuration of the engines, with the
//! system's authorities. As `fetch` did for `src/main/check-update.ts`: the headers given and no other (no cookie, no
//! credentials), at most 20 redirects followed, never one from `https` to `http`, and at most `largest` bytes of the
//! body read.

use super::tls::tls_config;
use crate::settings::ClientTls;
use reqwest::redirect::{Attempt, Policy};
use std::time::Duration;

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

/// Whether a redirect is followed: not past [`MOST_REDIRECTS`], and never from `https` to `http`, which would send the
/// rest of the exchange in clear.
fn follows(from_secure: bool, to_scheme: &str, followed: usize) -> bool {
    followed < MOST_REDIRECTS && !(from_secure && to_scheme == "http")
}

fn redirects(attempt: Attempt<'_>) -> reqwest::redirect::Action {
    let from_secure = attempt.previous().last().is_some_and(|url| url.scheme() == "https");
    if follows(from_secure, attempt.url().scheme(), attempt.previous().len()) {
        attempt.follow()
    } else {
        attempt.stop()
    }
}

async fn client() -> Result<reqwest::Client, HttpFailure> {
    let mut tls = (*tls_config(&ClientTls::default()).await.map_err(|_| HttpFailure::Network)?).clone();
    tls.alpn_protocols = vec![b"http/1.1".to_vec()];
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .redirect(Policy::custom(redirects))
        .no_proxy()
        .http1_only()
        .build()
        .map_err(|_| HttpFailure::Network)
}

async fn fetch(url: &str, headers: &[(&str, &str)], largest: u64) -> Result<HttpReply, HttpFailure> {
    let mut request = client().await?.get(url);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut response = request.send().await.map_err(|_| HttpFailure::Network)?;
    let status = response.status().as_u16();
    if response.content_length().is_some_and(|length| length > largest) {
        return Err(HttpFailure::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| HttpFailure::Network)? {
        body.extend_from_slice(&chunk);
        if body.len() as u64 > largest {
            return Err(HttpFailure::TooLarge);
        }
    }
    Ok(HttpReply { status, body: String::from_utf8_lossy(&body).into_owned() })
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
    tokio::time::timeout(time_limit, fetch(url, headers, largest)).await.map_err(|_| HttpFailure::TimedOut)?
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn follows_at_most_20_redirects_and_never_from_https_to_http() {
        assert!(follows(true, "https", 0));
        assert!(follows(false, "http", 19));
        assert!(!follows(false, "http", 20));
        assert!(!follows(true, "http", 0), "never from https to http");
    }

    async fn serve(replies: Vec<String>) -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            for reply in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut seen = vec![0; 4096];
                let _ = stream.read(&mut seen).await;
                stream.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        format!("http://127.0.0.1:{port}/")
    }

    #[tokio::test]
    async fn gives_the_status_and_the_body_with_a_length_or_in_chunks() {
        let url = serve(vec!["HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_owned()]).await;
        let reply = get(&url, &[("Accept", "x")], 100, Duration::from_secs(5)).await.unwrap();
        assert_eq!(reply, HttpReply { status: 200, body: "{}".to_owned() });
        let chunked =
            "HTTP/1.1 404 Not Found\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n2\r\nab\r\n0\r\n\r\n";
        let url = serve(vec![chunked.to_owned()]).await;
        let reply = get(&url, &[], 100, Duration::from_secs(5)).await.unwrap();
        assert_eq!(reply, HttpReply { status: 404, body: "ab".to_owned() });
    }

    #[tokio::test]
    async fn follows_a_redirect_on_the_same_server() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            for reply in [
                "HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nthere",
            ] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut seen = vec![0; 4096];
                let _ = stream.read(&mut seen).await;
                stream.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        let reply = get(&format!("http://127.0.0.1:{port}/"), &[], 100, Duration::from_secs(5)).await.unwrap();
        assert_eq!(reply, HttpReply { status: 200, body: "ther".to_owned() });
    }

    #[tokio::test]
    async fn refuses_a_body_larger_than_allowed_and_says_when_nothing_answers() {
        let url = serve(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n01234567890123456789".to_owned(),
        ])
        .await;
        assert_eq!(get(&url, &[], 10, Duration::from_secs(5)).await, Err(HttpFailure::TooLarge));
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n14\r\n01234567890123456789\r\n0\r\n\r\n";
        let url = serve(vec![chunked.to_owned()]).await;
        assert_eq!(get(&url, &[], 10, Duration::from_secs(5)).await, Err(HttpFailure::TooLarge));
        assert_eq!(get("http://127.0.0.1:9/", &[], 10, Duration::from_secs(5)).await, Err(HttpFailure::Network));
    }
}
