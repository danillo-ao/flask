//! Adaptador sobre `flutter analyze` (SPEC-0014 seção 7): processo filho, sem shell, sem rede.
use super::application::{IosBuildOptions, ProjectAnalyzer};
use super::domain::{AndroidIntentLink, IosLinkSettings, Platform};
use async_trait::async_trait;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

pub const SDK_NOT_FOUND: &str = "SDK do Flutter não encontrado; rode `flutter pub get` no projeto";
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

/// `flutterRoot` of `.dart_tool/package_config.json` + `/bin/flutter`.
pub fn flutter_executable(project: &Path) -> Result<PathBuf, String> {
    let text = std::fs::read_to_string(project.join(".dart_tool/package_config.json")).map_err(|_| SDK_NOT_FOUND)?;
    let config: Value = serde_json::from_str(&text).map_err(|_| SDK_NOT_FOUND)?;
    let root = config["flutterRoot"].as_str().ok_or(SDK_NOT_FOUND)?;
    let root = url::Url::parse(root).ok().and_then(|u| u.to_file_path().ok()).ok_or(SDK_NOT_FOUND)?;
    Ok(root.join("bin").join("flutter"))
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// The last line that parses as JSON: the CLI prints progress lines before it.
fn last_json(stdout: &str) -> Option<Value> {
    stdout
        .lines()
        .rev()
        .find_map(|l| serde_json::from_str(l.trim()).ok().filter(|v: &Value| v.is_array() || v.is_object()))
}

/// `result saved in <path>.json`.
fn saved_path(stdout: &str) -> Option<PathBuf> {
    stdout.lines().find_map(|l| l.split_once("result saved in ").map(|(_, p)| PathBuf::from(p.trim())))
}

pub fn parse_android_links(v: &Value) -> Option<Vec<AndroidIntentLink>> {
    let flag = |l: &Value, k: &str| l["intentFilterCheck"][k].as_bool().unwrap_or(false);
    Some(
        v["deeplinks"]
            .as_array()?
            .iter()
            .map(|l| AndroidIntentLink {
                scheme: l["scheme"].as_str().unwrap_or("").to_string(),
                host: l["host"].as_str().unwrap_or("").to_string(),
                path: l["path"].as_str().map(str::to_string),
                has_auto_verify: flag(l, "hasAutoVerify"),
                has_default_category: flag(l, "hasDefaultCategory"),
                has_browsable_category: flag(l, "hasBrowsableCategory"),
            })
            .collect(),
    )
}

pub fn parse_ios_settings(v: &Value) -> Option<IosLinkSettings> {
    Some(IosLinkSettings {
        team_identifier: v["teamIdentifier"].as_str().map(str::to_string),
        associated_domains: v["associatedDomains"]
            .as_array()?
            .iter()
            .filter_map(|d| d.as_str().map(str::to_string))
            .collect(),
    })
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

pub struct FlutterCliAnalyzer {
    timeout: Duration,
}

impl Default for FlutterCliAnalyzer {
    fn default() -> Self {
        Self { timeout: COMMAND_TIMEOUT }
    }
}

impl FlutterCliAnalyzer {
    pub fn with_timeout(timeout: Duration) -> Self {
        Self { timeout }
    }

    /// Runs `flutter <args>` in the project; stdout on success, the last 20 stderr lines otherwise.
    async fn run(&self, project: &Path, args: &[&str]) -> Result<String, String> {
        let flutter = flutter_executable(project)?; // CA-06: no SDK, no process
        let child = tokio::process::Command::new(flutter)
            .args(args)
            .current_dir(project)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true) // timeout and cancel drop the future, and with it the child
            .spawn()
            .map_err(|e| format!("Não foi possível rodar o flutter: {e}"))?;
        let out = tokio::time::timeout(self.timeout, child.wait_with_output())
            .await
            .map_err(|_| format!("Tempo esgotado ({} s): flutter {}", self.timeout.as_secs(), args.join(" ")))?
            .map_err(|e| e.to_string())?;
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let text = if stderr.trim().is_empty() { tail(&stdout, 20) } else { tail(&stderr, 20) };
            return Err(format!("flutter {} falhou:\n{text}", args.join(" ")));
        }
        Ok(stdout)
    }

    /// Runs, then reads the JSON file the command reports.
    async fn run_saved<T>(&self, project: &Path, args: &[&str], parse: fn(&Value) -> Option<T>) -> Result<T, String> {
        let stdout = self.run(project, args).await?;
        let unexpected = || format!("Saída inesperada de flutter {}:\n{}", args.join(" "), tail(&stdout, 20));
        let path = saved_path(&stdout).ok_or_else(unexpected)?;
        let text = tokio::fs::read_to_string(&path).await.map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).ok().as_ref().and_then(parse).ok_or_else(unexpected)
    }
}

