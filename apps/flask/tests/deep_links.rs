//! SPEC-0014: validação local de deep links contra um `flutter` falso num projeto temporário.
use flask::contexts::deep_links::application::{DeepLinksService, ProjectAnalyzer};
use flask::contexts::deep_links::domain::{DeepLinkRule, Platform};
use flask::contexts::deep_links::infrastructure::{FlutterCliAnalyzer, SDK_NOT_FOUND};
use flask::shared_kernel::SystemClock;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// A project whose `package_config.json` points at a fake SDK; `flutter` runs `body` in sh.
fn project(name: &str, body: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("flask-deeplinks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (proj, sdk) = (dir.join("app"), dir.join("sdk"));
    std::fs::create_dir_all(proj.join(".dart_tool")).unwrap();
    std::fs::create_dir_all(proj.join("android")).unwrap();
    std::fs::create_dir_all(sdk.join("bin")).unwrap();
    let config = match body {
        Some(body) => {
            let flutter = sdk.join("bin/flutter");
            std::fs::write(&flutter, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::process::Command::new("chmod").arg("+x").arg(&flutter).status().unwrap();
            format!(r#"{{"configVersion": 2, "flutterRoot": "file://{}"}}"#, sdk.display())
        }
        None => r#"{"configVersion": 2, "packages": []}"#.to_string(),
    };
    std::fs::write(proj.join(".dart_tool/package_config.json"), config).unwrap();
    proj
}

fn log(project: &Path) -> String {
    std::fs::read_to_string(project.join("calls.log")).unwrap_or_default()
}

#[tokio::test]
async fn spec_0014_ca_06_without_flutter_root_no_process_starts() {
    let p = project("ca06", None);
    let svc = DeepLinksService::new(Arc::new(FlutterCliAnalyzer::default()), Arc::new(SystemClock));
    svc.analyze(&p, Platform::Android, "debug".into(), String::new());
    for _ in 0..300 {
        if svc.view(&p).running.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let failure = svc.view(&p).failure.expect("failure");
    assert!(failure.starts_with("SDK do Flutter não encontrado"), "{failure}");
    assert_eq!(failure, SDK_NOT_FOUND);
    assert!(!p.join("calls.log").exists());
}

#[tokio::test]
async fn spec_0014_ca_07_a_command_past_the_timeout_is_killed() {
    let p = project("ca07", Some("echo $$ > \"$PWD/pid\"\nexec sleep 30"));
    let analyzer = FlutterCliAnalyzer::with_timeout(Duration::from_millis(500));
    let err = analyzer.android_variants(&p).await.expect_err("timeout");
    assert!(err.starts_with("Tempo esgotado"), "{err}");
    let pid = std::fs::read_to_string(p.join("pid")).unwrap().trim().to_string();
    let mut gone = false;
    for _ in 0..100 {
        let out = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid]).output().unwrap();
        let stat = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if stat.is_empty() || stat.starts_with('Z') {
            gone = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(gone, "process {pid} still running");
}

#[tokio::test]
async fn spec_0014_ca_08_debug_analysis_runs_the_app_link_command_in_the_project() {
    let json = r#"{"applicationId":"a","deeplinkingFlagEnabled":false,"deeplinks":[{"scheme":"http","host":"*.example.com","path":"/x","intentFilterCheck":{"hasAutoVerify":false,"hasActionView":true,"hasDefaultCategory":true,"hasBrowsableCategory":true}}]}"#;
    let body = format!(
        "echo \"$PWD|$*\" >> calls.log\nmkdir -p build\necho '{json}' > build/links.json\necho \"Running Gradle task...\"\necho \"result saved in $PWD/build/links.json\""
    );
    let p = project("ca08", Some(&body));
    let svc = DeepLinksService::new(Arc::new(FlutterCliAnalyzer::default()), Arc::new(SystemClock));
    svc.analyze(&p, Platform::Android, "debug".into(), String::new());
    for _ in 0..300 {
        if svc.view(&p).android.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let cwd = std::fs::canonicalize(&p).unwrap();
    assert_eq!(
        log(&p).trim(),
        format!("{}|analyze --android --output-app-link-settings --build-variant=debug", cwd.display())
    );
    let report = svc.view(&p).android.expect("report");
    let rules: Vec<_> = report.issues[0].iter().map(|i| i.rule).collect();
    assert_eq!(rules, [DeepLinkRule::NotHttps, DeepLinkRule::MissingAutoVerify, DeepLinkRule::WildcardHost]);
    assert_eq!(report.links[0].host, "*.example.com");
}

/// Runs the real Flutter SDK (Gradle: slow) on a Flutter project whose Android manifest declares an
/// app link intent filter: `FLASK_FLUTTER_PROJECT=<path> cargo test --test deep_links -- --ignored`.
#[tokio::test]
#[ignore = "needs the Flutter SDK, Gradle and FLASK_FLUTTER_PROJECT"]
async fn spec_0014_ca_09_project_lists_its_declared_domain() {
    let p = PathBuf::from(std::env::var("FLASK_FLUTTER_PROJECT").expect("FLASK_FLUTTER_PROJECT"));
    let analyzer = FlutterCliAnalyzer::default();
    assert!(analyzer.android_variants(&p).await.unwrap().contains(&"debug".to_string()));
    let links = analyzer.android_links(&p, "debug").await.unwrap();
    assert!(links.iter().any(|l| !l.host.is_empty()), "{links:?}");
}
