//! SPEC-0013: análise de tamanho, ponta a ponta sobre arquivos locais reais.
use flask::contexts::app_size::application::{AppSizeService, Slot};
use flask::contexts::app_size::domain::DiffStatus;
use flask::contexts::app_size::infrastructure::{LocalSizeFileReader, NOT_A_SIZE_FILE, TOO_LARGE};
use std::path::PathBuf;
use std::sync::Arc;

fn temp(name: &str, body: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("flask-app-size-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    path
}

#[tokio::test]
async fn spec_0013_ca_04_a_file_without_n_fails_to_open_with_the_refusal_message() {
    let svc = AppSizeService::new(Arc::new(LocalSizeFileReader));
    svc.open(Slot::Single, temp("bad.json", br#"{"value": 1}"#)).await;
    let v = svc.view();
    assert_eq!((v.failure.as_deref(), v.single.is_none()), (Some(NOT_A_SIZE_FILE), true));
}

#[tokio::test]
async fn spec_0013_ca_10_a_201_mib_file_is_refused_without_being_read() {
    let path = temp("big.json", b"");
    std::fs::File::options().write(true).open(&path).unwrap().set_len(201 * 1024 * 1024).unwrap(); // sparse
    let svc = AppSizeService::new(Arc::new(LocalSizeFileReader));
    let start = std::time::Instant::now();
    svc.open(Slot::Single, path.clone()).await;
    assert_eq!(svc.view().failure.as_deref(), Some(TOO_LARGE));
    assert!(start.elapsed().as_millis() < 200, "the file was read: {:?}", start.elapsed());
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn spec_0013_ca_05_comparing_two_files_diffs_them() {
    let svc = AppSizeService::new(Arc::new(LocalSizeFileReader));
    svc.open(Slot::Old, temp("old.json", br#"{"n":"root","type":"apk","children":[{"n":"a","value":10}]}"#)).await;
    assert!(svc.view().diff.is_none());
    svc.open(Slot::New, temp("new.json", br#"{"n":"root","type":"apk","children":[{"n":"a","value":12}]}"#)).await;
    let d = svc.view().diff.expect("diff");
    assert_eq!((d.children[0].delta, d.children[0].status), (2, DiffStatus::Grown));
    svc.close(Slot::Old);
    assert!(svc.view().diff.is_none() && svc.view().old.is_none());
}