#[async_trait]
impl ProjectAnalyzer for FlutterCliAnalyzer {
    fn platforms(&self, project: &Path) -> Vec<Platform> {
        [(Platform::Android, "android"), (Platform::Ios, "ios")]
            .into_iter()
            .filter(|(_, dir)| project.join(dir).is_dir())
            .map(|(p, _)| p)
            .collect()
    }

    async fn android_variants(&self, project: &Path) -> Result<Vec<String>, String> {
        let args = ["analyze", "--android", "--list-build-variants"];
        let stdout = self.run(project, &args).await?;
        last_json(&stdout)
            .filter(Value::is_array)
            .map(|v| strings(&v))
            .ok_or_else(|| format!("Saída inesperada de flutter {}:\n{}", args.join(" "), tail(&stdout, 20)))
    }

    async fn android_links(&self, project: &Path, variant: &str) -> Result<Vec<AndroidIntentLink>, String> {
        let flag = format!("--build-variant={variant}");
        let args = ["analyze", "--android", "--output-app-link-settings", flag.as_str()];
        self.run_saved(project, &args, parse_android_links).await
    }

    async fn ios_options(&self, project: &Path) -> Result<IosBuildOptions, String> {
        let args = ["analyze", "--ios", "--list-build-options"];
        let stdout = self.run(project, &args).await?;
        last_json(&stdout)
            .filter(Value::is_object)
            .map(|v| IosBuildOptions { configurations: strings(&v["configurations"]), targets: strings(&v["targets"]) })
            .ok_or_else(|| format!("Saída inesperada de flutter {}:\n{}", args.join(" "), tail(&stdout, 20)))
    }

    async fn ios_links(&self, project: &Path, configuration: &str, target: &str) -> Result<IosLinkSettings, String> {
        let (c, t) = (format!("--configuration={configuration}"), format!("--target={target}"));
        let args = ["analyze", "--ios", "--output-universal-link-settings", c.as_str(), t.as_str()];
        self.run_saved(project, &args, parse_ios_settings).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_the_cli_output_formats() {
        let out = "BuildVariant: release\nRunning Gradle task 'printBuildVariants'...  14.9s\n[\"debug\",\"release\",\"profile\"]\n";
        assert_eq!(strings(&last_json(out).unwrap()), ["debug", "release", "profile"]);
        let saved = "Running Gradle task...\nresult saved in /p/build/deeplink_data/app-link-settings-debug.json\n";
        assert_eq!(saved_path(saved), Some(PathBuf::from("/p/build/deeplink_data/app-link-settings-debug.json")));
        let links = parse_android_links(&json!({"applicationId": "a", "deeplinks": [{"scheme": "https",
            "host": "sample.flask.example", "path": "/counter.*", "intentFilterCheck": {"hasAutoVerify": true,
            "hasActionView": true, "hasDefaultCategory": true, "hasBrowsableCategory": false}}]}))
        .unwrap();
        assert_eq!((links[0].host.as_str(), links[0].has_browsable_category), ("sample.flask.example", false));
        let ios = parse_ios_settings(&json!({"bundleIdentifier": "b", "teamIdentifier": "T", "associatedDomains": []}));
        assert_eq!(ios.unwrap().team_identifier.as_deref(), Some("T"));
    }

    /// SPEC-0014 CA-10: this context opens no network connection; it only runs a child process and reads files.
    #[test]
    fn spec_0014_ca_10_the_context_has_no_network_code() {
        let sources = [
            include_str!("application.rs"),
            include_str!("domain.rs"),
            include_str!("presentation.rs"),
            include_str!("infrastructure.rs"),
        ];
        let banned = ["std::net", "tokio::net", "TcpStream", "UdpSocket", "tokio_tungstenite", "reqwest", "hyper"];
        for (i, src) in sources.iter().enumerate() {
            let code: String = src.lines().filter(|l| !l.contains("banned")).collect::<Vec<_>>().join("\n");
            for b in banned {
                assert!(!code.contains(b), "file {i} uses {b}");
            }
        }
    }
}
