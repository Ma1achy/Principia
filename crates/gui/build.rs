//! Stamps the build's provenance into the app for its About window: the commit `git rev-parse HEAD` names (`unknown`
//! outside a git checkout) and the indev tag, which only the indev workflow sets (`PRIN_BUILD_TAG`; empty otherwise).
//! The names are `prin`'s, so both programs of one build carry the same stamp.

use std::env;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8(out.stdout).ok()?.trim().to_owned())
}

fn main() {
    let commit = git(&["rev-parse", "HEAD"]).unwrap_or_else(|| "unknown".to_owned());
    // HEAD moving (a commit, a checkout) is logged in the worktree's own git dir; rebuild when it moves.
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        println!("cargo:rerun-if-changed={dir}/HEAD");
        println!("cargo:rerun-if-changed={dir}/logs/HEAD");
    }
    let tag = env::var("PRIN_BUILD_TAG").unwrap_or_default();
    println!("cargo:rerun-if-env-changed=PRIN_BUILD_TAG");
    println!("cargo:rustc-env=PRIN_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=PRIN_BUILD_TAG={tag}");
    println!("cargo:rerun-if-changed=build.rs");
}
