//! Modelo do contexto Update (SPEC-0035, SPEC-0041): versão do Flask, release publicada, política de
//! atualização e o agregado `Update`.
use std::path::{Path, PathBuf};

/// `MAJOR.MINOR.PATCH`; the derived order is numeric, field by field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AppVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl AppVersion {
    /// Reads `"0.2.0"` and `"v0.2.0"`; a pre-release, `"0.2"` or any other text is no version.
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.strip_prefix('v').unwrap_or(text).split('.').collect();
        let [major, minor, patch] = parts[..] else { return None };
        let num = |p: &str| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok()).flatten();
        Some(Self { major: num(major)?, minor: num(minor)?, patch: num(patch)? })
    }
}

impl std::fmt::Display for AppVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The latest release of Flask on GitHub, with its `.dmg` and the SHA-256 GitHub publishes for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedRelease {
    pub version: AppVersion,
    pub dmg_url: String,
    /// Lowercase hex.
    pub sha256: String,
}

/// What Flask does by itself with new versions (SPEC-0041).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdatePolicy {
    /// Checks on open and installs.
    #[default]
    Automatic,
    /// Checks on open and waits for the user to install.
    Notify,
    /// Checks only when the user asks, and waits for the user to install.
    Manual,
}

impl UpdatePolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Notify => "notify",
            Self::Manual => "manual",
        }
    }

    /// Anything unknown or missing is the default, automatic.
    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some("notify") => Self::Notify,
            Some("manual") => Self::Manual,
            _ => Self::Automatic,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    /// Flask cannot replace itself where it runs. Terminal.
    Unavailable(String),
    Idle,
    Checking,
    UpToDate {
        checked_at: i64,
    },
    /// A newer version waits for the user to install it (SPEC-0041).
    Available {
        release: PublishedRelease,
    },
    Installing {
        version: AppVersion,
    },
    /// The new version replaced the bundle. Terminal.
    ReadyToRestart {
        version: AppVersion,
    },
    Failed {
        reason: String,
        at: i64,
    },
}

/// One per execution of Flask (SPEC-0035 section 5).
#[derive(Clone, Debug)]
pub struct Update {
    running: AppVersion,
    state: UpdateState,
    pub policy: UpdatePolicy,
}

impl Update {
    pub fn new(running: AppVersion, unavailable: Option<String>, policy: UpdatePolicy) -> Self {
        Self { running, state: unavailable.map_or(UpdateState::Idle, UpdateState::Unavailable), policy }
    }

    pub fn running(&self) -> AppVersion {
        self.running
    }

    pub fn state(&self) -> &UpdateState {
        &self.state
    }

    /// Starts a check. False while one runs and once none may leave in this execution (CA-08).
    pub fn begin_check(&mut self) -> bool {
        use UpdateState::*;
        match self.state {
            Unavailable(_) | Checking | Available { .. } | Installing { .. } | ReadyToRestart { .. } => false,
            Idle | UpToDate { .. } | Failed { .. } => {
                self.state = Checking;
                true
            }
        }
    }

    /// The published release arrived. A strictly newer one is installed or offered by the policy of
    /// this moment (SPEC-0041 CA-07); returns it when it must be installed now.
    pub fn release_found(&mut self, release: PublishedRelease, now_ms: i64) -> Option<PublishedRelease> {
        if release.version <= self.running {
            self.state = UpdateState::UpToDate { checked_at: now_ms };
            return None;
        }
        self.state = UpdateState::Available { release };
        if self.policy == UpdatePolicy::Automatic { self.begin_install() } else { None }
    }

    /// Takes the available release to install it; `None` when there is none waiting.
    pub fn begin_install(&mut self) -> Option<PublishedRelease> {
        let UpdateState::Available { release } = &self.state else { return None };
        let release = release.clone();
        self.state = UpdateState::Installing { version: release.version };
        Some(release)
    }

    pub fn installed(&mut self) {
        if let UpdateState::Installing { version } = self.state {
            self.state = UpdateState::ReadyToRestart { version };
        }
    }

    pub fn failed(&mut self, reason: String, at: i64) {
        self.state = UpdateState::Failed { reason, at };
    }
}

/// ADR-0013: a bundle signed with a Team ID only accepts one validly signed with the same Team ID;
/// an unsigned one accepts any. `new` is `None` when the new bundle has no valid signature.
pub fn signature_matches(current: Option<&str>, new: Option<&str>) -> bool {
    current.is_none_or(|team| new == Some(team))
}

pub const NOT_IN_APP: &str = "o Flask não está rodando de um Flask.app";
pub const TRANSLOCATED: &str = "mova o Flask para a pasta Aplicações antes de atualizar";

