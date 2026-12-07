//! `cargo xtask ship-modules --from <dir> --to <dir>`: the GPU modules a release ships, copied from where
//! `cargo xtask build-kernel` wrote them (`target/spirv`) to the folder a release archive or the Pages site holds them
//! in. What is copied is `engine::variants::shipped_files`, the one list the app's finder and the layout tests read; a
//! module the kernel build did not write is an error naming every one, never a shorter archive.

use std::path::Path;

/// Copies each shipped module of `from` to the same relative path under `to`; the files copied, relative.
pub fn ship(from: &Path, to: &Path) -> Result<Vec<String>, String> {
    let files = engine::variants::shipped_files();
    let missing: Vec<&str> = files
        .iter()
        .map(String::as_str)
        .filter(|f| !from.join(f).is_file())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "ship-modules: {} of {} modules are missing under {}: {}; run `cargo xtask build-kernel` first",
            missing.len(),
            files.len(),
            from.display(),
            missing.join(", ")
        ));
    }
    for f in &files {
        let target = to.join(f);
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::copy(from.join(f), &target)
            .map_err(|e| format!("copying {f} to {}: {e}", target.display()))?;
    }
    Ok(files)
}

/// `ship-modules --from <dir> --to <dir>`, printing the files shipped.
pub fn cli(args: &[&str]) -> Result<(), String> {
    match args {
        ["--from", from, "--to", to] => {
            let files = ship(Path::new(from), Path::new(to))?;
            println!("shipped {} modules to {to}", files.len());
            Ok(())
        }
        _ => Err("usage: cargo xtask ship-modules --from <dir> --to <dir>".to_owned()),
    }
}
