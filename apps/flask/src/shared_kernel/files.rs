//! Files the user asked for (timeline, HAR, logs): exports are whole or absent, and only the user can read them.
use std::io::Write;
use std::path::{Path, PathBuf};

/// New files readable by the user only (SPEC-0029 CA-09).
fn private_options() -> std::fs::OpenOptions {
    let mut o = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o
}

/// A file that receives lines as they come (SPEC-0029 "Salvar em disco").
pub trait AppendFile: Send + Sync {
    /// Opens `path` to append, creating it readable by the user only.
    fn open(&self, path: &Path) -> Result<Box<dyn Write + Send>, String>;
}

pub struct LocalAppendFile;

impl AppendFile for LocalAppendFile {
    fn open(&self, path: &Path) -> Result<Box<dyn Write + Send>, String> {
        let f = private_options().append(true).create(true).open(path).map_err(|e| e.to_string())?;
        Ok(Box::new(std::io::BufWriter::new(f)))
    }
}

/// The file the user chose for an export.
pub trait ExportFile: Send + Sync {
    /// Writes all of `bytes` or leaves the file as it was.
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), String>;
}

/// Writes the whole file or nothing: a sibling temporary file renamed over the target (SPEC-0010 CA-09).
pub struct AtomicFile;

impl ExportFile for AtomicFile {
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        write_atomically(path, |f| f.write_all(bytes)).map_err(|e| e.to_string())
    }
}

pub fn write_atomically(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let name = path.file_name().ok_or_else(|| std::io::Error::other("caminho sem nome de arquivo"))?;
    let tmp = path.with_file_name(format!(".{}.flask-tmp", name.to_string_lossy()));
    let result = private_options().write(true).create(true).truncate(true).open(&tmp).and_then(|mut f| {
        write(&mut f)?;
        f.sync_all()
    });
    let result = result.and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// `preferences.json`: interface choices the user made (SPEC-0034), never data from the inspected app.
/// A JSON object of sections, each an object of string values.
pub struct Preferences {
    path: PathBuf,
}

impl Preferences {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// `section.key`, or `None` when the file is missing, unreadable, not JSON or holds something else.
    pub fn get(&self, section: &str, key: &str) -> Option<String> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        let doc: serde_json::Value = serde_json::from_str(&text).ok()?;
        doc.get(section)?.get(key)?.as_str().map(str::to_owned)
    }

    /// Sets `section.key` and keeps every other field. The file is replaced whole or left as it was.
    pub fn set(&self, section: &str, key: &str, value: &str) -> Result<(), String> {
        let mut doc = std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}));
        if !doc[section].is_object() {
            doc[section] = serde_json::json!({});
        }
        doc[section][key] = value.into();
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
        write_atomically(&self.path, |f| f.write_all(&bytes)).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("flask-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn spec_0010_ca_09_failure_mid_write_keeps_the_previous_file() {
        let dir = temp_dir("export-fail");
        let target = dir.join("trace.json");
        std::fs::write(&target, "old").unwrap();
        let r = write_atomically(&target, |f| {
            f.write_all(b"{\"traceEvents\": [")?;
            Err(std::io::Error::other("disk full"))
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "temporary file left behind");
        // A new target that fails is never created.
        let fresh = dir.join("new.json");
        assert!(write_atomically(&fresh, |_| Err(std::io::Error::other("x"))).is_err());
        assert!(!fresh.exists());
        AtomicFile.write(&fresh, b"ok").unwrap();
        assert_eq!(std::fs::read_to_string(&fresh).unwrap(), "ok");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
