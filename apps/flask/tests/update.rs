//! SPEC-0035: busca e instalação da versão nova, com portas falsas e com as ferramentas do macOS
//! trocadas por scripts num diretório temporário.
use async_trait::async_trait;
use flask::contexts::update::application::{Installer, ReleaseFeed, UpdateService};
use flask::contexts::update::domain::{
    AppVersion, NOT_IN_APP, PublishedRelease, TRANSLOCATED, UpdatePolicy, UpdateState,
};
use flask::contexts::update::infrastructure::{
    BundleInstaller, GithubReleaseFeed, NO_CONNECTION, SHA_MISMATCH, SIGNATURE_MISMATCH, swap_bundle,
};
use flask::contexts::update::presentation::{self as about, Button};
use flask::shared_kernel::{Preferences, SystemClock};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

const RUNNING: AppVersion = AppVersion { major: 0, minor: 1, patch: 0 };
const EXE: &str = "/Applications/Flask.app/Contents/MacOS/flask";
const SHA: &str = "ab00000000000000000000000000000000000000000000000000000000000000";

fn release(major: u32, minor: u32, patch: u32) -> PublishedRelease {
    let version = AppVersion { major, minor, patch };
    PublishedRelease { version, dmg_url: format!("https://example.test/Flask-{version}.dmg"), sha256: SHA.into() }
}

/// Answers `answer`; with `gate`, only once it is notified.
struct FakeFeed {
    calls: AtomicUsize,
    answer: Result<PublishedRelease, String>,
    gate: Option<Arc<Notify>>,
}

#[async_trait]
impl ReleaseFeed for FakeFeed {
    async fn latest(&self) -> Result<PublishedRelease, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(g) = &self.gate {
            g.notified().await;
        }
        self.answer.clone()
    }
}

struct FakeInstaller {
    writable: bool,
    installs: Mutex<Vec<(PathBuf, PublishedRelease)>>,
    gate: Option<Arc<Notify>>,
    answer: Mutex<Result<(), String>>,
}

#[async_trait]
impl Installer for FakeInstaller {
    fn can_write(&self, _dir: &Path) -> bool {
        self.writable
    }
    async fn install(&self, bundle: &Path, release: &PublishedRelease) -> Result<(), String> {
        self.installs.lock().unwrap().push((bundle.to_path_buf(), release.clone()));
        if let Some(g) = &self.gate {
            g.notified().await;
        }
        self.answer.lock().unwrap().clone()
    }
    fn restart(&self, _bundle: &Path) -> Result<(), String> {
        Ok(())
    }
}

struct Rig {
    svc: Arc<UpdateService>,
    feed: Arc<FakeFeed>,
    installer: Arc<FakeInstaller>,
}

impl Rig {
    fn installs(&self) -> usize {
        self.installer.installs.lock().unwrap().len()
    }
    fn feed_calls(&self) -> usize {
        self.feed.calls.load(Ordering::SeqCst)
    }
    fn state(&self) -> UpdateState {
        self.svc.view().state
    }
}

fn rig(exe: &str, writable: bool, answer: Result<PublishedRelease, String>, gates: (bool, bool)) -> Rig {
    rig_with(exe, writable, answer, gates, None)
}

fn rig_with(
    exe: &str,
    writable: bool,
    answer: Result<PublishedRelease, String>,
    gates: (bool, bool),
    prefs: Option<Preferences>,
) -> Rig {
    let gate = |on: bool| on.then(|| Arc::new(Notify::new()));
    let feed = Arc::new(FakeFeed { calls: AtomicUsize::new(0), answer, gate: gate(gates.0) });
    let installer = Arc::new(FakeInstaller {
        writable,
        installs: Mutex::default(),
        gate: gate(gates.1),
        answer: Mutex::new(Ok(())),
    });
    let svc =
        UpdateService::new(feed.clone(), installer.clone(), Arc::new(SystemClock), RUNNING, Path::new(exe), prefs);
    Rig { svc, feed, installer }
}

async fn settle(what: &str, cond: impl Fn() -> bool) {
    for _ in 0..300 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timeout waiting for: {what}");
}

