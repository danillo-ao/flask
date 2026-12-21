//! Casos de uso da validação local de deep links (SPEC-0014): listar variantes, analisar, cancelar.
use super::domain::{AndroidIntentLink, DeepLinkReport, IosLinkSettings, Platform, android_report, ios_report};
use crate::shared_kernel::Clock;
use async_trait::async_trait;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::task::AbortHandle;

/// The session's `workspaceFolder` is a URI (`file:///…`, SPEC-0001 section 7); a plain path is kept.
pub fn project_dir(workspace_folder: &str) -> PathBuf {
    url::Url::parse(workspace_folder)
        .ok()
        .filter(|u| u.scheme() == "file")
        .and_then(|u| u.to_file_path().ok())
        .unwrap_or_else(|| PathBuf::from(workspace_folder))
}

/// iOS configurations and targets (`--list-build-options`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IosBuildOptions {
    pub configurations: Vec<String>,
    pub targets: Vec<String>,
}

/// Anticorruption port over `flutter analyze` (SPEC-0014 section 7). Only reads the project.
#[async_trait]
pub trait ProjectAnalyzer: Send + Sync {
    /// Platforms with a folder in the project; a missing one is not shown.
    fn platforms(&self, project: &Path) -> Vec<Platform>;
    async fn android_variants(&self, project: &Path) -> Result<Vec<String>, String>;
    async fn android_links(&self, project: &Path, variant: &str) -> Result<Vec<AndroidIntentLink>, String>;
    async fn ios_options(&self, project: &Path) -> Result<IosBuildOptions, String>;
    async fn ios_links(&self, project: &Path, configuration: &str, target: &str) -> Result<IosLinkSettings, String>;
}

/// A value read from the project.
#[derive(Clone, Debug, PartialEq)]
pub enum Fetch<T> {
    Loading,
    Ready(T),
    Failed(String),
}

#[derive(Clone, Default)]
pub struct DeepLinksView {
    pub platforms: Vec<Platform>,
    pub android_variants: Option<Fetch<Vec<String>>>,
    pub ios_options: Option<Fetch<IosBuildOptions>>,
    pub android: Option<Arc<DeepLinkReport>>,
    pub ios: Option<Arc<DeepLinkReport>>,
    /// Platform being analysed.
    pub running: Option<Platform>,
    pub failure: Option<String>,
}

#[derive(Default)]
struct Project {
    view: DeepLinksView,
    task: Option<AbortHandle>,
}

pub struct DeepLinksService {
    analyzer: Arc<dyn ProjectAnalyzer>,
    clock: Arc<dyn Clock>,
    projects: Mutex<HashMap<PathBuf, Project>>,
}

impl DeepLinksService {
    pub fn new(analyzer: Arc<dyn ProjectAnalyzer>, clock: Arc<dyn Clock>) -> Arc<Self> {
        Arc::new(Self { analyzer, clock, projects: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Project>> {
        self.projects.lock().expect("deep links state poisoned")
    }

    fn update(&self, project: &Path, f: impl FnOnce(&mut Project)) {
        f(self.lock().entry(project.to_path_buf()).or_default());
    }

    pub fn view(&self, project: &Path) -> DeepLinksView {
        self.lock().get(project).map(|p| p.view.clone()).unwrap_or_default()
    }

    /// First opening of the screen for a project: reads the variants once.
    pub async fn load_options(&self, project: &Path) {
        let platforms = self.analyzer.platforms(project);
        let first = {
            let mut projects = self.lock();
            let p = projects.entry(project.to_path_buf()).or_default();
            p.view.platforms = platforms.clone();
            let first = p.view.android_variants.is_none() && p.view.ios_options.is_none();
            if first {
                let has = |x| platforms.contains(&x);
                p.view.android_variants = has(Platform::Android).then_some(Fetch::Loading);
                p.view.ios_options = has(Platform::Ios).then_some(Fetch::Loading);
            }
            first
        };
        if !first {
            return;
        }
        if platforms.contains(&Platform::Android) {
            let r = self.analyzer.android_variants(project).await;
            self.update(project, |p| p.view.android_variants = Some(fetch(r)));
        }
        if platforms.contains(&Platform::Ios) {
            let r = self.analyzer.ios_options(project).await;
            self.update(project, |p| p.view.ios_options = Some(fetch(r)));
        }
    }

    /// Runs one analysis in the background; a new one replaces the running one.
    pub fn analyze(self: &Arc<Self>, project: &Path, platform: Platform, variant: String, target: String) {
        self.cancel(project);
        // Before spawning: a fast task must not find its `running` set after it finished.
        self.update(project, |p| (p.view.running, p.view.failure) = (Some(platform), None));
        let (this, key) = (self.clone(), project.to_path_buf());
        let task = tokio::spawn(async move {
            let now = || this.clock.now_ms();
            let report = match platform {
                Platform::Android => {
                    this.analyzer.android_links(&key, &variant).await.map(|l| android_report(&variant, &l, now()))
                }
                Platform::Ios => this
                    .analyzer
                    .ios_links(&key, &variant, &target)
                    .await
                    .map(|s| ios_report(&format!("{variant} ({target})"), &s, now())),
            };
            this.update(&key, |p| {
                p.view.running = None;
                p.task = None;
                match report {
                    Ok(r) => {
                        let r = Some(Arc::new(r));
                        match platform {
                            Platform::Android => p.view.android = r,
                            Platform::Ios => p.view.ios = r,
                        }
                    }
                    Err(e) => p.view.failure = Some(e),
                }
            });
        });
        self.update(project, |p| p.task = Some(task.abort_handle()));
    }

    /// Dropping the task drops the child process, which is killed (SPEC-0014 section 9).
    pub fn cancel(&self, project: &Path) {
        self.update(project, |p| {
            if let Some(t) = p.task.take() {
                t.abort();
            }
            p.view.running = None;
        });
    }
}

fn fetch<T>(r: Result<T, String>) -> Fetch<T> {
    match r {
        Ok(v) => Fetch::Ready(v),
        Err(e) => Fetch::Failed(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_folder_uri_becomes_a_path() {
        assert_eq!(project_dir("file:///Users/me/my%20app"), PathBuf::from("/Users/me/my app"));
        assert_eq!(project_dir("/Users/me/app"), PathBuf::from("/Users/me/app"));
    }
}
