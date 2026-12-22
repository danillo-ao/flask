//! Adaptadores da atualização (SPEC-0035 seção 7, ADR-0013): `curl`, `shasum`, `hdiutil`, `codesign`
//! e `ditto` do macOS, por caminho absoluto, sem shell; a resposta do GitHub vira `PublishedRelease` aqui.
use super::application::{Installer, ReleaseFeed};
use super::domain::{AppVersion, PublishedRelease, signature_matches};
use async_trait::async_trait;
use serde_json::Value;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

pub const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/danillo-ao/flask/releases/latest";
/// Where macOS keeps every tool used here.
pub const SYSTEM_BIN: &str = "/usr/bin";

pub const NO_CONNECTION: &str = "sem conexão com o GitHub";
pub const DOWNLOAD_INTERRUPTED: &str = "o download foi interrompido";
pub const SHA_MISMATCH: &str = "o SHA-256 do download não confere";
pub const SIGNATURE_MISMATCH: &str = "a assinatura da versão nova não confere";

pub fn install_failure(error: impl std::fmt::Display) -> String {
    format!("falha ao instalar: {error}")
}

/// Turns the `releases/latest` answer into a `PublishedRelease`, reading only `tag_name` and the
/// `Flask-<version>.dmg` asset's `browser_download_url` and `digest`.
pub fn parse_release(v: &Value) -> Result<PublishedRelease, String> {
    let tag = v["tag_name"].as_str().unwrap_or_default();
    let version = AppVersion::parse(tag).ok_or_else(|| format!("a release {tag} não tem versão válida"))?;
    let name = format!("Flask-{version}.dmg");
    let asset = v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["name"].as_str() == Some(name.as_str()))
        .and_then(|a| Some((a, a["browser_download_url"].as_str()?)));
    let Some((asset, url)) = asset else { return Err(format!("a release {version} não tem {name}")) };
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| format!("o anexo {name} não tem SHA-256 publicado"))?;
    Ok(PublishedRelease { version, dmg_url: url.to_string(), sha256: sha256.to_ascii_lowercase() })
}

/// `curl` arguments for the latest release: only `Accept` and `User-Agent`, a 10 s limit, and the
/// HTTP status appended after the body.
pub fn release_request(running: AppVersion) -> Vec<String> {
    [
        "--silent",
        "--show-error",
        "--location",
        "--max-time",
        "10",
        "--header",
        "Accept: application/vnd.github+json",
        "--header",
        &format!("User-Agent: Flask/{running}"),
        "--write-out",
        "\n%{http_code}",
        LATEST_RELEASE_URL,
    ]
    .map(str::to_string)
    .to_vec()
}

async fn output(program: PathBuf, args: &[&OsStr]) -> std::io::Result<Output> {
    tokio::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true) // nothing outlives a dropped check
        .output()
        .await
}

fn last_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default().trim().into()
}

pub struct GithubReleaseFeed {
    bin: PathBuf,
    running: AppVersion,
}

impl GithubReleaseFeed {
    pub fn new(running: AppVersion) -> Self {
        Self::with_bin(SYSTEM_BIN, running)
    }

    pub fn with_bin(bin: impl Into<PathBuf>, running: AppVersion) -> Self {
        Self { bin: bin.into(), running }
    }
}

#[async_trait]
impl ReleaseFeed for GithubReleaseFeed {
    async fn latest(&self) -> Result<PublishedRelease, String> {
        let args = release_request(self.running);
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let out = output(self.bin.join("curl"), &args).await.map_err(|_| NO_CONNECTION.to_string())?;
        if !out.status.success() {
            return Err(NO_CONNECTION.into());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let (body, status) = text.rsplit_once('\n').unwrap_or(("", &text));
        if status.trim() != "200" {
            return Err(format!("o GitHub respondeu {}", status.trim()));
        }
        parse_release(&serde_json::from_str(body).unwrap_or(Value::Null))
    }
}

/// `TeamIdentifier=` of `codesign -dv` (it writes to stderr); "not set" is no Team ID.
pub fn team_identifier(codesign_dv: &str) -> Option<String> {
    codesign_dv
        .lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != "not set")
        .map(str::to_string)
}

/// `sh` script and arguments that open `bundle` once `pid` no longer exists. The values go as
/// positional arguments, never into the script text.
pub fn restart_command(pid: u32, bundle: &Path) -> (PathBuf, Vec<String>) {
    let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open "$2""#;
    let args =
        vec!["-c".into(), script.into(), "flask-restart".into(), pid.to_string(), bundle.to_string_lossy().into()];
    (PathBuf::from("/bin/sh"), args)
}

