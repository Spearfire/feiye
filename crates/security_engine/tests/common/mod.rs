use document_engine::WorkingDoc;
use std::path::PathBuf;

pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures").join(name)).unwrap()
}
#[allow(dead_code)]
pub fn open(name: &str) -> WorkingDoc {
    WorkingDoc::open(fixture(name), None).unwrap()
}
pub fn dump(name: &str, bytes: &[u8]) {
    if let Ok(dir) = std::env::var("KEEP_OUTPUT") {
        std::fs::write(PathBuf::from(dir).join(name), bytes).unwrap();
    }
}
