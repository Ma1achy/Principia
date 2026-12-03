//! The Windows runner's security rules, as properties of the workflow files: a self-hosted job runs only in a
//! workflow triggered by push to main, schedule or workflow_dispatch; every self-hosted job is guarded on the
//! repository and the actor; such a workflow's token is `contents: read` and writes nothing; it reads no secrets; and
//! every action from outside the repository is pinned to a full commit SHA; no workflow but win-gpu.yml, win-retry.yml and
//! runner-proof.yml names the self-hosted runner, and none of those uses Docker. Each check has a control that edits a
//! workflow to break it.

use std::path::{Path, PathBuf};

use validation::negative_control;
use yaml_rust2::{Yaml, YamlLoader};

const REPO_GUARD: &str = "github.repository == 'Ma1achy/Principia'";
const ACTOR_GUARD: &str = "github.actor == 'Ma1achy'";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the workspace root")
        .to_path_buf()
}

/// Every workflow as (file name, text).
fn workflows() -> Vec<(String, String)> {
    let dir = root().join(".github/workflows");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "yml" || x == "yaml"))
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            (p.file_name().unwrap().to_string_lossy().into_owned(), text)
        })
        .collect();
    out.sort();
    assert!(
        out.iter().any(|(n, _)| n == "win-gpu.yml"),
        "win-gpu.yml wasn't read, so there is no self-hosted job to check"
    );
    out
}

/// The workflows with `name` edited, `from` replaced by `to`; the edit must apply.
#[cfg(feature = "controls")]
fn edited(name: &str, from: &str, to: &str) -> Vec<(String, String)> {
    let mut all = workflows();
    let w = all
        .iter_mut()
        .find(|(n, _)| n == name)
        .expect("the workflow");
    assert!(
        w.1.contains(from),
        "the control's edit doesn't apply to {name}"
    );
    w.1 = w.1.replacen(from, to, 1);
    all
}

fn parse(text: &str) -> Yaml {
    YamlLoader::load_from_str(text).unwrap().remove(0)
}

fn is_self_hosted(job: &Yaml) -> bool {
    match &job["runs-on"] {
        Yaml::String(s) => s == "self-hosted",
        Yaml::Array(a) => a.iter().any(|l| l.as_str() == Some("self-hosted")),
        _ => false,
    }
}