/// The `.app` that holds the executable (`<bundle>.app/Contents/MacOS/<exe>`).
pub fn bundle_of(exe: &Path) -> Result<PathBuf, &'static str> {
    let named = |p: &Path, name: &str| p.file_name().is_some_and(|n| n == name);
    let bundle = exe
        .parent()
        .filter(|p| named(p, "MacOS"))
        .and_then(Path::parent)
        .filter(|p| named(p, "Contents"))
        .and_then(Path::parent)
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .ok_or(NOT_IN_APP)?;
    // Gatekeeper runs a quarantined app from a read-only copy under `AppTranslocation`.
    if bundle.components().any(|c| c.as_os_str() == "AppTranslocation") {
        return Err(TRANSLOCATED);
    }
    Ok(bundle.to_path_buf())
}

pub fn no_write_access(dir: &Path) -> String {
    format!("sem permissão para escrever em {}", dir.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(major: u32, minor: u32, patch: u32) -> AppVersion {
        AppVersion { major, minor, patch }
    }

    fn release(version: AppVersion) -> PublishedRelease {
        PublishedRelease { version, dmg_url: String::new(), sha256: String::new() }
    }

    #[test]
    fn spec_0035_ca_01_reads_versions_and_orders_them_numerically() {
        assert_eq!(AppVersion::parse("v0.2.0"), Some(v(0, 2, 0)));
        assert_eq!(AppVersion::parse("0.10.1"), Some(v(0, 10, 1)));
        assert_eq!(AppVersion::parse("v0.2"), None);
        assert_eq!(AppVersion::parse("v1.0.0-beta.1"), None);
        for bad in ["", "v", "1..0", "1.0.0.0", "a.b.c", "+1.0.0", "vv1.0.0", "1.0.0 "] {
            assert_eq!(AppVersion::parse(bad), None, "{bad:?}");
        }
        assert!(v(0, 10, 1) > v(0, 9, 9) && v(0, 9, 9) > v(0, 2, 0));
        assert_eq!(v(0, 10, 1).to_string(), "0.10.1");
    }

    #[test]
    fn spec_0035_ca_09_signature_rule() {
        assert!(signature_matches(Some("TEAM_A"), Some("TEAM_A")));
        assert!(signature_matches(None, Some("TEAM_A")));
        assert!(signature_matches(None, None));
        assert!(!signature_matches(Some("TEAM_A"), Some("TEAM_B")));
        assert!(!signature_matches(Some("TEAM_A"), None));
    }

    #[test]
    fn spec_0035_ca_04_bundle_location() {
        let exe = Path::new("/Applications/Flask.app/Contents/MacOS/flask");
        assert_eq!(bundle_of(exe), Ok(PathBuf::from("/Applications/Flask.app")));
        assert_eq!(bundle_of(Path::new("/repo/apps/flask/target/debug/flask")), Err(NOT_IN_APP));
        assert_eq!(bundle_of(Path::new("/Applications/Flask/Contents/MacOS/flask")), Err(NOT_IN_APP));
        let translocated = Path::new("/private/var/folders/x/AppTranslocation/1-2/d/Flask.app/Contents/MacOS/flask");
        assert_eq!(bundle_of(translocated), Err(TRANSLOCATED));
    }

    #[test]
    fn spec_0035_ca_08_no_second_check_while_busy_or_terminal() {
        let mut u = Update::new(v(0, 1, 0), None, UpdatePolicy::Automatic);
        assert!(u.begin_check());
        assert!(!u.begin_check()); // Checking
        assert!(u.release_found(release(v(0, 2, 0)), 1).is_some());
        assert!(!u.begin_check()); // Installing
        u.installed();
        assert_eq!(u.state(), &UpdateState::ReadyToRestart { version: v(0, 2, 0) });
        assert!(!u.begin_check());
        assert!(!Update::new(v(0, 1, 0), Some(NOT_IN_APP.into()), UpdatePolicy::Automatic).begin_check());
    }

    #[test]
    fn spec_0035_ca_06_only_a_strictly_newer_release_is_installed() {
        let mut u = Update::new(v(0, 1, 0), None, UpdatePolicy::Automatic);
        for published in [v(0, 1, 0), v(0, 0, 9)] {
            assert!(u.begin_check());
            assert_eq!(u.release_found(release(published), 7), None);
            assert_eq!(u.state(), &UpdateState::UpToDate { checked_at: 7 });
        }
        u.failed("x".into(), 8);
        assert!(u.begin_check()); // a failed check can be retried
    }
}
