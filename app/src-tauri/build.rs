fn main() {
    // The frontend is embedded at compile time: rebuild when it changes.
    println!("cargo:rerun-if-changed=../ui");
    tauri_build::build()
}