/// The names of the jobs of `doc` that run on a self-hosted runner.
fn self_hosted_jobs(doc: &Yaml) -> Vec<String> {
    doc["jobs"]
        .as_hash()
        .map(|jobs| {
            jobs.iter()
                .filter(|(_, j)| is_self_hosted(j))
                .map(|(n, _)| n.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn check_self_hosted(all: &[(String, String)]) {
    let mut seen = 0;
    for (name, text) in all {
        let doc = parse(text);
        let jobs = self_hosted_jobs(&doc);
        if jobs.is_empty() {
            continue;
        }
        // `on:` is the string key `on` in YAML 1.2; a YAML 1.1 reader would make it the boolean `true`.
        let on = if doc["on"].is_badvalue() {
            doc.as_hash()
                .and_then(|h| h.get(&Yaml::Boolean(true)))
                .unwrap_or(&doc["on"])
        } else {
            &doc["on"]
        };
        let triggers: Vec<String> = match on {
            Yaml::Hash(h) => h.keys().map(|k| k.as_str().unwrap().to_owned()).collect(),
            Yaml::String(s) => vec![s.clone()],
            Yaml::Array(a) => a.iter().map(|k| k.as_str().unwrap().to_owned()).collect(),
            _ => panic!("{name}: no triggers"),
        };
        for t in &triggers {
            assert!(
                ["push", "schedule", "workflow_dispatch"].contains(&t.as_str()),
                "{name}: a self-hosted job under the trigger `{t}`"
            );
        }
        if triggers.iter().any(|t| t == "push") {
            let branches: Vec<&str> = on["push"]["branches"]
                .as_vec()
                .map(|v| v.iter().filter_map(Yaml::as_str).collect())
                .unwrap_or_default();
            assert_eq!(
                branches,
                ["main"],
                "{name}: a self-hosted job runs on a push to a branch other than main"
            );
        }
        let perms = &doc["permissions"];
        let perms = perms
            .as_hash()
            .unwrap_or_else(|| panic!("{name}: no top-level permissions"));
        for (k, v) in perms {
            let (k, v) = (k.as_str().unwrap(), v.as_str().unwrap_or(""));
            assert!(
                k == "contents" && v == "read",
                "{name}: the token has `{k}: {v}`, where a workflow with a self-hosted job has `contents: read` alone"
            );
        }
        assert!(
            !text.contains("secrets."),
            "{name}: a workflow with a self-hosted job reads a secret"
        );
        for job in &jobs {
            let guard = doc["jobs"][job.as_str()]["if"].as_str().unwrap_or("");
            assert!(
                guard.contains(REPO_GUARD) && guard.contains(ACTOR_GUARD),
                "{name}/{job}: a self-hosted job without the repository and actor guard"
            );
            seen += 1;
        }
    }
    assert!(seen > 0, "no self-hosted job was checked");
}

#[test]
fn self_hosted_jobs_keep_the_runner_rules() {
    check_self_hosted(&workflows());
}

negative_control!(
    self_hosted_jobs_keep_the_runner_rules,
    "a pull request trigger added to the runner's workflow",
    expected = "a self-hosted job under the trigger `pull_request`",
    check_self_hosted(&edited(
        "win-gpu.yml",
        "\non:\n",
        "\non:\n  pull_request:\n"
    ))
);

mod guard {
    use super::*;
    negative_control!(
        self_hosted_jobs_keep_the_runner_rules,
        "the actor guard removed from a self-hosted job",
        expected = "without the repository and actor guard",
        check_self_hosted(&edited(
            "win-gpu.yml",
            "github.repository == 'Ma1achy/Principia' && github.actor == 'Ma1achy' && github.event_name == 'workflow_dispatch' && inputs.only == 'win-contain'",
            "github.repository == 'Ma1achy/Principia' && github.event_name == 'workflow_dispatch' && inputs.only == 'win-contain'"
        ))
    );
}

mod branch {
    use super::*;
    negative_control!(
        self_hosted_jobs_keep_the_runner_rules,
        "the runner's push trigger widened to every branch",
        expected = "a self-hosted job runs on a push to a branch other than main",
        check_self_hosted(&edited(
            "win-gpu.yml",
            "branches: [main]",
            "branches: [main, dev]"
        ))
    );
}

mod secrets {
    use super::*;
    negative_control!(
        self_hosted_jobs_keep_the_runner_rules,
        "a repository secret read in the runner's workflow",
        expected = "reads a secret",
        check_self_hosted(&edited(
            "win-gpu.yml",
            "WIN_REFUSAL_LOG:",
            "TOKEN: ${{ secrets.TOKEN }}\n  WIN_REFUSAL_LOG:"
        ))
    );
}

mod token {
    use super::*;
    negative_control!(
        self_hosted_jobs_keep_the_runner_rules,
        "write access given to the runner's workflow",
        expected = "where a workflow with a self-hosted job has `contents: read` alone",
        check_self_hosted(&edited(
            "win-gpu.yml",
            "permissions:\n  contents: read\n",
            "permissions:\n  contents: write\n"
        ))
    );
}

fn check_pinned(all: &[(String, String)]) {
    let mut seen = 0;
    for (name, text) in all {
        for line in text.lines() {
            let line = line.trim_start().trim_start_matches("- ");
            let Some(rest) = line.strip_prefix("uses:") else {
                continue;
            };
            let action = rest
                .split('#')
                .next()
                .unwrap()
                .trim()
                .trim_matches(['"', '\'']);
            if action.starts_with("./") {
                continue;
            }
            let (_, rev) = action
                .rsplit_once('@')
                .unwrap_or_else(|| panic!("{name}: `{action}` has no ref"));
            assert!(
                rev.len() == 40 && rev.chars().all(|c| c.is_ascii_hexdigit()),
                "{name}: `{action}` is not pinned to a full commit SHA"
            );
            seen += 1;
        }
    }
    assert!(seen > 0, "no action was checked");
}

#[test]
fn every_action_is_pinned_to_a_commit() {
    check_pinned(&workflows());
}

negative_control!(
    every_action_is_pinned_to_a_commit,
    "an action pinned to a tag",
    expected = "is not pinned to a full commit SHA",
    check_pinned(&edited(
        "ci.yml",
        "actions/checkout@11d5960a326750d5838078e36cf38b85af677262",
        "actions/checkout@v4"
    ))
);

/// The workflows that may name the self-hosted runner.
const RUNNER_WORKFLOWS: [&str; 3] = ["win-gpu.yml", "win-retry.yml", "runner-proof.yml"];

/// No workflow but the runner's three names the self-hosted runner, and none of those three uses Docker.
fn check_runner_workflows(all: &[(String, String)]) {
    for (name, text) in all {
        let allowed = RUNNER_WORKFLOWS.contains(&name.as_str());
        assert!(
            allowed || !text.contains("self-hosted"),
            "{name}: names the self-hosted runner, which only {RUNNER_WORKFLOWS:?} may"
        );
        if !allowed {
            continue;
        }
        assert!(!text.contains("docker://"), "{name}: uses Docker");
        let doc = parse(text);
        for (job, body) in doc["jobs"].as_hash().expect("jobs") {
            for key in ["container", "services"] {
                assert!(
                    body[key].is_badvalue(),
                    "{name}/{}: uses Docker (`{key}`)",
                    job.as_str().unwrap()
                );
            }
        }
    }
}

#[test]
fn only_the_runner_workflows_use_the_runner_and_no_docker() {
    check_runner_workflows(&workflows());
}

negative_control!(
    only_the_runner_workflows_use_the_runner_and_no_docker,
    "the self-hosted runner named in the hosted workflow",
    expected = "names the self-hosted runner, which only",
    check_runner_workflows(&edited("ci.yml", "\njobs:\n", "\n# self-hosted\njobs:\n"))
);

mod docker_image {
    use super::*;
    negative_control!(
        only_the_runner_workflows_use_the_runner_and_no_docker,
        "a docker:// action in the runner's workflow",
        expected = "uses Docker",
        check_runner_workflows(&edited(
            "win-gpu.yml",
            "\n  wsl-image:\n",
            "\n  x:\n    steps:\n      - uses: docker://alpine\n  wsl-image:\n"
        ))
    );
}

mod docker {
    use super::*;
    negative_control!(
        only_the_runner_workflows_use_the_runner_and_no_docker,
        "a container job in the runner's workflow",
        expected = "uses Docker (`container`)",
        check_runner_workflows(&edited(
            "win-gpu.yml",
            "\n  wsl-image:\n",
            "\n  wsl-image:\n    container: ubuntu:24.04\n"
        ))
    );
}

/// Every string in `value`, keys and values, at any depth.
fn strings<'a>(value: &'a Yaml, out: &mut Vec<&'a str>) {
    match value {
        Yaml::String(s) => out.push(s),
        Yaml::Array(a) => a.iter().for_each(|v| strings(v, out)),
        Yaml::Hash(h) => h.iter().for_each(|(k, v)| {
            strings(k, out);
            strings(v, out)
        }),
        _ => {}
    }
}

/// Criterion: DX12 runs in one job alone, `win-gpu.yml`'s `win-dx12`, on the runner: it sets PRIN_GPU_BACKEND=dx12,
/// and every cargo test or nextest command in it builds a `dx12` feature, an engine one with `validation/dx12` too,
/// since the GPU harness is validation's. Any other job, hosted or on the runner, naming DX12 fails.
fn check_dx12(all: &[(String, String)]) {
    let mut found = Vec::new();
    for (name, text) in all {
        let doc = parse(text);
        let Some(jobs) = doc["jobs"].as_hash() else {
            continue;
        };
        for (id, job) in jobs {
            let mut s = Vec::new();
            strings(job, &mut s);
            if s.iter().any(|s| s.to_lowercase().contains("dx12")) {
                found.push((name.clone(), id.as_str().unwrap().to_owned(), job.clone()));
            }
        }
    }
    let names: Vec<(&str, &str)> = found
        .iter()
        .map(|(f, j, _)| (f.as_str(), j.as_str()))
        .collect();
    assert_eq!(
        names,
        [("win-gpu.yml", "win-dx12")],
        "DX12 is named by a job other than the runner's win-dx12"
    );
    let job = &found[0].2;
    assert!(
        is_self_hosted(job),
        "win-gpu.yml/win-dx12 runs on a hosted runner"
    );
    assert_eq!(
        job["env"]["PRIN_GPU_BACKEND"].as_str(),
        Some("dx12"),
        "win-gpu.yml/win-dx12 doesn't set PRIN_GPU_BACKEND=dx12"
    );
    let mut commands = 0;
    for step in job["steps"].as_vec().expect("win-dx12's steps") {
        let run = step["run"].as_str().unwrap_or("");
        for line in run.lines() {
            let Some(at) = line
                .find("cargo nextest run")
                .or_else(|| line.find("cargo test"))
            else {
                continue;
            };
            let command = &line[at..];
            let features: Vec<&str> = command
                .split_whitespace()
                .skip_while(|w| *w != "--features")
                .nth(1)
                .map(|f| f.split(',').collect())
                .unwrap_or_default();
            assert!(
                features
                    .iter()
                    .any(|f| *f == "dx12" || f.ends_with("/dx12")),
                "win-gpu.yml/win-dx12 builds without the dx12 feature: {command}"
            );
            if command.contains("-p engine") {
                assert!(
                    features.contains(&"validation/dx12"),
                    "win-gpu.yml/win-dx12 runs engine tests without validation/dx12: {command}"
                );
            }
            commands += 1;
        }
    }
    assert!(commands > 0, "win-gpu.yml/win-dx12 runs no tests");
}

#[test]
fn dx12_runs_in_the_runners_win_dx12_alone() {
    check_dx12(&workflows());
}

negative_control!(
    dx12_runs_in_the_runners_win_dx12_alone,
    "the DX12 job moved to a hosted runner",
    expected = "win-gpu.yml/win-dx12 runs on a hosted runner",
    check_dx12(&edited(
        "win-gpu.yml",
        "    runs-on: [self-hosted, windows, nvidia]\n    timeout-minutes: 156\n    concurrency:\n      group: win-dx12\n",
        "    runs-on: ubuntu-latest\n    timeout-minutes: 156\n    concurrency:\n      group: win-dx12\n"
    ))
);

mod dx12_feature {
    use super::*;
    negative_control!(
        dx12_runs_in_the_runners_win_dx12_alone,
        "a DX12 suite built without the feature",
        expected = "win-gpu.yml/win-dx12 builds without the dx12 feature",
        check_dx12(&edited(
            "win-gpu.yml",
            "run gpu_harness cargo nextest run -p validation --features controls,dx12 gpu_harness",
            "run gpu_harness cargo nextest run -p validation --features controls gpu_harness"
        ))
    );
}

mod dx12_engine_harness {
    use super::*;
    negative_control!(
        dx12_runs_in_the_runners_win_dx12_alone,
        "an engine DX12 suite without validation's dx12",
        expected = "runs engine tests without validation/dx12",
        check_dx12(&edited(
            "win-gpu.yml",
            "run decode cargo nextest run -p engine --features controls,dx12,validation/dx12 decode_",
            "run decode cargo nextest run -p engine --features controls,dx12 decode_"
        ))
    );
}

mod dx12_elsewhere {
    use super::*;
    negative_control!(
        dx12_runs_in_the_runners_win_dx12_alone,
        "a second job on the runner naming DX12",
        expected = "DX12 is named by a job other than the runner's win-dx12",
        check_dx12(&edited(
            "win-gpu.yml",
            "  win-vulkan:\n",
            "  win-vulkan:\n    name: win-vulkan, not dx12\n"
        ))
    );
}