/// Renames `bundle` aside, puts `new` in its place and drops the old one. If `new` cannot take
/// its place, the old bundle goes back; `new` never remains (SPEC-0035 section 9).
pub fn swap_bundle(bundle: &Path, new: &Path) -> Result<(), String> {
    let old = sibling(bundle, "old");
    let _ = std::fs::remove_dir_all(&old); // left by a run that died midway
    if let Err(e) = std::fs::rename(bundle, &old) {
        let _ = std::fs::remove_dir_all(new);
        return Err(install_failure(e));
    }
    if let Err(e) = std::fs::rename(new, bundle) {
        let _ = std::fs::rename(&old, bundle);
        let _ = std::fs::remove_dir_all(new);
        return Err(install_failure(e));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// `.Flask.app.<suffix>` next to `Flask.app`.
fn sibling(bundle: &Path, suffix: &str) -> PathBuf {
    let name = bundle.file_name().unwrap_or_default().to_string_lossy();
    bundle.with_file_name(format!(".{name}.{suffix}"))
}

pub struct BundleInstaller {
    bin: PathBuf,
    tmp_root: PathBuf,
}

impl Default for BundleInstaller {
    fn default() -> Self {
        Self { bin: SYSTEM_BIN.into(), tmp_root: std::env::temp_dir() }
    }
}

impl BundleInstaller {
    pub fn new(bin: impl Into<PathBuf>, tmp_root: impl Into<PathBuf>) -> Self {
        Self { bin: bin.into(), tmp_root: tmp_root.into() }
    }

    async fn run(&self, tool: &str, args: &[&OsStr]) -> Result<Output, String> {
        output(self.bin.join(tool), args).await.map_err(|e| install_failure(format!("{tool}: {e}")))
    }

    /// Runs `tool`; on a non-zero exit the error is `failure` or, without one, its last stderr line.
    async fn step(&self, tool: &str, args: &[&OsStr], failure: Option<&str>) -> Result<Output, String> {
        let out = self.run(tool, args).await?;
        if out.status.success() {
            return Ok(out);
        }
        Err(failure.map_or_else(|| install_failure(format!("{tool}: {}", last_line(&out.stderr))), str::to_string))
    }

    async fn team_id(&self, app: &Path) -> Option<String> {
        let out = self.run("codesign", &["-dv".as_ref(), app.as_os_str()]).await.ok()?;
        team_identifier(&String::from_utf8_lossy(&out.stderr))
    }

    async fn valid_signature(&self, app: &Path) -> bool {
        let args = ["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), app.as_os_str()];
        self.run("codesign", &args).await.is_ok_and(|o| o.status.success())
    }

    async fn install_in(&self, tmp: &Path, bundle: &Path, release: &PublishedRelease) -> Result<(), String> {
        let dmg = tmp.join("Flask.dmg");
        let download =
            ["--fail", "--location", "--connect-timeout", "10", "--speed-limit", "1024", "--speed-time", "30"];
        let mut args: Vec<&OsStr> = download.iter().map(OsStr::new).collect();
        args.extend(["-o".as_ref(), dmg.as_os_str(), release.dmg_url.as_ref()]);
        self.step("curl", &args, Some(DOWNLOAD_INTERRUPTED)).await?;

        let out = self.step("shasum", &["-a".as_ref(), "256".as_ref(), dmg.as_os_str()], None).await?;
        let digest = String::from_utf8_lossy(&out.stdout).split_whitespace().next().unwrap_or_default().to_lowercase();
        if digest != release.sha256 {
            return Err(SHA_MISMATCH.into());
        }

        let mnt = tmp.join("mnt");
        let mut attach: Vec<&OsStr> = ["attach", "-nobrowse", "-readonly", "-mountpoint"].map(OsStr::new).to_vec();
        attach.extend([mnt.as_os_str(), dmg.as_os_str()]);
        self.step("hdiutil", &attach, None).await?;
        let new = sibling(bundle, "new");
        let copied = self.copy_checked(&mnt.join("Flask.app"), bundle, &new).await;
        let detached = self.step("hdiutil", &["detach".as_ref(), mnt.as_os_str()], None).await;
        if let Err(e) = copied.and(detached) {
            let _ = std::fs::remove_dir_all(&new);
            return Err(e);
        }
        swap_bundle(bundle, &new)
    }

    /// Checks the signature of the mounted bundle against the running one, then copies it to `new`.
    async fn copy_checked(&self, app: &Path, bundle: &Path, new: &Path) -> Result<(), String> {
        if !app.is_dir() {
            return Err(install_failure("o .dmg não tem Flask.app"));
        }
        let current = self.team_id(bundle).await;
        let signed = match current {
            None => None, // an unsigned Flask accepts any bundle (ADR-0013)
            Some(_) if self.valid_signature(app).await => self.team_id(app).await,
            Some(_) => None,
        };
        if !signature_matches(current.as_deref(), signed.as_deref()) {
            return Err(SIGNATURE_MISMATCH.into());
        }
        let _ = std::fs::remove_dir_all(new);
        self.step("ditto", &[app.as_os_str(), new.as_os_str()], None).await.map(drop)
    }
}

#[async_trait]
impl Installer for BundleInstaller {
    fn can_write(&self, dir: &Path) -> bool {
        // A probe, not the mode bits: they do not tell what this user may do.
        let probe = dir.join(format!(".flask-write-probe-{}", std::process::id()));
        let ok = std::fs::File::create(&probe).is_ok();
        let _ = std::fs::remove_file(&probe);
        ok
    }

    async fn install(&self, bundle: &Path, release: &PublishedRelease) -> Result<(), String> {
        let tmp = self.tmp_root.join(format!("flask-update-{}-{}", std::process::id(), release.version));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).map_err(install_failure)?;
        let result = self.install_in(&tmp, bundle, release).await;
        let _ = std::fs::remove_dir_all(&tmp);
        result
    }

    fn restart(&self, bundle: &Path) -> Result<(), String> {
        use std::os::unix::process::CommandExt;
        let (program, args) = restart_command(std::process::id(), bundle);
        std::process::Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0) // not in Flask's group, so it outlives Flask's exit
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SHA: &str = "ab00000000000000000000000000000000000000000000000000000000000000";

    fn release(tag: &str, assets: Value) -> Value {
        json!({"tag_name": tag, "name": "ignored", "assets": assets})
    }

    #[test]
    fn spec_0035_ca_02_github_answer_becomes_a_published_release() {
        let url = "https://github.com/danillo-ao/flask/releases/download/v0.2.0/Flask-0.2.0.dmg";
        let dmg = json!({"name": "Flask-0.2.0.dmg", "browser_download_url": url, "digest": format!("sha256:{SHA}")});
        let other = json!({"name": "flask-bridge-0.1.0.vsix", "browser_download_url": "x", "digest": "sha256:00"});
        let r = parse_release(&release("v0.2.0", json!([other, dmg]))).unwrap();
        let version = AppVersion { major: 0, minor: 2, patch: 0 };
        assert_eq!(r, PublishedRelease { version, dmg_url: url.into(), sha256: SHA.into() });

        let e = parse_release(&release("v0.2.0", json!([other]))).unwrap_err();
        assert_eq!(e, "a release 0.2.0 não tem Flask-0.2.0.dmg");
        let no_digest = json!({"name": "Flask-0.2.0.dmg", "browser_download_url": url});
        let e = parse_release(&release("v0.2.0", json!([no_digest]))).unwrap_err();
        assert_eq!(e, "o anexo Flask-0.2.0.dmg não tem SHA-256 publicado");
        let e = parse_release(&release("nightly", json!([dmg]))).unwrap_err();
        assert_eq!(e, "a release nightly não tem versão válida");
    }

    #[test]
    fn spec_0035_ca_03_request_goes_to_latest_release_with_only_accept_and_user_agent() {
        let args = release_request(AppVersion { major: 0, minor: 1, patch: 0 });
        assert_eq!(
            args.last().map(String::as_str),
            Some("https://api.github.com/repos/danillo-ao/flask/releases/latest")
        );
        let headers: Vec<&str> = args.windows(2).filter(|w| w[0] == "--header").map(|w| w[1].as_str()).collect();
        assert_eq!(headers, ["Accept: application/vnd.github+json", "User-Agent: Flask/0.1.0"]);
        assert!(!args.iter().any(|a| a == "-H" || a.starts_with("--data") || a == "--cookie"));
    }

    #[test]
    fn spec_0035_ca_12_restart_waits_for_the_pid_before_opening() {
        let (program, args) = restart_command(4242, Path::new("/Applications/My Apps/Flask.app"));
        assert_eq!(program, Path::new("/bin/sh"));
        let script = &args[1];
        let (wait, open) = (script.find("while kill -0 \"$1\"").unwrap(), script.find("open \"$2\"").unwrap());
        assert!(wait < open, "{script}");
        assert_eq!(&args[3..], ["4242", "/Applications/My Apps/Flask.app"]);
    }

    #[test]
    fn spec_0035_ca_09_team_identifier_of_codesign_output() {
        let dv = "Executable=/A/Flask.app/Contents/MacOS/flask\nTeamIdentifier=ABCDE12345\nSealed Resources version=2";
        assert_eq!(team_identifier(dv).as_deref(), Some("ABCDE12345"));
        assert_eq!(team_identifier("Signature=adhoc\nTeamIdentifier=not set"), None);
        assert_eq!(team_identifier("code object is not signed at all"), None);
    }
}
