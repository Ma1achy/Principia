//! lavapipe's compiled shaders, kept from one CI run to the next (`.github/actions/mesa-shaders`). A folder is found
//! again by the job, Mesa's version and the CPU, and kept anew only when it holds other shaders. `ci.yml` restores it
//! before each job's tests and keeps it from main alone, whatever the tests did, and the nightly run restores nothing,
//! so every shader is compiled from nothing once a day.

use std::fs;
use std::path::Path;
use std::process::Command;

use validation::negative_control;
use validation::spawn::Spawn;
use yaml_rust2::{Yaml, YamlLoader};

const CI: &str = include_str!("../../.github/workflows/ci.yml");
const ACTION: &str = include_str!("../../.github/actions/mesa-shaders/action.yml");
const SCRIPT: &str = include_str!("../../.github/actions/mesa-shaders/mesa_shaders.sh");

fn parse(text: &str) -> Yaml {
    YamlLoader::load_from_str(text)
        .expect("the YAML parses")
        .remove(0)
}

/// Runs `script` for the job `name` on the folder `dir/shaders` and a CPU of `cpu`, its model and flags: its outputs.
fn keys(script: &str, dir: &Path, name: &str, cpu: (u8, &str)) -> [String; 3] {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("a folder");
    let dpkg = bin.join("dpkg-query");
    fs::write(&dpkg, "#!/bin/sh\nprintf 25.2.8-0ubuntu1\n").expect("dpkg-query");
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&dpkg, fs::Permissions::from_mode(0o755)).expect("chmod");
    let cpuinfo = dir.join("cpuinfo");
    fs::write(
        &cpuinfo,
        format!(
            "processor : 0\ncpu family : 6\nmodel : {}\nflags : {}\n",
            cpu.0, cpu.1
        ),
    )
    .expect("cpuinfo");
    let file = dir.join("mesa_shaders.sh");
    fs::write(&file, script).expect("the script");
    let path = std::env::var("PATH").expect("PATH");
    let out = Command::new("bash")
        .arg(&file)
        .env("PATH", format!("{}:{path}", bin.display()))
        .env("NAME", name)
        .env("CPUINFO", &cpuinfo)
        .env("MESA_SHADERS_DIR", dir.join("shaders"))
        .timed_output()
        .expect("run the script");
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).expect("text");
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .unwrap_or_else(|| panic!("no {key} in {text}"))
            .to_owned()
    };
    ["prefix=", "key=", "empty="].map(value)
}

fn check_keys(case: &str, script: &str) {
    let dir = validation::kept_path!(format!("ci_mesa_shaders_{case}"));
    let _ = fs::remove_dir_all(&dir);
    let shaders = dir.join("shaders/ab");
    fs::create_dir_all(&shaders).expect("a folder");
    let [.., empty] = keys(script, &dir, "gpu a, b", (1, "avx2"));
    assert_eq!(empty, "true", "a folder of no shader");
    fs::write(shaders.join("01"), "x").expect("a shader");
    let [prefix, key, empty] = keys(script, &dir, "gpu a, b", (1, "avx2"));
    assert_eq!(empty, "false", "a folder of a shader");
    assert!(key.starts_with(&prefix), "{key} is not under {prefix}");
    assert!(!key.contains([',', ' ']), "a cache key can't be `{key}`");
    fs::write(shaders.join("02.tmp"), "x").expect("a file half written");
    assert_eq!(
        keys(script, &dir, "gpu a, b", (1, "avx2")),
        [prefix.clone(), key.clone(), empty],
        "the same shaders under another key"
    );
    fs::write(shaders.join("02"), "x").expect("a shader");
    let [same, more, _] = keys(script, &dir, "gpu a, b", (1, "avx2"));
    assert_eq!(same, prefix, "a shader moved the prefix");
    assert_ne!(more, key, "a new shader is never kept");
    assert_ne!(
        keys(script, &dir, "gpu a, b", (1, "avx512f"))[0],
        prefix,
        "another CPU's shaders are restored"
    );
    assert_ne!(
        keys(script, &dir, "gpu a, b", (2, "avx2"))[0],
        prefix,
        "another CPU model's shaders are restored, whose code may not run here"
    );
    assert_ne!(
        keys(script, &dir, "gpu a, c", (1, "avx2"))[0],
        prefix,
        "another job's shaders are restored"
    );
}

#[test]
fn mesa_shaders_are_keyed_on_what_they_are() {
    check_keys("held", SCRIPT);
}

/// `text` with `from` replaced by `to`; the edit must apply.
#[cfg(feature = "controls")]
fn edited(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "the control's edit doesn't apply");
    text.replacen(from, to, 1)
}

