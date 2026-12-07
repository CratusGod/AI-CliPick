use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs/heads/main");

    let sha = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    let short = if sha.len() >= 7 && sha != "unknown" {
        sha[..7].to_string()
    } else {
        sha.clone()
    };

    println!("cargo:rustc-env=AI_CLIPICK_GIT_SHA={sha}");
    println!("cargo:rustc-env=AI_CLIPICK_GIT_SHORT={short}");
}
