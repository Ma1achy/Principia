//! The image embedding's golden round trip, which `cargo xtask golden embed-roundtrip` runs: xtask reaches `validation`
//! only as a dev-dependency (systems_architecture §7.1), so it runs this binary rather than linking the round trip.
//!
//! `golden_embed_roundtrip --root <workspace>`.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["--root", root] => validation::embed_roundtrip::golden(Path::new(root)),
        _ => Err("usage: golden_embed_roundtrip --root <workspace>".to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("golden embed-roundtrip: {message}");
            ExitCode::FAILURE
        }
    }
}
