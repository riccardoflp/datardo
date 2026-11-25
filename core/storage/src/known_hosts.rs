//! `known-hosts.json`: the host keys of the SSH servers the user confirmed (connection.trust-host-key), by `host:port`,
//! as OpenSSH's fingerprints. Not secret: a fingerprint says which server to expect, not how to reach it.
//!
//! Ported from `src/storage/known-hosts.ts`.

use crate::js;
use crate::store::{StoredFile, Unreadable};
use datardo_shared::json::{Json, JsonObject};

/// What `known-hosts.json` holds: the fingerprint of each server, by `host:port`, in the order they were added.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct KnownHosts {
    /// The fingerprints by server; every value is text.
    pub hosts: JsonObject,
}

impl KnownHosts {
    /// The fingerprint kept for a server.
    #[must_use]
    pub fn fingerprint(&self, server: &str) -> Option<&str> {
        self.hosts.get(server).and_then(Json::as_str)
    }
}

/// The kind of file `known-hosts.json` is.
#[derive(Clone, Copy, Debug, Default)]
pub struct KnownHostsFile;

impl StoredFile for KnownHostsFile {
    type Value = KnownHosts;

    fn path(&self) -> String {
        "known-hosts.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The known hosts"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> KnownHosts {
        KnownHosts::default()
    }

    fn read(&self, object: &JsonObject) -> Result<KnownHosts, Unreadable> {
        let hosts = match object.get("hosts") {
            None => return Ok(KnownHosts::default()),
            Some(Json::Object(hosts)) => hosts,
            Some(_) => return Err(Unreadable::new("hosts is not an object.")),
        };
        Ok(KnownHosts {
            hosts: hosts.iter().filter(|(_, value)| value.is_string()).map(|(k, v)| (k.clone(), v.clone())).collect(),
        })
    }

    fn write(&self, value: &KnownHosts) -> JsonObject {
        let mut object = JsonObject::new();
        object.insert("hosts".to_owned(), Json::Object(value.hosts.clone()));
        object
    }
}

/// The known hosts with the key of a server remembered, replacing the one it had.
#[must_use]
pub fn with_host_key(file: &KnownHosts, server: &str, fingerprint: &str) -> KnownHosts {
    let mut hosts = file.hosts.clone();
    hosts.insert(server.to_owned(), Json::from(fingerprint));
    js::order_keys(&mut hosts);
    KnownHosts { hosts }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::*;
    use crate::store::{Found, Store};
    use serde_json::json;

    mod the_known_hosts_file {
        use super::*;

        #[test]
        fn writes_the_fingerprints_by_host_and_port_at_version_1_and_reads_them_back() {
            let folder = folder();
            let mut store = Store::new(folder.path(), KnownHostsFile);
            assert_eq!(store.load().unwrap(), Found::Missing);
            store.set(with_host_key(store.get(), "bastion:22", "SHA256:abc"));
            store.set(with_host_key(store.get(), "bastion:2222", "SHA256:def"));
            store.flush().unwrap();
            assert_eq!(
                json(&folder.path().join("known-hosts.json")),
                json!({ "version": 1, "hosts": { "bastion:22": "SHA256:abc", "bastion:2222": "SHA256:def" } })
            );
            let mut again = Store::new(folder.path(), KnownHostsFile);
            assert_eq!(again.load().unwrap(), Found::Current);
            assert_eq!(again.get().fingerprint("bastion:22"), Some("SHA256:abc"));
        }

        #[test]
        fn replaces_the_key_of_a_server() {
            let file =
                with_host_key(&with_host_key(&KnownHosts::default(), "h:22", "SHA256:old"), "h:22", "SHA256:new");
            assert_eq!(Json::Object(file.hosts), json!({ "h:22": "SHA256:new" }));
        }

        #[test]
        fn leaves_out_what_is_not_a_fingerprint() {
            let folder = folder();
            put(&folder.path().join("known-hosts.json"), r#"{"version":1,"hosts":{"a":"SHA256:x","b":3}}"#);
            let mut store = Store::new(folder.path(), KnownHostsFile);
            store.load().unwrap();
            assert_eq!(Json::Object(store.get().hosts.clone()), json!({ "a": "SHA256:x" }));
        }
    }
}
