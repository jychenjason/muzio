#![allow(dead_code)] // each test binary uses a subset
// Builds the Design Database of a golden design once per test binary.
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

pub fn golden_db(design: &str) -> PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            let dir = repo().join("golden").join(design);
            let out = std::env::temp_dir().join(format!("vl-golden-{design}-{}.db", std::process::id()));
            let st = Command::new(repo().join("build/indexer/vl-index"))
                .current_dir(&dir)
                .args(["-f", "run.f", "--top", "tb_top", "-o"])
                .arg(&out)
                .status()
                .expect("build/indexer/vl-index missing: run cmake --build build/indexer");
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
