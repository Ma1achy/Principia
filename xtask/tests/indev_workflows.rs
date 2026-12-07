//! The rules of the indev and Pages workflows, as properties of their files: hosted runners only, every action
//! pinned to a full commit SHA, triggers that never run a pull request's code, no secrets, no Docker, and write
//! permission only on the job that needs it. Each rule has a control: a fixture workflow that breaks it must fail.

use std::path::{Path, PathBuf};

use validation::negative_control;
use yaml_rust2::{Yaml, YamlLoader};

/// The workflows this file guards.
const GUARDED: [&str; 2] = ["indev.yml", "pages.yml"];
const HOSTED: [&str; 3] = ["macos-14", "ubuntu-24.04", "windows-2022"];
/// The one job that may hold each write permission.
const WRITERS: [(&str, &str); 3] = [
    ("contents", "release"),
    ("pages", "deploy"),
    ("id-token", "deploy"),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the workspace root")
        .to_path_buf()
}

fn guarded() -> Vec<(String, String)> {
    GUARDED
        .iter()
        .map(|n| {
            let p = root().join(".github/workflows").join(n);
            (
                n.to_string(),
                std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
            )
        })
        .collect()
}

/// Every `uses:` of `text` outside the repository is pinned to a full commit SHA.
fn check_pins(name: &str, text: &str) {
    for line in text.lines() {
        let line = line.trim_start().trim_start_matches("- ");
        if let Some(rest) = line.strip_prefix("uses:") {
            let action = rest
                .split('#')
                .next()
                .unwrap()
                .trim()
                .trim_matches(['"', '\'']);
            if action.starts_with("./") {
                continue;
            }
            let rev = action.rsplit_once('@').map(|(_, r)| r).unwrap_or("");
            assert!(
                rev.len() == 40 && rev.chars().all(|c| c.is_ascii_hexdigit()),
                "{name}: `{action}` is not pinned to a full commit SHA"
            );
        }
    }
}

/// The workflow or action refuses a checkout that holds a local-only file before it builds.
fn check_guard(name: &str, text: &str) {
    assert!(
        text.contains("scripts/indev/refuse_local_only.sh"),
        "{name}: does not run the local-only file guard"
    );
}

fn check(name: &str, text: &str) {
    let doc = YamlLoader::load_from_str(text).unwrap().remove(0);
    // `on:` is the string key `on` in YAML 1.2 and the boolean `true` in 1.1.
    let on = if doc["on"].is_badvalue() {
        doc.as_hash()
            .and_then(|h| h.get(&Yaml::Boolean(true)))
            .expect("no triggers")
    } else {
        &doc["on"]
    };
    let triggers: Vec<&str> = on
        .as_hash()
        .expect("triggers")
        .keys()
        .filter_map(Yaml::as_str)
        .collect();
    for t in &triggers {
        assert!(
            ["schedule", "workflow_dispatch", "push"].contains(t),
            "{name}: the trigger `{t}` can run a pull request's code"
        );
    }
    if triggers.contains(&"push") {
        let branches: Vec<&str> = on["push"]["branches"]
            .as_vec()
            .map(|v| v.iter().filter_map(Yaml::as_str).collect())
            .unwrap_or_default();
        assert_eq!(
            branches,
            ["main"],
            "{name}: a push trigger other than main alone"
        );
    }

    check_pins(name, text);
    assert!(
        !text.contains("self-hosted"),
        "{name}: names a self-hosted runner"
    );
    assert!(!text.contains("secrets."), "{name}: reads a secret");
    assert!(!text.contains("docker://"), "{name}: uses Docker");

    let top = &doc["permissions"];
    assert_eq!(
        top["contents"].as_str(),
        Some("read"),
        "{name}: the default token is not `contents: read`"
    );
    assert_eq!(
        top.as_hash().map(|h| h.len()),
        Some(1),
        "{name}: the default token holds more than `contents: read`"
    );
    for (job_name, job) in doc["jobs"].as_hash().expect("jobs") {
        let job_name = job_name.as_str().unwrap();
        let runner = job["runs-on"].as_str().unwrap_or("");
        assert!(
            HOSTED.contains(&runner),
            "{name}/{job_name}: runner `{runner}` is not hosted"
        );
        for key in ["container", "services"] {
            assert!(
                job[key].is_badvalue(),
                "{name}/{job_name}: uses Docker (`{key}`)"
            );
        }
        for (perm, value) in job["permissions"].as_hash().into_iter().flatten() {
            let (perm, value) = (perm.as_str().unwrap(), value.as_str().unwrap_or(""));
            if value == "write" {
                assert!(
                    WRITERS.contains(&(perm, job_name)),
                    "{name}/{job_name}: `{perm}: write` on a job other than the one that needs it"
                );
            }
        }
    }
}

