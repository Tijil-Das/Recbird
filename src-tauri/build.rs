fn main() {
    let build_ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    println!("cargo:rustc-env=RECBIRD_BUILD_ID=0.1.0-b{build_ts}");
    tauri_build::build()
}
