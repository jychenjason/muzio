#![allow(dead_code)] // each test binary uses a subset
// Builds the Design Database of a golden design once per test binary.
use std::path::PathBuf;
use std::process::Command;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

pub fn golden_db(design: &str) -> PathBuf {
    golden_db_top(design, "tb_top")
}

/// Indexes `golden/<design>` once per test binary.
pub fn golden_db_top(design: &str, top: &str) -> PathBuf {
    static BUILT: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();
    let mut built = BUILT.get_or_init(Default::default).lock().unwrap();
    built
        .entry(design.to_string())
        .or_insert_with(|| {
            let dir = repo().join("golden").join(design);
            let out = std::env::temp_dir().join(format!("muzio-golden-{design}-{}.db", std::process::id()));
            let st = Command::new(repo().join("build/indexer/muzio-index"))
                .current_dir(&dir)
                .args(["-f", "run.f", "--top", top, "-o"])
                .arg(&out)
                .status()
                .expect("build/indexer/muzio-index missing: run cmake --build build/indexer");
            assert!(st.success());
            out
        })
        .clone()
}

pub fn golden_wave(design: &str, ext: &str) -> PathBuf {
    let p = repo().join("golden").join(design).join(format!("sim.{ext}"));
    assert!(p.exists(), "{} missing: run golden/{design}/sim.sh", p.display());
    p
}