#[test]
fn indev_and_pages_workflows_keep_the_security_rules() {
    for (name, text) in guarded() {
        check(&name, &text);
    }
    // The composite action the build jobs run holds the actions its steps use.
    let action = root().join(".github/actions/indev-build/action.yml");
    let action_text = std::fs::read_to_string(action).unwrap();
    check_pins("indev-build/action.yml", &action_text);
    // A checkout holding a local-only file fails before anything is built.
    check_guard("indev-build/action.yml", &action_text);
    check_guard("indev.yml", &guarded()[0].1);
    // The rules accept a well-formed workflow, so a control's failure is the broken rule's.
    check(
        "good.yml",
        include_str!("fixtures/indev_workflows/good.yml"),
    );
}

macro_rules! control {
    ($module:ident, $fixture:literal, $expected:literal, $why:literal) => {
        mod $module {
            use super::*;
            negative_control!(
                indev_and_pages_workflows_keep_the_security_rules,
                $why,
                expected = $expected,
                check(
                    $fixture,
                    include_str!(concat!("fixtures/indev_workflows/", $fixture))
                )
            );
        }
    };
}

control!(
    unpinned,
    "unpinned.yml",
    "is not pinned to a full commit SHA",
    "an action pinned to a tag"
);
control!(
    self_hosted,
    "self_hosted.yml",
    "names a self-hosted runner",
    "a self-hosted runner"
);
control!(
    pull_request_target,
    "pull_request_target.yml",
    "can run a pull request's code",
    "a pull_request_target trigger"
);
control!(
    pull_request,
    "pull_request.yml",
    "can run a pull request's code",
    "a pull_request trigger"
);
control!(
    push_any_branch,
    "push_any_branch.yml",
    "a push trigger other than main alone",
    "a push trigger on every branch"
);
control!(
    write_by_default,
    "write_by_default.yml",
    "the default token is not `contents: read`",
    "write access by default"
);
control!(
    write_in_build_job,
    "write_in_build_job.yml",
    "on a job other than the one that needs it",
    "contents write on a build job"
);
control!(
    pages_in_build_job,
    "pages_in_build_job.yml",
    "on a job other than the one that needs it",
    "Pages write on a build job"
);
control!(secret, "secret.yml", "reads a secret", "a secret read");
control!(docker, "docker.yml", "uses Docker", "a container job");

mod guard {
    use super::*;
    negative_control!(
        indev_and_pages_workflows_keep_the_security_rules,
        "a workflow that never runs the local-only file guard",
        expected = "does not run the local-only file guard",
        check_guard(
            "good.yml",
            include_str!("fixtures/indev_workflows/good.yml")
        )
    );
}

#[cfg(unix)]
mod archive_layout {
    //! The release archive holds every variant's module beside the binary, where the app looks for them
    //! (`engine::variants::find_modules`): built by `scripts/indev/package.sh` from what `cargo xtask ship-modules` copied.

    use std::path::Path;
    use std::process::Command;

    use super::*;

