//! Build script for ClipFloat: embeds git commit SHA and optional compiled `clipfloat-trigger` binary
//! for true single-file standalone releases (`ClipFloat-linux-x86_64`).

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=CLIPFLOAT_GIT_SHA");
    println!("cargo:rerun-if-env-changed=CLIPFLOAT_EMBED_TRIGGER");

    // 1. Embed git commit SHA so standalone single-file downloads write exact .version.json metadata
    let sha = env::var("CLIPFLOAT_GIT_SHA")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();
    println!("cargo:rustc-env=CLIPFLOAT_GIT_SHA={sha}");

    // 2. Optionally embed pre-built `clipfloat-trigger` (<1 ms socket trigger) inside `clipfloat`
    if let Ok(trig_path) = env::var("CLIPFLOAT_EMBED_TRIGGER") {
        let src = PathBuf::from(trig_path.trim());
        if src.is_file() {
            println!("cargo:rerun-if-changed={}", src.display());
            let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
            let dst = out_dir.join("embedded_trigger.bin");
            fs::copy(&src, &dst).expect("failed to stage embedded clipfloat-trigger");
            println!("cargo:rustc-cfg=clipfloat_has_embedded_trigger");
        }
    }
}