negative_control!(
    mesa_shaders_are_keyed_on_what_they_are,
    "a key without the folder's shaders",
    expected = "a new shader is never kept",
    check_keys(
        "ctl_names",
        &edited(SCRIPT, r#"hash <<<"$shaders""#, "hash <<<none")
    )
);

#[cfg(feature = "controls")]
mod no_cpu {
    use super::*;
    negative_control!(
        mesa_shaders_are_keyed_on_what_they_are,
        "a prefix without the CPU",
        expected = "another CPU's shaders are restored",
        check_keys("ctl_cpu", &edited(SCRIPT, "-$mesa-$cpu-", "-$mesa-"))
    );
}

#[cfg(feature = "controls")]
mod no_model {
    use super::*;
    negative_control!(
        mesa_shaders_are_keyed_on_what_they_are,
        "a prefix with the CPU's flags and not its model",
        expected = "another CPU model's shaders are restored",
        check_keys(
            "ctl_model",
            &edited(SCRIPT, "|model|model name|stepping|", "|")
        )
    );
}

/// The job's steps: each `mesa-shaders` step's place, name and whether it keeps, and the places of its test runs.
fn check_wired(ci: &str, action: &str) {
    let ci = parse(ci);
    for (job, runs) in [
        ("test-shard", &["cargo nextest run"][..]),
        (
            "gpu-shard",
            &[
                "cargo nextest run",
                "cargo xtask controls",
                "cargo xtask golden",
            ][..],
        ),
    ] {
        let steps = ci["jobs"][job]["steps"].as_vec().expect("steps");
        let tests: Vec<usize> = (0..steps.len())
            .filter(|&i| {
                steps[i]["run"]
                    .as_str()
                    .is_some_and(|r| runs.iter().any(|c| r.contains(c)))
            })
            .collect();
        assert_eq!(tests.len(), runs.len(), "{job}'s test steps");
        let uses: Vec<usize> = (0..steps.len())
            .filter(|&i| steps[i]["uses"].as_str() == Some("./.github/actions/mesa-shaders"))
            .collect();
        let [restore, keep] = uses[..] else {
            panic!("{job} doesn't restore and keep the shaders once each");
        };
        assert!(
            restore < tests[0] && keep > tests[tests.len() - 1],
            "{job}'s tests aren't between the restore and the keep"
        );
        assert!(
            steps[restore]["with"]["save"].is_badvalue(),
            "{job}'s first use keeps"
        );
        assert_eq!(steps[keep]["with"]["save"].as_str(), Some("true"));
        assert_eq!(
            steps[restore]["with"]["name"], steps[keep]["with"]["name"],
            "{job} restores another job's shaders"
        );
        assert_eq!(
            steps[keep]["if"].as_str(),
            Some("${{ !cancelled() && github.ref == 'refs/heads/main' }}"),
            "when {job} keeps its shaders"
        );
    }
    let action = parse(action);
    let when = |uses: &str| -> String {
        action["runs"]["steps"]
            .as_vec()
            .expect("the action's steps")
            .iter()
            .find(|s| s["uses"].as_str().is_some_and(|u| u.starts_with(uses)))
            .and_then(|s| s["if"].as_str())
            .unwrap_or_else(|| panic!("no {uses} step with a condition"))
            .to_owned()
    };
    assert_eq!(
        when("actions/cache/restore@"),
        "inputs.save != 'true' && github.event_name != 'schedule'",
        "when shaders are restored: never nightly"
    );
    assert_eq!(
        when("actions/cache/save@"),
        "inputs.save == 'true' && github.ref == 'refs/heads/main' && steps.keys.outputs.empty == 'false'",
        "when shaders are kept: from main alone, and never an empty folder"
    );
}

#[test]
fn mesa_shaders_are_restored_before_the_tests_and_kept_from_main() {
    check_wired(CI, ACTION);
}

negative_control!(
    mesa_shaders_are_restored_before_the_tests_and_kept_from_main,
    "a nightly run that restores the shaders, so none is ever compiled from nothing",
    expected = "never nightly",
    check_wired(
        CI,
        &edited(ACTION, " && github.event_name != 'schedule'", "")
    )
);

#[cfg(feature = "controls")]
mod kept_from_a_pull_request {
    use super::*;
    negative_control!(
        mesa_shaders_are_restored_before_the_tests_and_kept_from_main,
        "a pull request that keeps shaders",
        expected = "from main alone",
        check_wired(
            CI,
            &edited(ACTION, " && github.ref == 'refs/heads/main'", "")
        )
    );
}

#[cfg(feature = "controls")]
mod empty_kept {
    use super::*;
    negative_control!(
        mesa_shaders_are_restored_before_the_tests_and_kept_from_main,
        "an empty folder kept, which every later restore would find first",
        expected = "never an empty folder",
        check_wired(
            CI,
            &edited(ACTION, " && steps.keys.outputs.empty == 'false'", "")
        )
    );
}
