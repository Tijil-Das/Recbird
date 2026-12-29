fn main() {
    let git_hash = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "nogit".to_string());

    println!("cargo:rustc-env=RECBIRD_BUILD_ID=0.1.0-{git_hash}");
    println!("cargo:rerun-if-changed=../.git/HEAD");
    tauri_build::build()
}
