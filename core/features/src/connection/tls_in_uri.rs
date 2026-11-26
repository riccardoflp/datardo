//! Ported from `src/features/connection/tls-in-uri.ts`
//! Feature: connection.tls-in-uri — Datardo keeps the certificate files apart from the connection string; Compass and a
//! list of connection strings keep them in it. These move the TLS settings out of and into a MongoDB connection string.

use super::string_secrets::{UriParts, decoded, join_uri, option_name, option_value, uri_parts};
use datardo_shared::connection::TlsSettings;
use datardo_shared::js::encode_uri_component;
use serde::{Deserialize, Serialize};

/// The TLS settings a connection string can hold, with the key password, which is a secret.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UriTls {
    /// The CA certificate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_file: Option<String>,
    /// The client certificate and key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_key_file: Option<String>,
    /// Whether invalid certificates are allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_invalid_certificates: Option<bool>,
    /// Whether invalid host names are allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_invalid_hostnames: Option<bool>,
    /// The password of the client key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_key_file_password: Option<String>,
}

impl UriTls {
    /// The settings without the key password, as a saved connection keeps them.
    #[must_use]
    pub fn settings(&self) -> TlsSettings {
        TlsSettings {
            ca_file: self.ca_file.clone(),
            certificate_key_file: self.certificate_key_file.clone(),
            allow_invalid_certificates: self.allow_invalid_certificates,
            allow_invalid_hostnames: self.allow_invalid_hostnames,
        }
    }

    /// The settings of a saved connection, with a key password.
    #[must_use]
    pub fn of_settings(tls: &TlsSettings, key_password: Option<String>) -> Self {
        Self {
            ca_file: tls.ca_file.clone(),
            certificate_key_file: tls.certificate_key_file.clone(),
            allow_invalid_certificates: tls.allow_invalid_certificates,
            allow_invalid_hostnames: tls.allow_invalid_hostnames,
            certificate_key_file_password: key_password,
        }
    }
}

/// Whether the key password goes into the connection string.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum KeyPasswordIn {
    /// It goes in.
    WithSecrets,
    /// It stays out.
    WithoutSecrets,
}

const TLS_OPTIONS: [&str; 8] = [
    "tls",
    "ssl",
    "tlsCAFile",
    "tlsCertificateKeyFile",
    "tlsCertificateKeyFilePassword",
    "tlsAllowInvalidCertificates",
    "tlsAllowInvalidHostnames",
    "tlsInsecure",
];

/// The decoded value of an option, by its name ignoring case.
fn option(connection_string: &str, name: &str) -> Option<String> {
    let lowered = name.to_lowercase();
    uri_parts(connection_string)?
        .options
        .iter()
        .find(|each| option_name(each).to_lowercase() == lowered)
        .map(|found| decoded(option_value(found)))
}

/// The connection string with options removed (`None`) or set (added at the end, encoded, replacing those of the same
/// name ignoring case); the other options keep their place and their spelling.
#[must_use]
pub fn set_options(connection_string: &str, changes: &[(&str, Option<String>)]) -> String {
    let Some(uri) = uri_parts(connection_string) else {
        return connection_string.to_owned();
    };
    let names: Vec<String> = changes.iter().map(|(name, _)| name.to_lowercase()).collect();
    let kept = uri.options.iter().filter(|each| !names.contains(&option_name(each).to_lowercase())).cloned();
    let added = changes
        .iter()
        .filter_map(|(name, value)| value.as_ref().map(|value| format!("{name}={}", encode_uri_component(value))));
    let options = kept.chain(added).collect();
    join_uri(&UriParts { options, ..uri })
}

fn is_true(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.to_lowercase() == "true")
}

fn not_empty(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.is_empty())
}

/// A connection string with the TLS settings it held.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TlsOut {
    /// The connection string, without its TLS options when the settings were taken out.
    pub connection_string: String,
    /// The settings taken out.
    pub tls: Option<UriTls>,
}

/// Feature: connection.tls-in-uri — the TLS settings out of a connection string, only when it names a certificate file
/// and TLS is not turned off; the TLS options are then removed from it.
#[must_use]
pub fn tls_from_uri(connection_string: &str) -> TlsOut {
    let unchanged = || TlsOut { connection_string: connection_string.to_owned(), tls: None };
    let ca_file = not_empty(option(connection_string, "tlsCAFile"));
    let certificate_key_file = not_empty(option(connection_string, "tlsCertificateKeyFile"));
    if ca_file.is_none() && certificate_key_file.is_none() {
        return unchanged();
    }
    let turned = option(connection_string, "tls").or_else(|| option(connection_string, "ssl"));
    if turned.is_some_and(|turned| turned.to_lowercase() == "false") {
        return unchanged();
    }
    let insecure = is_true(option(connection_string, "tlsInsecure").as_deref());
    let key_password = not_empty(option(connection_string, "tlsCertificateKeyFilePassword"));
    let has_certificate = certificate_key_file.is_some();
    let tls = UriTls {
        ca_file,
        certificate_key_file,
        certificate_key_file_password: key_password.filter(|_| has_certificate),
        allow_invalid_certificates: (insecure
            || is_true(option(connection_string, "tlsAllowInvalidCertificates").as_deref()))
        .then_some(true),
        allow_invalid_hostnames: (insecure
            || is_true(option(connection_string, "tlsAllowInvalidHostnames").as_deref()))
        .then_some(true),
    };
    let removed: Vec<(&str, Option<String>)> = TLS_OPTIONS.iter().map(|name| (*name, None)).collect();
    TlsOut { connection_string: set_options(connection_string, &removed), tls: Some(tls) }
}

