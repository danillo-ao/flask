//! Casos de uso da análise de tamanho (SPEC-0013): abrir, comparar e fechar arquivos locais.
use super::domain::{DiffNode, SizeAnalysis, diff};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Reads and parses a `--analyze-size` file; the only port of this context.
#[async_trait]
pub trait SizeFileReader: Send + Sync {
    async fn read(&self, path: &Path) -> Result<SizeAnalysis, String>;
}

/// Where an opened file goes: the single analysis, or one side of a comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Single,
    Old,
    New,
}

#[derive(Clone, Default)]
pub struct AppSizeView {
    pub single: Option<Arc<SizeAnalysis>>,
    pub old: Option<Arc<SizeAnalysis>>,
    pub new: Option<Arc<SizeAnalysis>>,
    /// Present when both sides of the comparison are open.
    pub diff: Option<Arc<DiffNode>>,
    /// File being read, for the progress state.
    pub loading: Option<String>,
    pub failure: Option<String>,
}

pub struct AppSizeService {
    reader: Arc<dyn SizeFileReader>,
    state: Mutex<AppSizeView>,
}

impl AppSizeService {
    pub fn new(reader: Arc<dyn SizeFileReader>) -> Arc<Self> {
        Arc::new(Self { reader, state: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, AppSizeView> {
        self.state.lock().expect("app size state poisoned")
    }

    pub fn view(&self) -> AppSizeView {
        self.lock().clone()
    }

    pub async fn open(&self, slot: Slot, path: PathBuf) {
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        {
            let mut s = self.lock();
            (s.loading, s.failure) = (Some(name), None);
        }
        let result = self.reader.read(&path).await;
        let pair = {
            let mut s = self.lock();
            s.loading = None;
            match result {
                Ok(a) => {
                    let a = Some(Arc::new(a));
                    match slot {
                        Slot::Single => s.single = a,
                        Slot::Old => s.old = a,
                        Slot::New => s.new = a,
                    }
                    s.diff = None;
                    s.old.clone().zip(s.new.clone())
                }
                Err(e) => {
                    s.failure = Some(e);
                    None
                }
            }
        };
        if let Some((old, new)) = pair {
            let (o, n) = (old.clone(), new.clone());
            let d = tokio::task::spawn_blocking(move || diff(&o.root, &n.root)).await;
            let mut s = self.lock();
            // A file opened meanwhile makes this diff stale.
            let same = s.old.as_ref().is_some_and(|x| Arc::ptr_eq(x, &old))
                && s.new.as_ref().is_some_and(|x| Arc::ptr_eq(x, &new));
            if let (Ok(d), true) = (d, same) {
                s.diff = Some(Arc::new(d));
            }
        }
    }

    /// Drops the analysis from memory.
    pub fn close(&self, slot: Slot) {
        let mut s = self.lock();
        match slot {
            Slot::Single => s.single = None,
            Slot::Old => s.old = None,
            Slot::New => s.new = None,
        }
        if slot != Slot::Single {
            s.diff = None;
        }
        s.failure = None;
    }
}
