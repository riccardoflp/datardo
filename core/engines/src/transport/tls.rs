//! The TLS settings of a connection as a TLS socket takes them (`connection.connect`), for the clients whose socket
//! Datardo opens itself: the Redis clients, and a MongoDB connection through an SSH tunnel. Ported from
//! `src/engines/transport/tls.ts`.
//!
//! The authority of the CA file replaces the system's; the client's certificate and its key are one PEM file, the key
//! encrypted (PKCS #8) when it has a password; the two exceptions are an invalid certificate, which accepts any, and an
//! invalid host name, which still checks the chain of the certificate.

use crate::error::EngineError;
use crate::settings::ClientTls;
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use std::sync::Arc;

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn tls_error(error: impl std::fmt::Display) -> EngineError {
    EngineError::new(format!("TLS: {error}"))
}

async fn read_pem(path: &str, what: &str) -> Result<Vec<u8>, EngineError> {
    tokio::fs::read(path).await.map_err(|error| EngineError::new(format!("Can't read the {what} {path}: {error}")))
}

/// The host a certificate is checked against: a host name, or an IP address.
///
/// # Errors
/// When the host is neither.
pub(crate) fn server_name(host: &str) -> Result<ServerName<'static>, EngineError> {
    ServerName::try_from(host.to_owned()).map_err(|_| EngineError::new(format!("TLS: {host} is not a host name")))
}

/// Accepts any certificate: the exception `allowInvalidCertificates`. Signatures are still checked, so the server
/// holds the key of the certificate it shows.
#[derive(Debug)]
struct AnyCertificate(Arc<CryptoProvider>);

impl ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// Checks the chain of the certificate and accepts a host name it does not name: the exception
/// `allowInvalidHostnames`.
#[derive(Debug)]
struct AnyHostName(Arc<WebPkiServerVerifier>);

impl ServerCertVerifier for AnyHostName {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        // The chain is checked before the name: an error about the name comes from a chain that holds.
        match self.0.verify_server_cert(end_entity, intermediates, server_name, ocsp, now) {
            Err(rustls::Error::InvalidCertificate(
                CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
            )) => Ok(ServerCertVerified::assertion()),
            other => other,
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.0.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.0.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_verify_schemes()
    }
}

/// The authorities: those of the CA file, or the system's.
async fn roots(tls: &ClientTls) -> Result<RootCertStore, EngineError> {
    let mut roots = RootCertStore::empty();
    match &tls.settings.ca_file {
        Some(path) => {
            let pem = read_pem(path, "CA certificate").await?;
            for certificate in CertificateDer::pem_slice_iter(&pem) {
                let certificate =
                    certificate.map_err(|error| tls_error(format!("the CA certificate {path}: {error}")))?;
                roots.add(certificate).map_err(|error| tls_error(format!("the CA certificate {path}: {error}")))?;
            }
        }
        None => {
            let found = tokio::task::spawn_blocking(rustls_native_certs::load_native_certs).await.map_err(tls_error)?;
            roots.add_parsable_certificates(found.certs);
        }
    }
    Ok(roots)
}

/// The text of the PEM block of this label, from its first line to its last.
fn pem_block<'a>(pem: &'a str, label: &str) -> Option<&'a str> {
    let begin = format!("-----BEGIN {label}-----");
    let end = format!("-----END {label}-----");
    let start = pem.find(&begin)?;
    let stop = pem[start..].find(&end)? + start + end.len();
    Some(&pem[start..stop])
}

/// The key of the client's PEM file: plain, or encrypted with its password.
fn private_key(pem: &[u8], path: &str, password: Option<&str>) -> Result<PrivateKeyDer<'static>, EngineError> {
    if let Some(password) = password.filter(|password| !password.is_empty())
        && let Some(block) = std::str::from_utf8(pem).ok().and_then(|text| pem_block(text, "ENCRYPTED PRIVATE KEY"))
    {
        let wrong = |error: &dyn std::fmt::Display| tls_error(format!("the key of {path}: {error}"));
        let (_, document) = pkcs8::der::Document::from_pem(block).map_err(|error| wrong(&error))?;
        let encrypted = pkcs8::EncryptedPrivateKeyInfo::try_from(document.as_bytes()).map_err(|error| wrong(&error))?;
        let decrypted = encrypted.decrypt(password).map_err(|error| wrong(&error))?;
        return Ok(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(decrypted.as_bytes().to_vec())));
    }
    PrivateKeyDer::from_pem_slice(pem).map_err(|error| tls_error(format!("the key of {path}: {error}")))
}

/// The configuration of a TLS socket: the authorities, the certificate and its key, and the two exceptions.
///
/// # Errors
/// When a file cannot be read, or holds no certificate or key.
pub(crate) async fn tls_config(tls: &ClientTls) -> Result<Arc<ClientConfig>, EngineError> {
    let provider = provider();
    let builder = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .map_err(tls_error)?;
    let settings = &tls.settings;
    let builder = if settings.allow_invalid_certificates == Some(true) {
        builder.dangerous().with_custom_certificate_verifier(Arc::new(AnyCertificate(Arc::clone(&provider))))
    } else if settings.allow_invalid_hostnames == Some(true) {
        let verifier = WebPkiServerVerifier::builder_with_provider(Arc::new(roots(tls).await?), Arc::clone(&provider))
            .build()
            .map_err(tls_error)?;
        builder.dangerous().with_custom_certificate_verifier(Arc::new(AnyHostName(verifier)))
    } else {
        builder.with_root_certificates(roots(tls).await?)
    };
    let config = match &settings.certificate_key_file {
        Some(path) => {
            let pem = read_pem(path, "client certificate").await?;
            let certificates = CertificateDer::pem_slice_iter(&pem)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| tls_error(format!("the certificate of {path}: {error}")))?;
            let key = private_key(&pem, path, tls.certificate_key_file_password.as_deref())?;
            builder.with_client_auth_cert(certificates, key).map_err(tls_error)?
        }
        None => builder.with_no_client_auth(),
    };
    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_file_that_cannot_be_read_is_named_in_the_error() {
        let tls = ClientTls {
            settings: datardo_shared::connection::TlsSettings {
                ca_file: Some("/nowhere/ca.pem".into()),
                ..Default::default()
            },
            certificate_key_file_password: None,
        };
        let error = tls_config(&tls).await.err().map(|error| error.message).unwrap_or_default();
        assert!(error.starts_with("Can't read the CA certificate /nowhere/ca.pem: "), "{error}");
        assert!(server_name("cache.local").is_ok());
        assert!(server_name("::1").is_ok());
    }

    #[test]
    fn finds_the_block_of_a_label() {
        let pem = "x\n-----BEGIN A-----\nabc\n-----END A-----\ny";
        assert_eq!(pem_block(pem, "A"), Some("-----BEGIN A-----\nabc\n-----END A-----"));
        assert_eq!(pem_block(pem, "B"), None);
    }
}