#[tokio::test]
async fn spec_0035_ca_04_unavailable_bundle_never_calls_the_feed() {
    let translocated = "/private/var/folders/x/T/AppTranslocation/A1/d/Flask.app/Contents/MacOS/flask";
    let cases = [
        ("/repo/apps/flask/target/debug/flask", true, NOT_IN_APP.to_string()),
        (translocated, true, TRANSLOCATED.to_string()),
        (EXE, false, "sem permissão para escrever em /Applications".to_string()),
    ];
    for (exe, writable, reason) in cases {
        let r = rig(exe, writable, Ok(release(0, 2, 0)), (false, false));
        r.svc.start();
        r.svc.check();
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(r.state(), UpdateState::Unavailable(reason), "{exe}");
        assert_eq!(r.feed_calls(), 0);
    }
    // The real probe: a directory without write permission.
    let dir = std::env::temp_dir().join(format!("flask-update-ro-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let installer = BundleInstaller::default();
    let read_only = installer.can_write(&dir);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!read_only);
    assert!(installer.can_write(&dir));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "the probe is removed");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn spec_0035_ca_05_checks_once_on_open_and_a_failure_stays_in_the_tab() {
    let r = rig(EXE, true, Err(NO_CONNECTION.into()), (false, false));
    assert_eq!(r.state(), UpdateState::Idle);
    r.svc.start();
    settle("failed", || matches!(r.state(), UpdateState::Failed { .. })).await;
    assert_eq!(r.feed_calls(), 1);
    assert!(matches!(r.state(), UpdateState::Failed { reason, .. } if reason == NO_CONNECTION));
    assert!(!about::needs_restart(&r.state()), "no mark outside the tab");
    assert_eq!(r.installs(), 0);
}

#[tokio::test]
async fn spec_0035_ca_06_same_or_older_release_is_up_to_date() {
    for published in [release(0, 1, 0), release(0, 0, 9)] {
        let r = rig(EXE, true, Ok(published), (false, false));
        r.svc.check();
        settle("up to date", || matches!(r.state(), UpdateState::UpToDate { .. })).await;
        assert_eq!(r.installs(), 0);
    }
}

#[tokio::test]
async fn spec_0035_ca_07_newer_release_is_installed_and_ready_to_restart() {
    let r = rig(EXE, true, Ok(release(0, 2, 0)), (false, false));
    r.svc.check();
    let version = AppVersion { major: 0, minor: 2, patch: 0 };
    settle("ready", || r.state() == UpdateState::ReadyToRestart { version }).await;
    let installs = r.installer.installs.lock().unwrap().clone();
    assert_eq!(installs, [(PathBuf::from("/Applications/Flask.app"), release(0, 2, 0))]);
    assert_eq!(about::button(&r.state()), Some(Button::Restart));
    assert!(about::needs_restart(&r.state()), "the amber dot on Sobre");
    assert!(r.svc.restart().is_ok());
}

#[tokio::test]
async fn spec_0035_ca_08_no_new_call_while_checking_installing_or_ready() {
    // Checking: the feed has not answered yet.
    let r = rig(EXE, true, Ok(release(0, 1, 0)), (true, false));
    r.svc.check();
    settle("checking", || r.feed_calls() == 1).await;
    assert_eq!(r.state(), UpdateState::Checking);
    r.svc.check();
    r.svc.start();
    r.feed.gate.as_ref().unwrap().notify_one();
    settle("up to date", || matches!(r.state(), UpdateState::UpToDate { .. })).await;
    assert_eq!(r.feed_calls(), 1);

    // Installing, then ReadyToRestart.
    let r = rig(EXE, true, Ok(release(0, 2, 0)), (false, true));
    r.svc.check();
    settle("installing", || r.installs() == 1).await;
    assert!(matches!(r.state(), UpdateState::Installing { .. }));
    r.svc.check();
    r.installer.gate.as_ref().unwrap().notify_one();
    settle("ready", || matches!(r.state(), UpdateState::ReadyToRestart { .. })).await;
    r.svc.check();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!((r.feed_calls(), r.installs()), (1, 1));
}

/// `preferences.json` in its own folder, holding `content` when given.
fn prefs_file(name: &str, content: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("flask-policy-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("preferences.json");
    if let Some(c) = content {
        std::fs::write(&path, c).unwrap();
    }
    path
}

/// A Flask that opens with `policy` saved and version 0.2.0 published.
fn rig_policy(policy: &str, gates: (bool, bool)) -> Rig {
    let path = prefs_file(&format!("{policy}-{gates:?}"), Some(&format!(r#"{{"update": {{"policy": "{policy}"}}}}"#)));
    rig_with(EXE, true, Ok(release(0, 2, 0)), gates, Some(Preferences::new(path)))
}

fn available() -> UpdateState {
    UpdateState::Available { release: release(0, 2, 0) }
}

const NEW: AppVersion = AppVersion { major: 0, minor: 2, patch: 0 };

#[tokio::test]
async fn spec_0041_ca_01_the_saved_policy_is_read_and_anything_else_is_automatic() {
    let cases = [
        (None, UpdatePolicy::Automatic),
        (Some("{not json"), UpdatePolicy::Automatic),
        (Some(r#"{"update": {"policy": "weekly"}}"#), UpdatePolicy::Automatic),
        (Some(r#"{"update": {"policy": "notify"}}"#), UpdatePolicy::Notify),
        (Some(r#"{"update": {"policy": "manual"}}"#), UpdatePolicy::Manual),
    ];
    for (content, policy) in cases {
        let prefs = Preferences::new(prefs_file("ca01", content));
        let r = rig_with(EXE, true, Ok(release(0, 2, 0)), (false, false), Some(prefs));
        assert_eq!(r.svc.view().policy, policy, "{content:?}");
    }
}

#[tokio::test]
async fn spec_0041_ca_02_automatic_checks_once_on_open_and_installs() {
    let r = rig_policy("automatic", (false, false));
    r.svc.start();
    settle("ready", || r.state() == UpdateState::ReadyToRestart { version: NEW }).await;
    assert_eq!((r.feed_calls(), r.installs()), (1, 1));
}

#[tokio::test]
async fn spec_0041_ca_03_notify_checks_once_on_open_and_waits() {
    let r = rig_policy("notify", (false, false));
    r.svc.start();
    settle("available", || r.state() == available()).await;
    assert_eq!((r.feed_calls(), r.installs()), (1, 0));
}

#[tokio::test]
async fn spec_0041_ca_04_manual_checks_only_when_asked_and_waits() {
    let r = rig_policy("manual", (false, false));
    r.svc.start();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!((r.state(), r.feed_calls()), (UpdateState::Idle, 0));
    r.svc.check();
    settle("available", || r.state() == available()).await;
    assert_eq!((r.feed_calls(), r.installs()), (1, 0));
}

#[tokio::test]
async fn spec_0041_ca_05_installing_uses_the_release_found_without_asking_again() {
    let r = rig_policy("notify", (false, false));
    r.svc.start();
    settle("available", || r.state() == available()).await;
    r.svc.install();
    settle("ready", || r.state() == UpdateState::ReadyToRestart { version: NEW }).await;
    let installs = r.installer.installs.lock().unwrap().clone();
    assert_eq!(installs, [(PathBuf::from("/Applications/Flask.app"), release(0, 2, 0))]);
    assert_eq!(r.feed_calls(), 1);

    let r = rig_policy("manual", (false, false));
    *r.installer.answer.lock().unwrap() = Err(SHA_MISMATCH.into());
    r.svc.check();
    settle("available", || r.state() == available()).await;
    r.svc.install();
    settle("failed", || matches!(r.state(), UpdateState::Failed { reason, .. } if reason == SHA_MISMATCH)).await;
    r.svc.install(); // nothing is waiting any more
    assert_eq!(r.installs(), 1);
}

#[tokio::test]
async fn spec_0041_ca_06_an_available_version_waits_whatever_is_asked_or_chosen() {
    let r = rig_policy("notify", (false, false));
    r.svc.start();
    settle("available", || r.state() == available()).await;
    r.svc.check();
    r.svc.set_policy(UpdatePolicy::Automatic);
    r.svc.check();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!((r.state(), r.feed_calls(), r.installs()), (available(), 1, 0));
}

#[tokio::test]
async fn spec_0041_ca_07_the_policy_in_force_when_the_answer_arrives_decides() {
    let r = rig_policy("automatic", (true, false));
    r.svc.start();
    settle("checking", || r.feed_calls() == 1).await;
    r.svc.set_policy(UpdatePolicy::Notify);
    r.feed.gate.as_ref().unwrap().notify_one();
    settle("available", || r.state() == available()).await;
    assert_eq!(r.installs(), 0);
}

#[tokio::test]
async fn spec_0041_ca_08_saving_the_policy_keeps_the_other_fields() {
    let before = r#"{"sidebar": {"mode": "collapsed"}, "network": {"detail_placement": "right"}, "x": {"y": 1}}"#;
    let path = prefs_file("ca08", Some(before));
    let prefs = Some(Preferences::new(path.clone()));
    let r = rig_with(EXE, true, Ok(release(0, 2, 0)), (false, false), prefs);
    r.svc.set_policy(UpdatePolicy::Notify);
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let mut expected: serde_json::Value = serde_json::from_str(before).unwrap();
    expected["update"]["policy"] = "notify".into();
    assert_eq!(doc, expected);
}

#[tokio::test]
async fn spec_0041_ca_09_a_policy_that_was_not_saved_still_applies_and_says_why() {
    let path = prefs_file("ca09", None);
    let dir = path.parent().unwrap().to_path_buf();
    std::fs::remove_dir(&dir).unwrap();
    std::fs::write(&dir, "").unwrap(); // a file where the folder should be: no write can work
    let r = rig_with(EXE, true, Ok(release(0, 2, 0)), (false, false), Some(Preferences::new(path)));
    r.svc.set_policy(UpdatePolicy::Manual);
    let view = r.svc.view();
    assert_eq!(view.policy, UpdatePolicy::Manual);
    assert!(view.policy_unsaved.is_some());
    std::fs::remove_file(&dir).unwrap();
    r.svc.set_policy(UpdatePolicy::Manual);
    assert_eq!(r.svc.view().policy_unsaved, None);
}

/// A bundle, a temporary root and the macOS tools as scripts that log what they are asked.
struct Tools {
    root: PathBuf,
}

impl Tools {
    /// `current_team` / `new_team`: what `codesign -dv` reports for the running and the mounted bundle.
    fn new(name: &str, digest: &str, current_team: &str, new_team: &str) -> Self {
        let root = std::env::temp_dir().join(format!("flask-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["bin", "tmp", "apps/Flask.app"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("apps/Flask.app/marker"), "old").unwrap();
        let log = root.join("log");
        let log = log.display();
        let tools = [
            (
                "curl",
                format!(
                    r#"echo "curl $*" >> {log}; while [ $# -gt 0 ]; do [ "$1" = -o ] && out="$2"; shift; done; echo dmg > "$out""#
                ),
            ),
            ("shasum", format!(r#"echo "{digest}  $3""#)),
            (
                "hdiutil",
                format!(
                    r#"echo "hdiutil $1" >> {log}; case "$1" in attach) mkdir -p "$5/Flask.app" && echo new > "$5/Flask.app/marker";; detach) rm -rf "$2";; esac"#
                ),
            ),
            (
                "codesign",
                format!(
                    r#"case "$1" in --verify) exit 0;; -dv) case "$2" in */mnt/*) echo "TeamIdentifier={new_team}" >&2;; *) echo "TeamIdentifier={current_team}" >&2;; esac;; esac"#
                ),
            ),
            ("ditto", r#"cp -R "$1" "$2""#.to_string()),
        ];
        for (tool, body) in tools {
            let path = root.join("bin").join(tool);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Self { root }
    }

    fn installer(&self) -> BundleInstaller {
        BundleInstaller::new(self.root.join("bin"), self.root.join("tmp"))
    }

    fn bundle(&self) -> PathBuf {
        self.root.join("apps/Flask.app")
    }

    fn marker(&self) -> String {
        std::fs::read_to_string(self.bundle().join("marker")).unwrap_or_default()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.root.join("log")).unwrap_or_default()
    }

    /// What is left beside the bundle and in the temporary root.
    fn leftovers(&self) -> Vec<String> {
        let names = |d: PathBuf| -> Vec<String> {
            std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
        };
        let mut left: Vec<String> = names(self.root.join("apps")).into_iter().filter(|n| n != "Flask.app").collect();
        left.extend(names(self.root.join("tmp")).into_iter().map(|n| format!("tmp/{n}")));
        left
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn spec_0035_ca_10_sha_mismatch_keeps_the_bundle_and_cleans_up() {
    let t = Tools::new("ca10-sha", &"0".repeat(64), "not set", "not set");
    let r = t.installer().install(&t.bundle(), &release(0, 2, 0)).await;
    assert_eq!(r, Err(SHA_MISMATCH.to_string()));
    assert_eq!(t.marker(), "old");
    assert!(t.leftovers().is_empty(), "{:?}", t.leftovers());
    assert!(!t.log().contains("hdiutil attach"), "nothing mounted: {}", t.log());
}

#[tokio::test]
async fn spec_0035_ca_10_foreign_team_keeps_the_bundle_and_unmounts() {
    let t = Tools::new("ca10-team", SHA, "TEAM_A", "TEAM_B");
    let r = t.installer().install(&t.bundle(), &release(0, 2, 0)).await;
    assert_eq!(r, Err(SIGNATURE_MISMATCH.to_string()));
    assert_eq!(t.marker(), "old");
    assert!(t.leftovers().is_empty(), "{:?}", t.leftovers());
    assert!(t.log().contains("hdiutil attach") && t.log().contains("hdiutil detach"), "{}", t.log());
}

#[tokio::test]
async fn spec_0035_ca_11_install_swaps_the_bundle_in_place() {
    for (name, current, new) in [("ca11-unsigned", "not set", "not set"), ("ca11-signed", "TEAM_A", "TEAM_A")] {
        let t = Tools::new(name, SHA, current, new);
        let r = t.installer().install(&t.bundle(), &release(0, 2, 0)).await;
        assert_eq!(r, Ok(()), "{name}");
        assert_eq!(t.marker(), "new\n");
        assert!(t.leftovers().is_empty(), "{name}: {:?}", t.leftovers());
        assert!(t.log().contains("hdiutil detach"));
        assert!(t.log().contains("--speed-limit 1024 --speed-time 30 -o"), "{}", t.log());
    }
}

#[test]
fn spec_0035_ca_11_failed_rename_puts_the_original_back() {
    let t = Tools::new("ca11-rename", SHA, "not set", "not set");
    let missing = t.root.join("apps/.Flask.app.new");
    assert!(swap_bundle(&t.bundle(), &missing).unwrap_err().starts_with("falha ao instalar: "));
    assert_eq!(t.marker(), "old");
    assert!(t.leftovers().is_empty(), "{:?}", t.leftovers());
}

#[tokio::test]
async fn spec_0035_ca_03_feed_reads_the_answer_and_its_status() {
    let dir = std::env::temp_dir().join(format!("flask-update-feed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let feed_with = |body: &str| {
        let curl = dir.join("curl");
        std::fs::write(&curl, format!("#!/bin/sh\necho \"$@\" > {}/args\n{body}\n", dir.display())).unwrap();
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
        GithubReleaseFeed::with_bin(&dir, RUNNING)
    };
    let json = format!(
        r#"{{"tag_name":"v0.2.0","assets":[{{"name":"Flask-0.2.0.dmg","browser_download_url":"https://x.test/f.dmg","digest":"sha256:{SHA}"}}]}}"#
    );
    let ok = feed_with(&format!("printf '%s\\n200' '{json}'")).latest().await.unwrap();
    assert_eq!((ok.version, ok.sha256.as_str()), (AppVersion { major: 0, minor: 2, patch: 0 }, SHA));
    let args = std::fs::read_to_string(dir.join("args")).unwrap();
    assert!(args.contains("User-Agent: Flask/0.1.0") && args.trim_end().ends_with("/releases/latest"), "{args}");

    let not_found = feed_with(r#"printf '{"message":"Not Found"}\n404'"#).latest().await;
    assert_eq!(not_found, Err("o GitHub respondeu 404".to_string()));
    let offline = feed_with("echo 'Could not resolve host' >&2; exit 6").latest().await;
    assert_eq!(offline, Err(NO_CONNECTION.to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}
