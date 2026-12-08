//! `cargo xtask web-skeleton`: builds the web build's site into one directory, what
//! `.github/workflows/pages.yml` deploys as the Pages site's root.
//! The gui crate is built as a cdylib for `wasm32-unknown-unknown` with its `web` feature, through `cargo rustc`, so its native build stays as it is; `wasm-bindgen`, at the version pinned here,
//! which must be the `wasm-bindgen` crate's in `Cargo.lock`, generates the bindings; and `web/skeleton`'s files are copied
//! beside them.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The `wasm-bindgen` CLI's version: the crate's in `Cargo.lock`, which it must match exactly (`gui`'s manifest pins the
/// crate; `plan/HUMAN_SETUP.md` §6 and pages.yml install the CLI at it).
pub const WASM_BINDGEN_VERSION: &str = "0.2.129";

/// The files of `web/skeleton` the site is made of. The runner stays out: it drives the site.
pub const SITE_FILES: [&str; 6] = [
    "index.html",
    "coi-serviceworker.js",
    "loader.js",
    "loading.js",
    "worker.js",
    "probe-worker.js",
];

/// The brand's files the page uses, as (directory under `brand/`, file): the animated mark in both themes, the animated
/// favicon, and the static icons, manifest and touch icon of `brand/icons/web/head-snippet.html`.
pub const BRAND_FILES: [(&str, &str); 15] = [
    ("code/web", "principia-icon-light.js"),
    ("code/web", "principia-icon-dark.js"),
    ("code/web", "favicon-animated.js"),
    ("icons/web", "favicon.ico"),
    ("icons/web", "favicon-dark.ico"),
    ("icons/web", "favicon-32.png"),
    ("icons/web", "favicon-dark-32.png"),
    ("icons/web", "apple-touch-icon-dark.png"),
    ("icons/web", "apple-touch-icon.png"),
    ("icons/web", "icon-192.png"),
    ("icons/web", "icon-512.png"),
    ("icons/web", "icon-maskable-512.png"),
    ("icons/web", "icon-dark-192.png"),
    ("icons/web", "icon-dark-512.png"),
    ("icons/web", "site.webmanifest"),
];

/// The file holding the module's size in bytes, which the loading bar's total is read from: the bytes a streamed
/// download delivers are the decoded ones, and a host that compresses reports the encoded size as the length.
pub const WASM_SIZE_FILE: &str = "gui_bg.wasm.size";

/// The wasm target.
pub const TARGET: &str = "wasm32-unknown-unknown";

fn root() -> PathBuf {
    crate::workspace_manifest()
        .parent()
        .expect("the workspace manifest has a directory")
        .to_owned()
}

/// Where the site goes by default.
pub fn default_out() -> PathBuf {
    root().join("target/web-skeleton")
}

/// The version `--version`'s `output` names, if it is `wasm-bindgen <version>`.
pub fn cli_version(output: &str) -> Option<&str> {
    output
        .trim()
        .strip_prefix("wasm-bindgen ")?
        .split(' ')
        .next()
}

/// The version the `wasm-bindgen` package has in the lock file's `text`.
pub fn locked_version(text: &str) -> Option<&str> {
    let (_, after) = text.split_once("name = \"wasm-bindgen\"\nversion = \"")?;
    after.split('"').next()
}

/// Refuses a CLI whose `--version` `output` is not [`WASM_BINDGEN_VERSION`]: its output would not match the crate.
pub fn check_cli(output: &str) -> Result<(), String> {
    match cli_version(output) {
        Some(WASM_BINDGEN_VERSION) => Ok(()),
        _ => Err(format!(
            "wasm-bindgen reports {:?}, not {WASM_BINDGEN_VERSION}; run `cargo install wasm-bindgen-cli --version \
             {WASM_BINDGEN_VERSION} --locked` (plan/HUMAN_SETUP.md §6)",
            output.trim()
        )),
    }
}

/// Runs `command`, failing with its name.
pub fn run(command: &mut Command) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|e| format!("{:?}: {e}", command.get_program()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{:?} failed: {status}", command.get_program()))
    }
}

/// The target directory cargo builds in, given `CARGO_TARGET_DIR`'s value.
pub fn target_dir(root: &Path, from_env: Option<std::ffi::OsString>) -> PathBuf {
    from_env.map_or_else(|| root.join("target"), PathBuf::from)
}

/// Copies each variant's WGSL from `from` (`target/spirv`, which `cargo xtask build-kernel` wrote) to the site's
/// `spirv` folder: one file a variant, which the page fetches only when that variant is selected.
pub fn ship_modules(from: &Path, out: &Path) -> Result<(), String> {
    crate::ship_modules::ship(from, &out.join(engine::variants::SHIPPED_DIR)).map(drop)
}

/// Builds the site into `out`, with `cli`, the `wasm-bindgen` executable.
pub fn build(cli: &str, out: &Path) -> Result<(), String> {
    let root = root();
    let version = Command::new(cli).arg("--version").output().map_err(|e| {
        format!(
            "{cli}: {e}; run `cargo install wasm-bindgen-cli --version \
                 {WASM_BINDGEN_VERSION} --locked` (plan/HUMAN_SETUP.md §6)"
        )
    })?;
    check_cli(&String::from_utf8_lossy(&version.stdout))?;
    run(Command::new(env!("CARGO"))
        .current_dir(&root)
        .args(["rustc", "-p", "gui", "--lib", "--release", "--locked"])
        .args(["--target", TARGET, "--features", "web"])
        .args(["--crate-type", "cdylib"]))?;
    let wasm = target_dir(&root, std::env::var_os("CARGO_TARGET_DIR"))
        .join(TARGET)
        .join("release/gui.wasm");
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    run(Command::new(cli)
        .arg(&wasm)
        .args(["--target", "web", "--no-typescript", "--out-dir"])
        .arg(out))?;
    for file in SITE_FILES {
        std::fs::copy(root.join("web/skeleton").join(file), out.join(file))
            .map_err(|e| format!("{file}: {e}"))?;
    }
    for (dir, file) in BRAND_FILES {
        std::fs::copy(root.join("brand").join(dir).join(file), out.join(file))
            .map_err(|e| format!("{file}: {e}"))?;
    }
    ship_modules(
        &target_dir(&root, std::env::var_os("CARGO_TARGET_DIR")).join("spirv"),
        out,
    )?;
    let wasm_bytes = std::fs::metadata(out.join("gui_bg.wasm"))
        .map_err(|e| format!("gui_bg.wasm: {e}"))?
        .len();
    std::fs::write(out.join(WASM_SIZE_FILE), wasm_bytes.to_string())
        .map_err(|e| format!("{WASM_SIZE_FILE}: {e}"))?;
    println!("the site is in {}", out.display());
    Ok(())
}
