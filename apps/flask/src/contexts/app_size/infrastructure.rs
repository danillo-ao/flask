//! Leitura local do JSON de `flutter build --analyze-size` (SPEC-0013 seção 7).
use super::application::SizeFileReader;
use super::domain::{SizeAnalysis, SizeNode, UNKNOWN_KIND};
use async_trait::async_trait;
use serde_json::Value;
use std::path::Path;

pub const NOT_A_SIZE_FILE: &str = "Arquivo não é uma análise de tamanho do Flutter";
pub const MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;
pub const TOO_LARGE: &str = "Arquivo maior que 200 MiB.";

fn node(v: &Value) -> Option<SizeNode> {
    let name = v["n"].as_str()?.to_string();
    let children = v["children"].as_array().into_iter().flatten().filter_map(node).collect();
    Some(SizeNode::new(name, v["value"].as_u64(), children))
}

/// Root with `n`, optional `value`, `children` and `type`; other fields are ignored.
pub fn parse_size_analysis(file_name: &str, bytes: &[u8]) -> Result<SizeAnalysis, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| NOT_A_SIZE_FILE.to_string())?;
    let root = node(&v).ok_or(NOT_A_SIZE_FILE)?;
    let kind = v["type"].as_str().unwrap_or(UNKNOWN_KIND).to_string();
    Ok(SizeAnalysis { file_name: file_name.to_string(), kind, root })
}

pub struct LocalSizeFileReader;

#[async_trait]
impl SizeFileReader for LocalSizeFileReader {
    /// Checks the size before reading (CA-10); parses off the UI thread.
    async fn read(&self, path: &Path) -> Result<SizeAnalysis, String> {
        let len = tokio::fs::metadata(path).await.map_err(|e| e.to_string())?.len();
        if len > MAX_FILE_BYTES {
            return Err(TOO_LARGE.into());
        }
        let bytes = tokio::fs::read(path).await.map_err(|e| e.to_string())?;
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        tokio::task::spawn_blocking(move || parse_size_analysis(&name, &bytes)).await.map_err(|e| e.to_string())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_0013_ca_01_reads_children_and_sums_them() {
        let a = parse_size_analysis("f.json", br#"{"n":"root","children":[{"n":"a","value":10},{"n":"b","value":5}]}"#)
            .unwrap();
        assert_eq!(a.root.bytes, 15);
    }

    #[test]
    fn spec_0013_ca_04_root_without_n_is_refused() {
        assert_eq!(parse_size_analysis("f.json", br#"{"value":3}"#), Err(NOT_A_SIZE_FILE.into()));
        assert_eq!(parse_size_analysis("f.json", b"not json"), Err(NOT_A_SIZE_FILE.into()));
    }

    #[test]
    fn spec_0013_ca_08_kind_comes_from_type_or_is_unknown() {
        let apk = parse_size_analysis("f.json", br#"{"n":"r","type":"apk","precompiler-trace":{}}"#).unwrap();
        let none = parse_size_analysis("f.json", br#"{"n":"r"}"#).unwrap();
        assert_eq!((apk.kind.as_str(), none.kind.as_str()), ("apk", "desconhecido"));
    }
}
