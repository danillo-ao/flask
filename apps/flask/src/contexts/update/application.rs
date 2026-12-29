//! Casos de uso da atualização (SPEC-0035 seção 6, SPEC-0041): localizar o bundle, buscar, instalar,
//! reiniciar e mudar a política.
use super::domain::{AppVersion, PublishedRelease, Update, UpdatePolicy, UpdateState, bundle_of, no_write_access};
use crate::shared_kernel::{Clock, Preferences};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The latest published release (SPEC-0035 section 7). The error is the reason shown to the user.
#[async_trait]
pub trait ReleaseFeed: Send + Sync {
    async fn latest(&self) -> Result<PublishedRelease, String>;
}

/// Replaces the bundle in place and reopens it (SPEC-0035 section 7). Errors are reasons shown to the user.
#[async_trait]
pub trait Installer: Send + Sync {
    fn can_write(&self, dir: &Path) -> bool;
    /// Download, checks and swap. On error the bundle is left as it was.
    async fn install(&self, bundle: &Path, release: &PublishedRelease) -> Result<(), String>;
    /// Opens `bundle` once this process has ended; the caller then closes Flask.
    fn restart(&self, bundle: &Path) -> Result<(), String>;
}

#[derive(Clone, Debug)]
pub struct UpdateView {
    pub running: AppVersion,
    pub state: UpdateState,
    pub policy: UpdatePolicy,
    /// Why the policy last chosen was not saved, if it was not.
    pub policy_unsaved: Option<String>,
}

const SECTION: &str = "update";
const KEY: &str = "policy";

pub struct UpdateService {
    feed: Arc<dyn ReleaseFeed>,
    installer: Arc<dyn Installer>,
    clock: Arc<dyn Clock>,
    bundle: Option<PathBuf>,
    update: Mutex<Update>,
    /// Where the policy is kept between launches; `None` keeps it for this run only.
    prefs: Option<Preferences>,
    policy_unsaved: Mutex<Option<String>>,
}

impl UpdateService {
    /// Locates the bundle from the running executable; where Flask cannot replace itself the
    /// state is `Unavailable` for the whole execution.
    pub fn new(
        feed: Arc<dyn ReleaseFeed>,
        installer: Arc<dyn Installer>,
        clock: Arc<dyn Clock>,
        running: AppVersion,
        exe: &Path,
        prefs: Option<Preferences>,
    ) -> Arc<Self> {
        let located = bundle_of(exe).map_err(str::to_string).and_then(|bundle| {
            let dir = bundle.parent().unwrap_or(Path::new("/"));
            if installer.can_write(dir) { Ok(bundle) } else { Err(no_write_access(dir)) }
        });
        let saved = prefs.as_ref().and_then(|p| p.get(SECTION, KEY));
        let update = Update::new(running, located.as_ref().err().cloned(), UpdatePolicy::parse(saved.as_deref()));
        Arc::new(Self {
            feed,
            installer,
            clock,
            bundle: located.ok(),
            update: Mutex::new(update),
            prefs,
            policy_unsaved: Mutex::default(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Update> {
        self.update.lock().expect("update state poisoned")
    }

    pub fn view(&self) -> UpdateView {
        let policy_unsaved = self.policy_unsaved.lock().expect("update policy poisoned").clone();
        let u = self.lock();
        UpdateView { running: u.running(), state: u.state().clone(), policy: u.policy, policy_unsaved }
    }

    /// Applies at once and starts, cancels or undoes nothing (SPEC-0041 section 5). A failed write
    /// only means the choice is not kept for the next launch.
    pub fn set_policy(&self, policy: UpdatePolicy) {
        self.lock().policy = policy;
        let unsaved = self.prefs.as_ref().and_then(|p| p.set(SECTION, KEY, policy.as_str()).err());
        *self.policy_unsaved.lock().expect("update policy poisoned") = unsaved;
    }

    /// The check on open (SPEC-0035 CA-05): the same as the button, without the user, unless the
    /// policy leaves checking to them (SPEC-0041 CA-04).
    pub fn start(self: &Arc<Self>) {
        let policy = self.lock().policy;
        if policy != UpdatePolicy::Manual {
            self.check();
        }
    }

    /// "Buscar atualizações": checks and, when a newer version is out, installs or offers it by the policy.
    pub fn check(self: &Arc<Self>) {
        if !self.lock().begin_check() {
            return; // CA-08
        }
        let this = self.clone();
        tokio::spawn(async move { this.run().await });
    }

    async fn run(&self) {
        let release = match self.feed.latest().await {
            Ok(r) => r,
            Err(reason) => return self.fail(reason),
        };
        let now = self.clock.now_ms();
        let wanted = self.lock().release_found(release, now);
        if let Some(release) = wanted {
            self.install_now(release).await;
        }
    }

    /// "Instalar X.Y.Z": installs the release already found, without asking the feed again.
    pub fn install(self: &Arc<Self>) {
        let Some(release) = self.lock().begin_install() else { return };
        let this = self.clone();
        tokio::spawn(async move { this.install_now(release).await });
    }

    async fn install_now(&self, release: PublishedRelease) {
        let Some(bundle) = self.bundle.as_deref() else { return }; // only `Unavailable` has none
        match self.installer.install(bundle, &release).await {
            Ok(()) => self.lock().installed(),
            Err(reason) => self.fail(reason),
        }
    }

    fn fail(&self, reason: String) {
        let now = self.clock.now_ms();
        self.lock().failed(reason, now);
    }

    /// "Reiniciar agora": only once the new version is in place.
    pub fn restart(&self) -> Result<(), String> {
        match (&self.bundle, self.lock().state()) {
            (Some(bundle), UpdateState::ReadyToRestart { .. }) => self.installer.restart(bundle),
            _ => Err("nenhuma versão nova instalada".into()),
        }
    }
}