    fn run(command: &mut Command) -> String {
        let out = command.output().expect("spawns");
        assert!(
            out.status.success(),
            "{command:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Writes a stand-in for each file of `engine::variants::shipped_files` under `dir`, except `without`.
    fn write_built(dir: &Path, without: Option<&str>) {
        for f in engine::variants::shipped_files() {
            if Some(f.as_str()) == without {
                continue;
            }
            let path = dir.join(&f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("// {f}\n")).unwrap();
        }
    }

    /// Ships and packs the fake kernel build and panics unless the unpacked archive holds every module: the files
    /// of `built` lacking `without` are shipped, and `drop` is removed from the shipped folder before packing.
    fn check_archive(tag: &str, without: Option<&str>, drop: Option<&str>) {
        let work = validation::scratch_path!(format!("archive-{tag}"));
        let _ = std::fs::remove_dir_all(&work);
        let (built, shipped, out) = (
            work.join("target/spirv"),
            work.join("shipped"),
            work.join("out"),
        );
        write_built(&built, without);
        std::fs::create_dir_all(work.join("target/release")).unwrap();
        for exe in ["gui", "prin"] {
            std::fs::write(work.join("target/release").join(exe), "").unwrap();
        }
        std::fs::write(work.join("notices"), "").unwrap();
        engine_ship(&built, &shipped);
        if let Some(f) = drop {
            std::fs::remove_file(shipped.join(f)).unwrap();
        }
        let archive = run(Command::new("bash")
            .arg(root().join("scripts/indev/package.sh"))
            .args(["linux-x86_64", "", "tar.gz", "t", "sha", "20260101", "o/r"])
            .arg(work.join("notices"))
            .arg(&out)
            .arg(&shipped)
            .current_dir(&work));
        let unpacked = work.join("unpacked");
        std::fs::create_dir_all(&unpacked).unwrap();
        run(Command::new("tar")
            .arg("-xzf")
            .arg(archive.trim())
            .arg("-C")
            .arg(&unpacked));
        let top = unpacked.join("principia-t-linux-x86_64");
        let missing: Vec<String> = engine::variants::shipped_files()
            .into_iter()
            .filter(|f| !top.join("spirv").join(f).is_file())
            .collect();
        let _ = std::fs::remove_dir_all(&work);
        assert!(
            missing.is_empty(),
            "{} modules are missing from the archive: {}",
            missing.len(),
            missing.join(", ")
        );
    }

    fn engine_ship(from: &Path, to: &Path) {
        xtask::ship_modules::ship(from, to).unwrap_or_else(|e| panic!("{e}"));
    }

    fn last_file() -> String {
        engine::variants::shipped_files().pop().expect("a module")
    }

    #[test]
    fn the_release_archive_holds_every_variant_module() {
        assert_ne!(
            last_file(),
            "survey.wgsl",
            "the variants are more than the default's"
        );
        check_archive("good", None, None);
    }

    mod lost_in_packing {
        use super::*;
        negative_control!(
            the_release_archive_holds_every_variant_module,
            "an archive packed from a folder that lost one module",
            expected = "modules are missing from the archive",
            check_archive("lost", None, Some(&last_file()))
        );
    }

    mod unbuilt {
        use super::*;
        negative_control!(
            the_release_archive_holds_every_variant_module,
            "a kernel build that wrote all but one module",
            expected = "modules are missing under",
            check_archive("unbuilt", Some(&last_file()), None)
        );
    }
}

mod pages_modules {
    //! The Pages site holds one WGSL a variant under `spirv/`, and its page and loader name none, so none is fetched until
    //! a variant is selected (the browser smoke test holds the page to it: `web/skeleton/runner/smoke.mjs`).

    use super::*;

    /// Ships a fake kernel build, less `without`, into a fresh site and panics unless it holds each variant's module.
    fn check_site(tag: &str, without: Option<&str>) {
        let work = validation::scratch_path!(format!("site-{tag}"));
        let _ = std::fs::remove_dir_all(&work);
        let built = work.join("target/spirv");
        for f in engine::variants::shipped_files() {
            if Some(f.as_str()) == without {
                continue;
            }
            let path = built.join(&f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let site = work.join("site");
        let shipped = xtask::web_skeleton::ship_modules(&built, &site);
        let missing: Vec<String> = engine::variants::SurveyVariant::all()
            .into_iter()
            .map(|v| v.wgsl_path())
            .filter(|f| !site.join("spirv").join(f).is_file())
            .collect();
        let _ = std::fs::remove_dir_all(&work);
        shipped.unwrap_or_else(|e| panic!("{e}"));
        assert!(missing.is_empty(), "the site lacks {}", missing.join(", "));
    }

    /// Panics where the page's own files name a module: a page that names one is one that fetches it.
    fn check_page_names_none(files: &[(&str, String)]) {
        for (name, text) in files {
            assert!(
                !text.contains("spirv/"),
                "{name} names a GPU module, so loads it before it is selected"
            );
        }
    }

    fn page_files() -> Vec<(&'static str, String)> {
        ["index.html", "loader.js", "loading.js", "worker.js"]
            .into_iter()
            .map(|f| {
                (
                    f,
                    std::fs::read_to_string(root().join("web/skeleton").join(f)).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn pages_ships_one_module_a_variant_and_the_page_fetches_none_at_load() {
        check_site("good", None);
        check_page_names_none(&page_files());
        let pages = std::fs::read_to_string(root().join(".github/workflows/pages.yml")).unwrap();
        assert!(
            pages.contains("./.github/actions/build-kernel"),
            "pages.yml builds no kernel"
        );
        assert!(
            pages.contains("--control-prefetch"),
            "pages.yml does not run the smoke test's prefetch control"
        );
    }

    mod unshipped {
        use super::*;
        negative_control!(
            pages_ships_one_module_a_variant_and_the_page_fetches_none_at_load,
            "a site shipped from a kernel build that wrote all but one module",
            expected = "modules are missing under",
            check_site("lost", engine::variants::shipped_files().pop().as_deref())
        );
    }

    mod prefetching {
        use super::*;
        negative_control!(
            pages_ships_one_module_a_variant_and_the_page_fetches_none_at_load,
            "a loader that names the default module",
            expected = "loads it before it is selected",
            check_page_names_none(&[("loader.js", "fetch('spirv/survey.wgsl')".to_owned())])
        );
    }
}
