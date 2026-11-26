//! The system's local time zone, which the application reads and gives to every feature in its `Context` (`zone`), as
//! the TypeScript core's `Date` read it from its process. Reading it is the application's part: the rule of a zone and
//! its arithmetic are `datardo_shared::zone`, which reads no file and no variable.

use datardo_shared::zone::LocalZone;
#[cfg(any(unix, test))]
use std::path::{Component, Path};

/// Where the zones of the system are, by name (`Europe/Rome`).
#[cfg(unix)]
const ZONEINFO: &str = "/usr/share/zoneinfo";

/// The system's local time zone, UTC when it cannot be read.
///
/// On Unix it is what the C library reads: `TZ` (a POSIX rule, or the name or path of a TZif file, with or without a
/// leading `:`), else `/etc/localtime`, a TZif file whose footer holds the zone's rule. On Windows the zones are in
/// the registry, as neither rules nor TZif files; this function gives UTC there, and the application passes the
/// zone it reads from the system's own interface in its place.
#[must_use]
#[cfg_attr(not(test), expect(dead_code, reason = "the core behind `Core` takes it once the runner is plugged in"))]
pub fn system_zone() -> LocalZone {
    #[cfg(unix)]
    {
        let tz = std::env::var("TZ").ok();
        zone_of_environment(tz.as_deref(), Path::new(ZONEINFO), |path| std::fs::read(path).ok())
    }
    #[cfg(not(unix))]
    {
        LocalZone::UTC
    }
}

/// The zone the C library takes from `TZ` and the files of the system, `read` reading a file: `TZ` empty is UTC; a rule
/// is itself; a name is the TZif file of that name under `zoneinfo`, a path the file at it; no `TZ` is
/// `/etc/localtime`. UTC when the file is missing or holds no rule.
#[cfg(any(unix, test))]
fn zone_of_environment(tz: Option<&str>, zoneinfo: &Path, read: impl Fn(&Path) -> Option<Vec<u8>>) -> LocalZone {
    let file = match tz.map(|tz| tz.strip_prefix(':').unwrap_or(tz)) {
        None => read(Path::new("/etc/localtime")),
        Some("") => None,
        Some(tz) => {
            if let Some(zone) = LocalZone::parse(tz) {
                return zone;
            }
            let path = Path::new(tz);
            if path.is_absolute() {
                read(path)
            } else if path.components().all(|part| matches!(part, Component::Normal(_))) {
                read(&zoneinfo.join(path))
            } else {
                None
            }
        }
    };
    file.as_deref().and_then(LocalZone::from_tzif).unwrap_or(LocalZone::UTC)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const ROME_RULE: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

    /// A TZif file of version 2 whose footer is `rule`.
    fn tzif(rule: &str) -> Vec<u8> {
        let mut file = b"TZif2".to_vec();
        file.extend_from_slice(&[0; 39]);
        file.extend_from_slice(format!("\n{rule}\n").as_bytes());
        file
    }

    /// The zone of `tz`, the system's files being `/etc/localtime` in Rome and `/zones/Asia/Kolkata`.
    fn zone(tz: Option<&str>) -> LocalZone {
        zone_of_environment(tz, Path::new("/zones"), |path| {
            let files =
                [(PathBuf::from("/etc/localtime"), ROME_RULE), (PathBuf::from("/zones/Asia/Kolkata"), "IST-5:30")];
            files.iter().find(|(name, _)| name == path).map(|(_, rule)| tzif(rule))
        })
    }

    #[test]
    fn reads_the_zone_of_this_system() {
        let zone = system_zone();
        assert!(zone.standard.abs() <= 24 * 3600);
    }

    #[test]
    fn reads_tz_then_etc_localtime_as_the_c_library_does() {
        let rome = LocalZone::parse(ROME_RULE).unwrap();
        let kolkata = LocalZone::parse("IST-5:30").unwrap();
        assert_eq!(zone(None), rome);
        assert_eq!(zone(Some("EST5EDT,M3.2.0,M11.1.0")), LocalZone::parse("EST5EDT,M3.2.0,M11.1.0").unwrap());
        assert_eq!(zone(Some("Asia/Kolkata")), kolkata);
        assert_eq!(zone(Some(":Asia/Kolkata")), kolkata);
        assert_eq!(zone(Some("/etc/localtime")), rome);
        for utc in ["", "Mars/Olympus", "../etc/localtime", "Asia/../../etc/localtime"] {
            assert_eq!(zone(Some(utc)), LocalZone::UTC, "{utc}");
        }
    }
}
