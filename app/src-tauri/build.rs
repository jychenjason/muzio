use std::process::Command;

fn main() {
    // The frontend is embedded at compile time: rebuild when it changes.
    println!("cargo:rerun-if-changed=../ui");
    // What About shows of the build: made again when the code or the commit changes.
    for p in ["src", "build.rs", "../../crates/muzio-core/src", "../../.git/HEAD", "../../.git/refs/heads", "../../.git/index"] {
        println!("cargo:rerun-if-changed={p}");
    }
    println!("cargo:rustc-env=MUZIO_BUILD_TIME={}", utc_now());
    println!("cargo:rustc-env=MUZIO_COMMIT={}", commit());
    println!("cargo:rustc-env=MUZIO_SLANG={}", slang_tag());
    tauri_build::build()
}

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The commit built, `+` when the working tree had changes; `unknown` outside a git checkout.
fn commit() -> String {
    let Some(id) = git(&["rev-parse", "--short=9", "HEAD"]) else { return "unknown".into() };
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    if dirty { format!("{id}+") } else { id }
}

/// The slang release the indexer is built with (its `GIT_TAG` in indexer/CMakeLists.txt).
fn slang_tag() -> String {
    std::fs::read_to_string("../../indexer/CMakeLists.txt")
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.trim().strip_prefix("GIT_TAG").map(|t| t.trim().to_string())))
        .unwrap_or_else(|| "unknown".into())
}

/// Now, as `YYYY-MM-DD HH:MM UTC`.
fn utc_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Days since 1970-01-01 to a civil date (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rem / 3600, rem % 3600 / 60)
}