/// Feature: connection.tls-in-uri — the TLS settings written into a connection string: `tls=true`, the files, the key
/// password only with the secrets, and the two exceptions when on.
#[must_use]
pub fn tls_into_uri(connection_string: &str, tls: Option<&UriTls>, key_password: KeyPasswordIn) -> String {
    let Some(tls) = tls else {
        return connection_string.to_owned();
    };
    let when = |on: Option<bool>| (on == Some(true)).then(|| "true".to_owned());
    set_options(
        connection_string,
        &[
            ("tls", Some("true".to_owned())),
            ("ssl", None),
            ("tlsCAFile", tls.ca_file.clone()),
            ("tlsCertificateKeyFile", tls.certificate_key_file.clone()),
            (
                "tlsCertificateKeyFilePassword",
                if key_password == KeyPasswordIn::WithSecrets {
                    tls.certificate_key_file_password.clone()
                } else {
                    None
                },
            ),
            ("tlsAllowInvalidCertificates", when(tls.allow_invalid_certificates)),
            ("tlsAllowInvalidHostnames", when(tls.allow_invalid_hostnames)),
            ("tlsInsecure", None),
        ],
    )
}

#[cfg(test)]
mod connection_tls_in_uri {
    use super::*;

    fn tls(more: impl FnOnce(&mut UriTls)) -> UriTls {
        let mut tls = UriTls::default();
        more(&mut tls);
        tls
    }

    #[test]
    fn moves_the_files_and_the_options_out_of_the_connection_string() {
        assert_eq!(
            tls_from_uri(
                "mongodb://h:27017/db?tls=true&tlsCAFile=C%3A%5Ccerts%5Cca.pem&tlsCertificateKeyFile=%2Fk.pem&tlsCertificateKeyFilePassword=kp&tlsAllowInvalidHostnames=true&appName=x",
            ),
            TlsOut {
                connection_string: "mongodb://h:27017/db?appName=x".to_owned(),
                tls: Some(tls(|tls| {
                    tls.ca_file = Some("C:\\certs\\ca.pem".to_owned());
                    tls.certificate_key_file = Some("/k.pem".to_owned());
                    tls.certificate_key_file_password = Some("kp".to_owned());
                    tls.allow_invalid_hostnames = Some(true);
                })),
            }
        );
    }

    #[test]
    fn reads_tls_insecure_as_both_exceptions() {
        assert_eq!(
            tls_from_uri("mongodb://h/?ssl=true&tlsCAFile=ca.pem&tlsInsecure=true").tls,
            Some(tls(|tls| {
                tls.ca_file = Some("ca.pem".to_owned());
                tls.allow_invalid_certificates = Some(true);
                tls.allow_invalid_hostnames = Some(true);
            }))
        );
    }

    #[test]
    fn leaves_a_connection_string_without_files_or_with_tls_off_unchanged() {
        for text in
            ["mongodb://h/?tls=true&tlsAllowInvalidCertificates=true", "mongodb://h/?tls=false&tlsCAFile=ca.pem"]
        {
            assert_eq!(tls_from_uri(text), TlsOut { connection_string: text.to_owned(), tls: None });
        }
    }

    #[test]
    fn writes_the_settings_in_with_the_key_password_only_with_the_secrets() {
        let settings = tls(|tls| {
            tls.ca_file = Some("ca.pem".to_owned());
            tls.certificate_key_file = Some("k.pem".to_owned());
            tls.certificate_key_file_password = Some("kp".to_owned());
            tls.allow_invalid_certificates = Some(true);
        });
        assert_eq!(
            tls_into_uri("mongodb://h/db?ssl=true", Some(&settings), KeyPasswordIn::WithSecrets),
            "mongodb://h/db?tls=true&tlsCAFile=ca.pem&tlsCertificateKeyFile=k.pem&tlsCertificateKeyFilePassword=kp&tlsAllowInvalidCertificates=true"
        );
        assert_eq!(
            tls_into_uri("mongodb://h/db?ssl=true", Some(&settings), KeyPasswordIn::WithoutSecrets),
            "mongodb://h/db?tls=true&tlsCAFile=ca.pem&tlsCertificateKeyFile=k.pem&tlsAllowInvalidCertificates=true"
        );
        assert_eq!(tls_into_uri("mongodb://h/db", None, KeyPasswordIn::WithSecrets), "mongodb://h/db");
    }
}
