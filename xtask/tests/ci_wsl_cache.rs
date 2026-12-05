//! The PC's cache of the WSL2 image (the owner's words of 12 Nov 2026: "Cache the verified image on E:, filed by
//! SHA-256. Register from the cache when the expected hash is present; download only otherwise. Always check length +
//! SHA-256 against the current run's expected values before registering; never trust a cached file by name. Keep at
//! most the current and previous image."), within the runner's rules: no secrets, no new trigger, E: only.
//!
//! The image's bytes differ from build to build of one recipe (run 43312851701), so `wsl-register` files it by its
//! recipe key, with the length and SHA-256 it had when built, and checks both every time before it imports it. Off
//! Windows there is no PowerShell, so, as `wsl.rs` does, these read `.github/scripts/wsl.ps1` and `win-gpu.yml`; the
//! workflow's step conditions are evaluated by a small model of GitHub Actions' (`continue-on-error`, `outcome`, the
//! implicit `success()`), through a hit, a miss and a missing folder. No `pull_request` trigger reaches the job:
//! `ci_self_hosted.rs`'s `self_hosted_jobs_have_only_the_three_triggers` holds that for every self-hosted job. Each
//! test has its negative controls (R-176).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use validation::negative_control;
use yaml_rust2::{Yaml, YamlLoader};

const WORKFLOW: &str = ".github/workflows/win-gpu.yml";
const PS: &str = ".github/scripts/wsl.ps1";
const BUILD: &str = "scripts/wsl/build-image.sh";
/// The folder the owner makes on the PC, writable by gh-runner.
const CACHE_ROOT: &str = "$CacheRoot = 'E:\\runner-tools\\wsl-cache'";
/// The lookup's step id, and what its outcome is on a hit.
const LOOKUP_ID: &str = "cache";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// `text` with `from` replaced by `to`, once; the edit's target must be there.
#[cfg(feature = "controls")]
fn edited(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "the edit's target is gone: {from}");
    text.replacen(from, to, 1)
}

fn parse(text: &str) -> Yaml {
    YamlLoader::load_from_str(text)
        .expect("the workflow parses")
        .remove(0)
}

/// The text of `verb`'s arm of wsl.ps1's switch, through to the next arm.
fn arm<'a>(script: &'a str, verb: &str) -> &'a str {
    let start = script
        .find(&format!("\n    '{verb}' {{\n"))
        .unwrap_or_else(|| panic!("{PS} has no `{verb}` arm"));
    let rest = &script[start + 1..];
    let end = rest[1..]
        .find("\n    '")
        .or_else(|| rest.find("\n    default {"))
        .map_or(rest.len(), |e| e + 1);
    &rest[..end]
}

/// The text of the function `name`, from `function name` through its closing brace at the start of a line.
fn function<'a>(script: &'a str, name: &str) -> &'a str {
    let start = script
        .find(&format!("\nfunction {name}"))
        .unwrap_or_else(|| panic!("{PS} has no function {name}"));
    let rest = &script[start + 1..];
    &rest[..rest.find("\n}\n").expect("the function ends") + 2]
}

/// The statements of `body`, trimmed, without blank lines and comments.
fn statements(body: &str) -> Vec<&str> {
    body.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

// ---- The job: a hit downloads nothing, a miss downloads, a missing folder stops it --------------------------------

/// A step's end in the model.
#[derive(Clone, Copy)]
struct State {
    outcome: &'static str,
    download_path: bool,
}

/// Evaluates an `if:` as GitHub Actions does for the terms `wsl-register` uses: `&&` of `steps.<id>.outcome` or
/// `.outputs.download-path` against a quoted literal, with the implicit `success()`. Anything else stops the test, so a
/// condition the model can't read is never taken as true.
fn holds(cond: Option<&str>, states: &HashMap<String, State>, failed: bool) -> bool {
    let Some(cond) = cond else {
        return !failed;
    };
    assert!(!cond.contains("||"), "the model reads only &&: {cond}");
    assert!(
        !cond.contains("()"),
        "the model reads no status function: {cond}"
    );
    let mut value = !failed;
    for term in cond.split("&&").map(str::trim) {
        let (lhs, rhs, equal) = if let Some((l, r)) = term.split_once("!=") {
            (l.trim(), r.trim(), false)
        } else if let Some((l, r)) = term.split_once("==") {
            (l.trim(), r.trim(), true)
        } else {
            panic!("the model can't read {term}")
        };
        let literal = rhs
            .strip_prefix('\'')
            .and_then(|r| r.strip_suffix('\''))
            .unwrap_or_else(|| panic!("the model reads only quoted literals: {rhs}"));
        let path: Vec<&str> = lhs.split('.').collect();
        assert_eq!(path[0], "steps", "the model reads only steps: {lhs}");
        let state = states.get(path[1]).copied().unwrap_or(State {
            outcome: "",
            download_path: false,
        });
        let actual = match &path[2..] {
            ["outcome"] => state.outcome.to_string(),
            ["outputs", "download-path"] if state.download_path => "D:\\x".to_string(),
            ["outputs", "download-path"] => String::new(),
            other => panic!("the model can't read steps.{}.{other:?}", path[1]),
        };
        value &= (actual == literal) == equal;
    }
    value
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    /// The folder is missing or can't be written.
    NoFolder,
    /// The lookup found this recipe's image, whole.
    Hit,
    /// The lookup didn't; the first download is whole.
    Miss,
}

#[derive(Debug, Default)]
struct Run {
    lookups: usize,
    downloads: usize,
    /// The registration ran, with WSL_CACHE_HIT as the step gives it.
    registered: Option<String>,
    /// The step that failed the job, by name.
    failed_at: Option<String>,
}

/// `wsl-register`'s steps, from the first after the checkout's record through the registration, in `case`.
fn simulate(workflow: &str, case: Case) -> Run {
    let doc = parse(workflow);
    let steps = doc["jobs"]["wsl-register"]["steps"]
        .as_vec()
        .expect("wsl-register's steps");
    let start = steps
        .iter()
        .position(|s| {
            s["run"]
                .as_str()
                .is_some_and(|r| r.contains("win_measure.ps1 start"))
        })
        .expect("the record's start")
        + 1;
    let mut run = Run::default();
    let mut states: HashMap<String, State> = HashMap::new();
    let mut failed = false;
    for step in &steps[start..] {
        let script = step["run"].as_str().unwrap_or("");
        let name = step["name"].as_str().unwrap_or("").to_string();
        let runs = holds(step["if"].as_str(), &states, failed);
        if script.contains("wsl.ps1 register") {
            if runs {
                run.registered = Some(
                    step["env"]["WSL_CACHE_HIT"]
                        .as_str()
                        .unwrap_or("")
                        .to_string(),
                );
            }
            return run;
        }
        if !runs {
            if let Some(id) = step["id"].as_str() {
                states.insert(
                    id.into(),
                    State {
                        outcome: "skipped",
                        download_path: false,
                    },
                );
            }
            continue;
        }
        let downloads = step["uses"]
            .as_str()
            .is_some_and(|u| u.starts_with("actions/download-artifact@"));
        let (ok, path) = if script.contains("wsl.ps1 cache-ready") {
            (case != Case::NoFolder, false)
        } else if script.contains("wsl.ps1 cache-lookup") {
            run.lookups += 1;
            (case == Case::Hit, false)
        } else if downloads {
            run.downloads += 1;
            (true, true)
        } else if script.contains("::error::") && script.trim_end().ends_with("exit 1") {
            (false, false)
        } else {
            (true, false)
        };
        if let Some(id) = step["id"].as_str() {
            states.insert(
                id.into(),
                State {
                    outcome: if ok { "success" } else { "failure" },
                    download_path: path,
                },
            );
        }
        if !ok && !step["continue-on-error"].as_bool().unwrap_or(false) && !failed {
            failed = true;
            run.failed_at = Some(name);
        }
    }
    panic!("wsl-register has no step running wsl.ps1 register")
}

/// The lookup comes first, the folder's check before it; a hit downloads nothing and registers, told it was a hit; a
/// miss downloads and registers; a missing or unwritable folder stops the job at its check, before any lookup or
/// download.
fn check_paths(workflow: &str) {
    let hit = simulate(workflow, Case::Hit);
    assert_eq!(hit.downloads, 0, "a cache hit downloads the image: {hit:?}");
    assert!(
        hit.registered.is_some(),
        "a cache hit never reaches registration: {hit:?}"
    );
    let miss = simulate(workflow, Case::Miss);
    assert!(
        miss.lookups == 1 && miss.downloads >= 1 && miss.registered.is_some(),
        "a cache miss doesn't download and register: {miss:?}"
    );
    for run in [&hit, &miss] {
        assert_eq!(
            run.registered.as_deref(),
            Some("${{ steps.cache.outcome }}"),
            "register isn't told the lookup's outcome: {run:?}"
        );
    }
    let none = simulate(workflow, Case::NoFolder);
    assert!(
        none.registered.is_none() && none.downloads == 0 && none.lookups == 0,
        "a missing cache folder doesn't stop the job before the lookup: {none:?}"
    );
    assert!(
        none.failed_at
            .as_deref()
            .is_some_and(|n| n.contains("image cache")),
        "the job doesn't fail at the folder's check: {none:?}"
    );
    let doc = parse(workflow);
    let lookup = doc["jobs"]["wsl-register"]["steps"]
        .as_vec()
        .expect("steps")
        .iter()
        .find(|s| s["id"].as_str() == Some(LOOKUP_ID))
        .expect("the lookup's step");
    assert!(
        lookup["run"]
            .as_str()
            .is_some_and(|r| r.contains("wsl.ps1 cache-lookup")),
        "the step with id {LOOKUP_ID} isn't the cache lookup"
    );
}

#[test]
fn wsl_cache_hit_downloads_nothing_and_a_miss_downloads() {
    check_paths(&read(WORKFLOW));
}

negative_control!(
    wsl_cache_hit_downloads_nothing_and_a_miss_downloads,
    "the first try of the image runs on a hit",
    expected = "a cache hit downloads the image",
    check_paths(&edited(
        &read(WORKFLOW),
        "        timeout-minutes: 25\n        if: steps.cache.outcome != 'success'\n",
        "        timeout-minutes: 25\n"
    ))
);

#[cfg(feature = "controls")]
mod retry_on_a_hit {
    use super::*;
    // The second try's condition loses its cache term: on a hit the first check is skipped, so the retry runs.
    negative_control!(
        wsl_cache_hit_downloads_nothing_and_a_miss_downloads,
        "the second try of the image runs on a hit",
        expected = "a cache hit downloads the image",
        check_paths(&edited(
            &read(WORKFLOW),
            "        if: steps.image-check.outcome != 'success'\n          && steps.cache.outcome != 'success'\n",
            "        if: steps.image-check.outcome != 'success'\n"
        ))
    );
}

#[cfg(feature = "controls")]
mod stop_on_a_hit {
    use super::*;
    // The stop step loses its cache term: on a hit neither check ran, so it fails the job.
    negative_control!(
        wsl_cache_hit_downloads_nothing_and_a_miss_downloads,
        "the stop step fires on a hit",
        expected = "a cache hit never reaches registration",
        check_paths(&edited(
            &read(WORKFLOW),
            " && steps.image-check-again.outcome != 'success' && steps.cache.outcome != 'success'\n",
            " && steps.image-check-again.outcome != 'success'\n"
        ))
    );
}

#[cfg(feature = "controls")]
mod miss_ends_job {
    use super::*;
    // The lookup without continue-on-error: a miss is a failed step, and the job ends there.
    negative_control!(
        wsl_cache_hit_downloads_nothing_and_a_miss_downloads,
        "a miss that ends the job",
        expected = "a cache miss doesn't download and register",
        check_paths(&edited(
            &read(WORKFLOW),
            "        id: cache\n        timeout-minutes: 5\n        continue-on-error: true\n",
            "        id: cache\n        timeout-minutes: 5\n"
        ))
    );
}

#[cfg(feature = "controls")]
mod hit_untold {
    use super::*;
    // Register isn't given the lookup's outcome, so it would take the download's folder on a hit.
    negative_control!(
        wsl_cache_hit_downloads_nothing_and_a_miss_downloads,
        "register not told of the hit",
        expected = "register isn't told the lookup's outcome",
        check_paths(&edited(
            &read(WORKFLOW),
            "          WSL_CACHE_HIT: ${{ steps.cache.outcome }}\n",
            ""
        ))
    );
}

#[cfg(feature = "controls")]
mod folder_tolerated {
    use super::*;
    // The folder's check with continue-on-error: a missing folder goes on to the lookup.
    negative_control!(
        wsl_cache_hit_downloads_nothing_and_a_miss_downloads,
        "a missing folder tolerated",
        expected = "a missing cache folder doesn't stop the job before the lookup",
        check_paths(&edited(
            &read(WORKFLOW),
            "      - name: The image cache on E:, there and writable\n        run: |\n",
            "      - name: The image cache on E:, there and writable\n        continue-on-error: true\n        run: |\n"
        ))
    );
}

// ---- Never registered unchecked, never trusted by name --------------------------------------------------------------

/// `register` imports the cache's copy, whichever way it got there, and only after `Assert-Image` has checked its
/// length and SHA-256 against those recorded when it was built, and its manifest against the pin: `$image` is set once,
/// to the cache's folder for this recipe, and neither it nor `$rootfs` changes between the check and the import. A
/// miss's download is itself checked whole, and its manifest the pin, before `Save-Image` moves any of it; the lookup
/// reports a hit only after checking the cached copy. `Assert-Image`'s own comparisons are `wsl.rs`'s and
/// `qa_ci_win_download_retry.rs`'s to hold.
fn check_checked(script: &str) {
    let register = arm(script, "register");
    let import = register
        .find("& wsl.exe --import $Distro $Disk $rootfs --version 2")
        .expect("register imports nothing");
    let assigns = |var: &str| -> Vec<usize> {
        register
            .match_indices(&format!("{var} = "))
            .map(|(at, _)| at)
            .collect()
    };
    let image = assigns("$image");
    assert!(
        image.len() == 1
            && register[image[0]..].starts_with("$image = Join-Path $CacheRoot $key\n"),
        "register imports other than the cache's copy of this recipe"
    );
    let rootfs = assigns("$rootfs");
    assert!(
        rootfs.len() == 1
            && register[rootfs[0]..].starts_with("$rootfs = Join-Path $image 'rootfs.tar.gz'\n"),
        "register points the import elsewhere than the image it checks"
    );
    let save = register
        .find("Save-Image $env:WSL_IMAGE $image $pinned")
        .expect("register caches no download");
    let checked = register
        .rfind("\n        Assert-Image $image\n")
        .filter(|&c| c > save && c > rootfs[0] && c < import);
    let pinned = register
        .find("if ($hash -ne $pinned) { Fail")
        .filter(|&p| checked.is_some_and(|c| p > c) && p < import);
    assert!(
        checked.is_some() && pinned.is_some(),
        "register imports an image it hasn't checked after caching it"
    );
    let saving = function(script, "Save-Image");
    let first_write = ["Remove-Item", "New-Item", "Move-Item", "Rename-Item"]
        .iter()
        .filter_map(|w| saving.find(w))
        .min()
        .expect("Save-Image writes nothing");
    assert!(
        saving
            .find("    Assert-Image $From\n")
            .is_some_and(|a| a < first_write)
            && saving
                .find("if ($hash -ne $Pinned) { Fail")
                .is_some_and(|p| p < first_write),
        "Save-Image caches a download it hasn't checked"
    );
    let lookup = arm(script, "cache-lookup");
    let hit = lookup.rfind("exit 0").expect("the lookup reports no hit");
    assert!(
        lookup
            .find("        Assert-Image $entry\n")
            .is_some_and(|a| a < hit)
            && lookup.matches("exit 0").count() == 1,
        "cache-lookup reports a hit it hasn't checked"
    );
}

#[test]
fn wsl_cache_never_registers_an_unchecked_image() {
    check_checked(&read(PS));
    image_cache::registers_only_the_checked_cached_copy();
}

negative_control!(
    wsl_cache_never_registers_an_unchecked_image,
    "the cache's copy imported unchecked",
    expected = "register imports an image it hasn't checked after caching it",
    check_checked(&edited(
        &read(PS),
        "        $manifest = Join-Path $image 'manifest.txt'\n        Assert-Image $image\n",
        "        $manifest = Join-Path $image 'manifest.txt'\n"
    ))
);

#[cfg(feature = "controls")]
mod import_elsewhere {
    use super::*;
    // After the check, the import is pointed at the download's folder.
    negative_control!(
        wsl_cache_never_registers_an_unchecked_image,
        "the import pointed at the download after the check",
        expected = "register points the import elsewhere than the image it checks",
        check_checked(&edited(
            &read(PS),
            "        Limit-Cache $key\n",
            "        Limit-Cache $key\n        $rootfs = Join-Path $env:WSL_IMAGE 'rootfs.tar.gz'\n"
        ))
    );
}

#[cfg(feature = "controls")]
mod download_imported {
    use super::*;
    // The image is the download's on a miss, so the cache's copy is never what is imported.
    negative_control!(
        wsl_cache_never_registers_an_unchecked_image,
        "the download imported in place of the cache's copy",
        expected = "register imports other than the cache's copy of this recipe",
        check_checked(&edited(
            &read(PS),
            "            Save-Image $env:WSL_IMAGE $image $pinned\n",
            "            Save-Image $env:WSL_IMAGE $image $pinned\n            $image = $env:WSL_IMAGE\n"
        ))
    );
}

#[cfg(feature = "controls")]
mod trusted_by_name {
    use super::*;
    // The lookup reports a hit because a folder of that name exists.
    negative_control!(
        wsl_cache_never_registers_an_unchecked_image,
        "a hit trusted by the folder's name",
        expected = "cache-lookup reports a hit it hasn't checked",
        check_checked(&edited(&read(PS), "        Assert-Image $entry\n", ""))
    );
}

#[cfg(feature = "controls")]
mod cached_unchecked {
    use super::*;
    // A download moved into the cache before it is checked.
    negative_control!(
        wsl_cache_never_registers_an_unchecked_image,
        "a download cached unchecked",
        expected = "Save-Image caches a download it hasn't checked",
        check_checked(&edited(&read(PS), "    Assert-Image $From\n", ""))
    );
}

// ---- The folder: the owner's, never made here, a clean failure without it -----------------------------------------

/// `Assert-Cache` fails, naming the folder, unless it is there and a folder; every verb and function of the cache runs
/// it before anything else; nothing in the script makes the folder; and `cache-ready` proves it writable with a probe
/// inside it. In the workflow, `cache-ready` is the first step after the record's start, with no condition and no
/// `continue-on-error`, so the job fails there and writes nothing anywhere else.
fn check_folder(script: &str, workflow: &str) {
    let assert_cache = statements(function(script, "Assert-Cache"));
    assert!(
        assert_cache.len() == 5
            && assert_cache[1]
                == "if (-not (Test-Path -LiteralPath $CacheRoot -PathType Container)) {"
            && assert_cache[2].starts_with("Fail \"the image cache $CacheRoot\\ doesn't exist:"),
        "Assert-Cache doesn't fail, naming the folder, when it is missing"
    );
    for line in script.lines() {
        let makes = ["New-Item", "CreateDirectory", "mkdir", " md "]
            .iter()
            .any(|m| line.contains(m));
        assert!(
            !(makes && line.contains("$CacheRoot")),
            "wsl.ps1 makes the cache's folder: {line}"
        );
    }
    let first = |body: &str| statements(body).get(1).copied().unwrap_or("").to_string();
    for name in ["Save-Image", "Limit-Cache"] {
        assert_eq!(
            first(function(script, name)),
            "Assert-Cache",
            "{name} doesn't check the folder first"
        );
    }
    for verb in ["cache-ready", "cache-lookup"] {
        assert_eq!(
            first(arm(script, verb)),
            "Assert-Cache",
            "wsl.ps1 {verb} doesn't check the folder first"
        );
    }
    let ready = statements(arm(script, "cache-ready"));
    assert!(
        ready.contains(&"$probe = Join-Path $CacheRoot \".write-probe-$PID\"")
            && ready.contains(&"[IO.File]::WriteAllText($probe, '')"),
        "cache-ready doesn't prove the folder writable"
    );
    let doc = parse(workflow);
    let steps = doc["jobs"]["wsl-register"]["steps"]
        .as_vec()
        .expect("steps");
    let start = steps
        .iter()
        .position(|s| {
            s["run"]
                .as_str()
                .is_some_and(|r| r.contains("win_measure.ps1 start"))
        })
        .expect("the record's start");
    let ready = &steps[start + 1];
    assert!(
        ready["run"]
            .as_str()
            .is_some_and(|r| r.contains("\\wsl.ps1 cache-ready\n"))
            && ready["if"].is_badvalue()
            && ready["continue-on-error"].is_badvalue(),
        "wsl-register doesn't stop at the folder's check before anything else"
    );
}

#[test]
fn wsl_cache_fails_cleanly_without_its_folder() {
    check_folder(&read(PS), &read(WORKFLOW));
    image_cache::fails_cleanly_naming_a_missing_folder();
}

negative_control!(
    wsl_cache_fails_cleanly_without_its_folder,
    "the folder made when missing",
    expected = "wsl.ps1 makes the cache's folder",
    check_folder(
        &edited(
            &read(PS),
            "    Assert-Cache\n    Assert-Image $From\n",
            "    New-Item -ItemType Directory -Force -Path $CacheRoot | Out-Null\n    Assert-Cache\n    Assert-Image $From\n"
        ),
        &read(WORKFLOW)
    )
);

#[cfg(feature = "controls")]
mod save_unchecked {
    use super::*;
    // Save-Image writes without the folder's check; New-Item would make the missing folder's path.
    negative_control!(
        wsl_cache_fails_cleanly_without_its_folder,
        "a save that doesn't check the folder",
        expected = "Save-Image doesn't check the folder first",
        check_folder(
            &edited(
                &read(PS),
                "    Assert-Cache\n    Assert-Image $From\n",
                "    Assert-Image $From\n"
            ),
            &read(WORKFLOW)
        )
    );
}

#[cfg(feature = "controls")]
mod silent_when_missing {
    use super::*;
    // A missing folder passes the check.
    negative_control!(
        wsl_cache_fails_cleanly_without_its_folder,
        "a check that passes a missing folder",
        expected = "Assert-Cache doesn't fail, naming the folder, when it is missing",
        check_folder(
            &edited(
                &read(PS),
                "    if (-not (Test-Path -LiteralPath $CacheRoot -PathType Container)) {\n",
                "    if ($false) {\n"
            ),
            &read(WORKFLOW)
        )
    );
}

#[cfg(feature = "controls")]
mod checked_late {
    use super::*;
    // The folder's check moved after the lookup.
    negative_control!(
        wsl_cache_fails_cleanly_without_its_folder,
        "the folder checked after the lookup",
        expected = "wsl-register doesn't stop at the folder's check before anything else",
        check_folder(&read(PS), &{
            let text = read(WORKFLOW);
            let step = "      - name: The image cache on E:, there and writable\n        run: |\n          powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File .github\\scripts\\wsl.ps1 cache-ready\n          exit $LASTEXITCODE\n";
            let moved = edited(&text, step, "");
            edited(
                &moved,
                "      - name: This run's image\n",
                &format!("{step}      - name: This run's image\n"),
            )
        })
    );
}

// ---- E: only ----------------------------------------------------------------------------------------------------

/// Every write `wsl.ps1` makes, each with where it writes: the cache's under `$CacheRoot` on E:, the distro's disk
/// under E:\wsl\, and the record under the runner's temporary folder, which the runner's `.env` keeps on E:.
const WRITES: [&str; 14] = [
    // Invoke-Wsl -OutFile: the CPU results' tar stream, into the record.
    "$file = [IO.File]::Create($OutFile)",
    // Save-Image: `$partial` and `$Entry` are `<$CacheRoot>\<key>` and its `.partial`.
    "if (Test-Path -LiteralPath $old) { Remove-Item -LiteralPath $old -Recurse -Force }",
    "New-Item -ItemType Directory -Path $partial | Out-Null",
    "foreach ($f in $ImageFiles) { Move-Item -LiteralPath (Join-Path $From $f) -Destination (Join-Path $partial $f) }",
    "Rename-Item -LiteralPath $partial -NewName (Split-Path -Leaf $Entry)",
    // Limit-Cache: the current entry's time, and the entries listed in $CacheRoot.
    "(Get-Item -LiteralPath (Join-Path $CacheRoot $Current)).LastWriteTimeUtc = [DateTime]::UtcNow",
    "Remove-Item -LiteralPath $e.FullName -Recurse -Force",
    // cache-ready: the probe, in $CacheRoot.
    "[IO.File]::WriteAllText($probe, '')",
    "Remove-Item -LiteralPath $probe -Force",
    // register: the distro's disk, E:\wsl\principia-wsl.
    "New-Item -ItemType Directory -Force -Path $Disk | Out-Null",
    // register's Close-DefaultRoute: gh-runner's default WSL distribution, a value in its registry, no file.
    "Set-ItemProperty -LiteralPath $Lxss -Name DefaultDistribution -Value $NoDistro",
    // proofs and cpu: the record.
    "New-Item -ItemType Directory -Force -Path $Record | Out-Null",
    "$results | Set-Content -LiteralPath (Join-Path $Record 'wsl-proofs.txt')",
    "New-Item -ItemType Directory -Force -Path $Record | Out-Null",
];

/// The cache is E:\runner-tools\wsl-cache, a path on E: is the only kind the script names, and every write it makes is
/// one of [`WRITES`]: a new one, anywhere, fails here until it is listed with where it writes. Save-Image's entry is the
/// cache's folder for this recipe, and Limit-Cache removes only what it lists in the cache's folder, by the names the
/// cache gives.
fn check_e_only(script: &str) {
    assert!(
        script.contains(&format!("\n{CACHE_ROOT}\n")),
        "the image cache isn't E:\\runner-tools\\wsl-cache"
    );
    let bytes = script.as_bytes();
    for at in 1..bytes.len().saturating_sub(1) {
        if bytes[at] == b':'
            && bytes[at + 1] == b'\\'
            && bytes[at - 1].is_ascii_alphabetic()
            && !bytes
                .get(at.wrapping_sub(2))
                .is_some_and(u8::is_ascii_alphanumeric)
        {
            assert!(
                bytes[at - 1].eq_ignore_ascii_case(&b'E'),
                "wsl.ps1 names a path off E: at byte {at}: {}",
                &script[at - 1..(at + 20).min(script.len())]
            );
        }
    }
    let verbs = [
        "Move-Item",
        "Copy-Item",
        "Remove-Item",
        "Rename-Item",
        "New-Item",
        "Set-Content",
        "Add-Content",
        "Out-File",
        "WriteAll",
        "LastWriteTimeUtc =",
        "IO.File]::Create",
        "Expand-Archive",
        "Invoke-WebRequest",
        "Set-ItemProperty",
    ];
    let mut found: Vec<&str> = statements(script)
        .into_iter()
        .filter(|l| verbs.iter().any(|v| l.contains(v)))
        .collect();
    let mut listed = WRITES.to_vec();
    found.sort_unstable();
    listed.sort_unstable();
    assert_eq!(
        found, listed,
        "wsl.ps1 writes somewhere this test doesn't list"
    );
    assert!(
        arm(script, "register").contains("$image = Join-Path $CacheRoot $key\n")
            && function(script, "Save-Image").contains("    $partial = \"$Entry.partial\"\n"),
        "Save-Image's entry isn't the cache's folder for this recipe"
    );
    let limit = function(script, "Limit-Cache");
    assert!(
        limit.contains("Get-ChildItem -LiteralPath $CacheRoot -Directory | Where-Object { $_.Name -cmatch '^[0-9a-f]{64}(\\.partial)?$' }"),
        "Limit-Cache removes what the cache didn't name"
    );
}

#[test]
fn wsl_cache_writes_only_under_e() {
    check_e_only(&read(PS));
    image_cache::writes_only_under_e();
}

negative_control!(
    wsl_cache_writes_only_under_e,
    "a copy of the image to C:",
    expected = "wsl.ps1 names a path off E:",
    check_e_only(&edited(
        &read(PS),
        "    \"cached this run's image as $Entry\"\n",
        "    Copy-Item -LiteralPath $Entry -Destination 'C:\\wsl-cache' -Recurse\n    \"cached this run's image as $Entry\"\n"
    ))
);

#[cfg(feature = "controls")]
mod unlisted_write {
    use super::*;
    // A write with no drive in it, to the user's profile.
    negative_control!(
        wsl_cache_writes_only_under_e,
        "a write this test doesn't list",
        expected = "wsl.ps1 writes somewhere this test doesn't list",
        check_e_only(&edited(
            &read(PS),
            "    \"cached this run's image as $Entry\"\n",
            "    Copy-Item -LiteralPath $Entry -Destination $env:USERPROFILE -Recurse\n    \"cached this run's image as $Entry\"\n"
        ))
    );
}

#[cfg(feature = "controls")]
mod cache_on_c {
    use super::*;
    negative_control!(
        wsl_cache_writes_only_under_e,
        "the cache on C:",
        expected = "the image cache isn't E:\\runner-tools\\wsl-cache",
        check_e_only(&edited(
            &read(PS),
            "$CacheRoot = 'E:\\runner-tools\\wsl-cache'",
            "$CacheRoot = 'C:\\runner-tools\\wsl-cache'"
        ))
    );
}

#[cfg(feature = "controls")]
mod removes_anything {
    use super::*;
    // Limit-Cache removes every folder in the cache's, whatever its name.
    negative_control!(
        wsl_cache_writes_only_under_e,
        "a limit that removes what the cache didn't name",
        expected = "Limit-Cache removes what the cache didn't name",
        check_e_only(&edited(
            &read(PS),
            "Where-Object { $_.Name -cmatch '^[0-9a-f]{64}(\\.partial)?$' }",
            "Where-Object { $_.Name -cmatch '.' }"
        ))
    );
}

// ---- At most two images -----------------------------------------------------------------------------------------

/// `Limit-Cache` marks this recipe's image as just used, keeps it and the one other complete image used last, and
/// removes every other image and every half-filled one, matching names case-sensitively (`-cmatch`), so a folder named
/// in capitals, no key's, is left alone; `register` runs it on every registration, hit or miss, once the image is in
/// the cache and before the check, so that a failed check leaves at most two, and the import still follows the check.
fn check_keep_two(script: &str) {
    let limit = statements(function(script, "Limit-Cache"));
    let has = |s: &str| limit.contains(&s);
    assert!(
        limit
            .iter()
            .filter(|l| l.contains(" -cmatch '^[0-9a-f]{64}"))
            .count()
            == 2
            && !limit
                .iter()
                .any(|l| l.contains(" -match ") || l.contains(" -imatch ")),
        "Limit-Cache matches the cache's names regardless of case"
    );
    assert!(
        has("(Get-Item -LiteralPath (Join-Path $CacheRoot $Current)).LastWriteTimeUtc = [DateTime]::UtcNow")
            && has("$previous = @($entries | Where-Object { $_.Name -cmatch '^[0-9a-f]{64}$' -and $_.Name -ne $Current } |")
            && has("Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1 | ForEach-Object { $_.Name })")
            && has("$keep = @($Current) + $previous")
            && has("if ($keep -notcontains $e.Name) {")
            && has("Remove-Item -LiteralPath $e.FullName -Recurse -Force"),
        "Limit-Cache doesn't keep this image and the one before it, and no more"
    );
    let register = arm(script, "register");
    let limited = register.find("        Limit-Cache $key\n");
    let saved = register.find("Save-Image $env:WSL_IMAGE $image $pinned");
    let checked = register.rfind("        Assert-Image $image\n");
    let import = register.find("& wsl.exe --import");
    assert!(
        limited.is_some_and(|l| {
            saved.is_some_and(|s| s < l)
                && checked.is_some_and(|c| l < c)
                && import.is_some_and(|i| l < i)
        }),
        "register doesn't limit the cache on every registration, before the check"
    );
}

#[test]
fn wsl_cache_keeps_this_image_and_the_one_before() {
    check_keep_two(&read(PS));
    image_cache::keeps_two_and_deletes_nothing_else();
}

negative_control!(
    wsl_cache_keeps_this_image_and_the_one_before,
    "three images kept",
    expected = "Limit-Cache doesn't keep this image and the one before it",
    check_keep_two(&edited(
        &read(PS),
        "Select-Object -First 1 | ForEach-Object",
        "Select-Object -First 2 | ForEach-Object"
    ))
);

#[cfg(feature = "controls")]
mod never_limited {
    use super::*;
    negative_control!(
        wsl_cache_keeps_this_image_and_the_one_before,
        "a registration that doesn't limit the cache",
        expected = "register doesn't limit the cache on every registration",
        check_keep_two(&edited(&read(PS), "        Limit-Cache $key\n", ""))
    );
}

#[cfg(feature = "controls")]
mod limited_after_check {
    use super::*;
    // The sweep after the check: a check that fails leaves the old images and the new one, three.
    negative_control!(
        wsl_cache_keeps_this_image_and_the_one_before,
        "the sweep after the check",
        expected = "register doesn't limit the cache on every registration, before the check",
        check_keep_two(&edited(
            &edited(&read(PS), "        Limit-Cache $key\n", ""),
            "        \"the image's manifest matches the pin: $hash\"\n",
            "        \"the image's manifest matches the pin: $hash\"\n        Limit-Cache $key\n"
        ))
    );
}

#[cfg(feature = "controls")]
mod any_case {
    use super::*;
    // `-match` ignores case: a hand-made folder named in capital hex would be removed.
    negative_control!(
        wsl_cache_keeps_this_image_and_the_one_before,
        "names matched regardless of case",
        expected = "Limit-Cache matches the cache's names regardless of case",
        check_keep_two(&read(PS).replace(" -cmatch '^[0-9a-f]{64}", " -match '^[0-9a-f]{64}"))
    );
}

#[cfg(feature = "controls")]
mod oldest_kept {
    use super::*;
    // The oldest other image kept, in place of the one used last.
    negative_control!(
        wsl_cache_keeps_this_image_and_the_one_before,
        "the oldest kept",
        expected = "Limit-Cache doesn't keep this image and the one before it",
        check_keep_two(&edited(
            &read(PS),
            "Sort-Object LastWriteTimeUtc -Descending",
            "Sort-Object LastWriteTimeUtc"
        ))
    );
}

// ---- The recipe key ---------------------------------------------------------------------------------------------

/// The files `$RecipeFiles` lists, in order.
fn recipe_files(script: &str) -> Vec<String> {
    let line = script
        .lines()
        .find(|l| l.starts_with("$RecipeFiles = @("))
        .expect("wsl.ps1 lists no recipe files");
    line.split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// The repository's files `build-image.sh` reads, by its `"$here/<f>"` (scripts/wsl/) and `"$repo/<f>"` references.
fn read_by_build(build: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (var, dir) in [("\"$here/", "scripts/wsl/"), ("\"$repo/", "")] {
        for (at, _) in build.match_indices(var) {
            let rest = &build[at + var.len()..];
            let name = &rest[..rest.find('"').expect("a closing quote")];
            if !name.starts_with("..") {
                out.push(format!("{dir}{name}"));
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The key as `Get-RecipeKey` makes it: the SHA-256 of `principia-wsl recipe 1` and one line per recipe file, its
/// path and its bytes' SHA-256, each line ending in a newline.
fn recipe_key(files: &[String]) -> String {
    let hex = |b: &[u8]| -> String {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    };
    let mut text = String::from("principia-wsl recipe 1\n");
    for f in files {
        let bytes = std::fs::read(root().join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
        text.push_str(&format!("{f} {}\n", hex(&bytes)));
    }
    hex(text.as_bytes())
}

/// The recipe key covers the build script, which holds the snapshot date, the base and the tools' versions; every file
/// of the repository the script reads; and the manifest's pin. `Get-RecipeKey` hashes those files' bytes, line by line,
/// as [`recipe_key`] does, which prints this head's key, for the register run's log to show.
fn check_recipe(script: &str, build: &str) {
    let files = recipe_files(script);
    let mut needed = read_by_build(build);
    needed.push(BUILD.to_string());
    needed.push("scripts/wsl/manifest.sha256".to_string());
    for f in &needed {
        assert!(
            files.contains(f),
            "the recipe key misses {f}, which the image is built from"
        );
    }
    for f in &files {
        assert!(
            root().join(f).is_file(),
            "the recipe lists {f}, which isn't a file"
        );
    }
    assert!(
        build.contains("\nSNAPSHOT=") && build.contains("snapshot.ubuntu.com/ubuntu/$SNAPSHOT"),
        "the snapshot date isn't in the build script the key hashes"
    );
    assert_eq!(
        statements(function(script, "Get-RecipeKey")),
        [
            "function Get-RecipeKey {",
            "$lines = @('principia-wsl recipe 1') + @(foreach ($f in $RecipeFiles) { \"$f $(Get-Sha256 $f)\" })",
            "Get-TextSha256 $lines",
            "}"
        ],
        "Get-RecipeKey isn't the hash of the recipe's files"
    );
    println!("recipe key at this head: {}", recipe_key(&files));
}

#[test]
fn wsl_recipe_key_covers_what_the_build_reads() {
    check_recipe(&read(PS), &read(BUILD));
    image_cache::recipe_key_changes_with_every_build_input();
}

negative_control!(
    wsl_recipe_key_covers_what_the_build_reads,
    "a file the build reads, left out of the key",
    expected = "the recipe key misses scripts/wsl/extra.conf",
    check_recipe(
        &read(PS),
        &edited(
            &read(BUILD),
            "sudo install -m 0644 -o 0 -g 0 \"$here/wsl.conf\"",
            "sudo install -m 0644 -o 0 -g 0 \"$here/extra.conf\" \"$root/etc/extra.conf\"\nsudo install -m 0644 -o 0 -g 0 \"$here/wsl.conf\""
        )
    )
);

#[cfg(feature = "controls")]
mod toolchain_dropped {
    use super::*;
    // rust-toolchain.toml dropped from the key: a new toolchain would register the old image.
    negative_control!(
        wsl_recipe_key_covers_what_the_build_reads,
        "the toolchain left out of the key",
        expected = "the recipe key misses rust-toolchain.toml",
        check_recipe(
            &edited(&read(PS), ", 'rust-toolchain.toml')", ")"),
            &read(BUILD)
        )
    );
}

#[cfg(feature = "controls")]
mod pin_dropped {
    use super::*;
    negative_control!(
        wsl_recipe_key_covers_what_the_build_reads,
        "the manifest's pin left out of the key",
        expected = "the recipe key misses scripts/wsl/manifest.sha256",
        check_recipe(
            &edited(&read(PS), ", 'scripts/wsl/manifest.sha256'", ""),
            &read(BUILD)
        )
    );
}

mod cache_key {
    //! QA tests for TASK-M0-62, written from REQ-TOOL-233 and R-1004 (the owner: "RQ-807: (3) + (4), and (i). No
    //! credential on the PC."). REQ-TOOL-233: "The hosted wsl-image job must keep its build in the Actions cache under
    //! wsl-image-<recipe key>, restored in every run, built only on a miss, saved only from a wsl-register dispatch on main,
    //! and uploaded as now; wsl-proofs must still rebuild for proof 5; and no job on the owner's PC may gain a credential."
    //! Its verify adds the controls: "a save on a pull request or another branch fails, a key without the recipe key fails,
    //! a self-hosted job given actions: read or a token fails".
    //!
    //! The tests read `.github/workflows/win-gpu.yml` as YAML and evaluate each step's `if:` over every run the job can
    //! meet (event, branch, `inputs.only`, and the restore's `cache-hit`), with a small evaluator of GitHub's expression
    //! syntax, so that they hold of what the conditions mean and not of how they are spelled:
    //! - the `wsl-image` job restores one `actions/cache/restore` entry, keyed `wsl-image-` and the recipe key, in every run
    //!   it makes, with no restore keys; the recipe key is the PC's: the step that computes it is run in bash and its key
    //!   compared with `wsl.ps1`'s `Get-RecipeKey` scheme (its scheme line and `$RecipeFiles`, in order), computed here;
    //! - the build runs exactly when the restore missed, or for `wsl-proofs` (proof 5's rebuild, R-1004's (i));
    //! - the one `actions/cache/save` step comes after the build, saves the restored key and path, runs only in a
    //!   `workflow_dispatch` on `main` for `wsl-register`, and does run there on a miss;
    //! - the image is uploaded in every run, from the cached path, after the build;
    //! - no other job in the file has an Actions cache step;
    //! - no self-hosted job, in any workflow, is given a permission, a secret, a token or persisted checkout credentials,
    //!   and a workflow holding one grants `contents: read` alone.
    //!
    //! Each test registers its negative controls (R-176).

    // Left out on Windows: it runs the recipe step in `bash`, which on the PC is WSL's launcher (TASK-M0-71,
    // `ci_win_no_wsl.rs`); it runs on hosted Linux and macOS.
    #![cfg(unix)]

    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use sha2::{Digest, Sha256};
    use validation::negative_control;
    use validation::spawn::Spawn;
    use yaml_rust2::{Yaml, YamlLoader};

    const WORKFLOW: &str = "win-gpu.yml";
    const PS_SCRIPT: &str = ".github/scripts/wsl.ps1";
    const JOB: &str = "wsl-image";
    const KEY_PREFIX: &str = "wsl-image-";
    const BUILD_SCRIPT: &str = "scripts/wsl/build-image.sh";

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    fn read(rel: &str) -> String {
        std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
    }

    /// Every workflow, as (file name, text).
    fn workflows() -> Vec<(String, String)> {
        let dir = root().join(".github/workflows");
        let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "yml" || x == "yaml"))
            .map(|p| {
                (
                    p.file_name().unwrap().to_string_lossy().into_owned(),
                    std::fs::read_to_string(&p).unwrap(),
                )
            })
            .collect();
        out.sort();
        out
    }

    fn win_gpu() -> String {
        read(&format!(".github/workflows/{WORKFLOW}"))
    }

    /// `text` with every `from` replaced by `to`; `from` must be there. Only the controls use it.
    #[cfg(feature = "controls")]
    fn edited(text: &str, from: &str, to: &str) -> String {
        assert!(text.contains(from), "the workflow has no {from:?} to edit");
        text.replace(from, to)
    }

    /// The workflows, `win-gpu.yml` edited. Only the controls use it.
    #[cfg(feature = "controls")]
    fn files_edited(from: &str, to: &str) -> Vec<(String, String)> {
        workflows()
            .into_iter()
            .map(|(f, t)| {
                if f == WORKFLOW {
                    let t = edited(&t, from, to);
                    (f, t)
                } else {
                    (f, t)
                }
            })
            .collect()
    }

    // ---- Reading the workflow ----------------------------------------------------------------------------------------

    fn parse(text: &str) -> Yaml {
        YamlLoader::load_from_str(text)
            .expect("the workflow parses as YAML")
            .remove(0)
    }

    fn scalar(y: &Yaml) -> Option<String> {
        match y {
            Yaml::String(s) | Yaml::Real(s) => Some(s.clone()),
            Yaml::Integer(i) => Some(i.to_string()),
            Yaml::Boolean(b) => Some(b.to_string()),
            _ => None,
        }
    }

    #[derive(Clone, Debug)]
    struct Step {
        name: String,
        id: Option<String>,
        uses: String,
        cond: Option<String>,
        run: String,
        with: BTreeMap<String, String>,
    }

    fn steps_of(job: &Yaml) -> Vec<Step> {
        job["steps"]
            .as_vec()
            .expect("the job has steps")
            .iter()
            .map(|s| Step {
                name: scalar(&s["name"]).unwrap_or_default(),
                id: scalar(&s["id"]),
                uses: scalar(&s["uses"]).unwrap_or_default(),
                cond: scalar(&s["if"]),
                run: scalar(&s["run"]).unwrap_or_default(),
                with: s["with"]
                    .as_hash()
                    .map(|h| {
                        h.iter()
                            .filter_map(|(k, v)| Some((scalar(k)?, scalar(v)?)))
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect()
    }

    fn is_cache(step: &Step) -> bool {
        step.uses.starts_with("actions/cache@")
            || step.uses.starts_with("actions/cache/restore@")
            || step.uses.starts_with("actions/cache/save@")
    }

    // ---- GitHub's expression syntax, as far as these conditions need it ------------------------------------------------

    #[derive(Clone, Debug, PartialEq)]
    enum Tok {
        Str(String),
        Id(String),
        Op(&'static str),
    }

    fn lex(e: &str) -> Vec<Tok> {
        let c: Vec<char> = e.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < c.len() {
            let ch = c[i];
            if ch.is_whitespace() {
                i += 1;
            } else if ch == '\'' {
                let mut s = String::new();
                i += 1;
                loop {
                    assert!(i < c.len(), "unterminated string in {e:?}");
                    if c[i] == '\'' {
                        if i + 1 < c.len() && c[i + 1] == '\'' {
                            s.push('\'');
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    s.push(c[i]);
                    i += 1;
                }
                out.push(Tok::Str(s));
            } else if let Some(op) = ["==", "!=", "&&", "||"]
                .into_iter()
                .find(|op| c[i..].starts_with(&op.chars().collect::<Vec<_>>()))
            {
                out.push(Tok::Op(op));
                i += 2;
            } else if let Some(op) = ["!", "(", ")", ","]
                .into_iter()
                .find(|op| op.starts_with(ch))
            {
                out.push(Tok::Op(op));
                i += 1;
            } else if ch.is_ascii_alphanumeric() || ch == '_' {
                let mut s = String::new();
                while i < c.len() && (c[i].is_ascii_alphanumeric() || "_-.*".contains(c[i])) {
                    s.push(c[i]);
                    i += 1;
                }
                out.push(Tok::Id(s));
            } else {
                panic!("a character this test's evaluator doesn't read, {ch:?}, in {e:?}");
            }
        }
        out
    }

    #[derive(Clone, Debug)]
    enum Val {
        S(String),
        B(bool),
    }

    impl Val {
        fn truthy(&self) -> bool {
            match self {
                Val::B(b) => *b,
                Val::S(s) => !s.is_empty(),
            }
        }
        fn text(&self) -> String {
            match self {
                Val::B(b) => b.to_string(),
                Val::S(s) => s.clone(),
            }
        }
    }

    struct Parser<'a> {
        toks: Vec<Tok>,
        i: usize,
        ctx: &'a BTreeMap<String, String>,
        expr: &'a str,
    }

    impl Parser<'_> {
        fn eat(&mut self, op: &'static str) -> bool {
            if self.toks.get(self.i) == Some(&Tok::Op(op)) {
                self.i += 1;
                true
            } else {
                false
            }
        }
        fn or(&mut self) -> Val {
            let mut v = self.and();
            while self.eat("||") {
                let r = self.and();
                if !v.truthy() {
                    v = r;
                }
            }
            v
        }
        fn and(&mut self) -> Val {
            let mut v = self.cmp();
            while self.eat("&&") {
                let r = self.cmp();
                if v.truthy() {
                    v = r;
                }
            }
            v
        }
        fn cmp(&mut self) -> Val {
            let l = self.unary();
            if self.eat("==") {
                let r = self.unary();
                Val::B(l.text().eq_ignore_ascii_case(&r.text()))
            } else if self.eat("!=") {
                let r = self.unary();
                Val::B(!l.text().eq_ignore_ascii_case(&r.text()))
            } else {
                l
            }
        }
        fn unary(&mut self) -> Val {
            if self.eat("!") {
                Val::B(!self.unary().truthy())
            } else {
                self.primary()
            }
        }
        fn primary(&mut self) -> Val {
            let t = self.toks.get(self.i).cloned();
            self.i += 1;
            match t {
                Some(Tok::Op("(")) => {
                    let v = self.or();
                    assert!(self.eat(")"), "unbalanced parentheses in {:?}", self.expr);
                    v
                }
                Some(Tok::Str(s)) => Val::S(s),
                Some(Tok::Id(id)) if id == "true" || id == "false" => Val::B(id == "true"),
                Some(Tok::Id(id)) if self.eat("(") => {
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.or());
                            if self.eat(")") {
                                break;
                            }
                            assert!(self.eat(","), "a malformed call in {:?}", self.expr);
                        }
                    }
                    match (id.to_ascii_lowercase().as_str(), args.as_slice()) {
                        ("success" | "always", []) => Val::B(true),
                        ("failure" | "cancelled", []) => Val::B(false),
                        ("contains", [a, b]) => Val::B(
                            a.text()
                                .to_ascii_lowercase()
                                .contains(&b.text().to_ascii_lowercase()),
                        ),
                        ("startswith", [a, b]) => Val::B(
                            a.text()
                                .to_ascii_lowercase()
                                .starts_with(&b.text().to_ascii_lowercase()),
                        ),
                        _ => panic!(
                            "a function this test's evaluator doesn't model, {id}, in {:?}",
                            self.expr
                        ),
                    }
                }
                Some(Tok::Id(id)) => Val::S(self.ctx.get(&id).cloned().unwrap_or_else(|| {
                    panic!(
                        "{id}, in {:?}, is not a context this test models",
                        self.expr
                    )
                })),
                other => panic!("unexpected {other:?} in {:?}", self.expr),
            }
        }
    }

    /// Whether `cond` (absent: always) holds in the run `ctx` describes.
    fn holds(cond: Option<&str>, ctx: &BTreeMap<String, String>) -> bool {
        let Some(cond) = cond else { return true };
        let e = cond.trim();
        let e = e
            .strip_prefix("${{")
            .and_then(|x| x.strip_suffix("}}"))
            .unwrap_or(e);
        let mut p = Parser {
            toks: lex(e),
            i: 0,
            ctx,
            expr: cond,
        };
        let v = p.or();
        assert!(p.i == p.toks.len(), "trailing tokens in {cond:?}");
        v.truthy()
    }

    /// One run the job can meet.
    #[derive(Clone, Copy, Debug)]
    struct Run {
        event: &'static str,
        git_ref: &'static str,
        only: &'static str,
        hit: &'static str,
    }

    const EVENTS: [&str; 4] = ["workflow_dispatch", "push", "schedule", "pull_request"];
    const MAIN: &str = "refs/heads/main";
    const REFS: [&str; 3] = [MAIN, "refs/heads/task/TASK-M0-62", "refs/pull/557/merge"];
    const ONLY: [&str; 5] = ["wsl-register", "wsl-proofs", "win-vulkan", "wsl-cpu", ""];
    /// `cache-hit` on an exact hit, on a miss as v4 reports it, and unset.
    const HITS: [&str; 3] = ["true", "false", ""];

    fn runs() -> Vec<Run> {
        let mut out = Vec::new();
        for event in EVENTS {
            for git_ref in REFS {
                for only in ONLY {
                    // `inputs` are a dispatch's alone.
                    if event != "workflow_dispatch" && !only.is_empty() {
                        continue;
                    }
                    for hit in HITS {
                        out.push(Run {
                            event,
                            git_ref,
                            only,
                            hit,
                        });
                    }
                }
            }
        }
        out
    }

    fn ctx(run: Run, restore_id: Option<&str>) -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        m.insert("github.repository".into(), "Ma1achy/Principia".into());
        m.insert("github.actor".into(), "Ma1achy".into());
        m.insert("github.event_name".into(), run.event.into());
        m.insert("github.ref".into(), run.git_ref.into());
        m.insert(
            "github.ref_name".into(),
            run.git_ref
                .trim_start_matches("refs/heads/")
                .trim_start_matches("refs/pull/")
                .into(),
        );
        m.insert("inputs.only".into(), run.only.into());
        if let Some(id) = restore_id {
            m.insert(format!("steps.{id}.outputs.cache-hit"), run.hit.into());
        }
        m
    }

    fn hit(run: Run) -> bool {
        run.hit == "true"
    }

    fn register_dispatch_on_main(run: Run) -> bool {
        run.event == "workflow_dispatch" && run.git_ref == MAIN && run.only == "wsl-register"
    }

    // ---- The wsl-image job's steps -------------------------------------------------------------------------------------

    struct ImageJob {
        job_if: Option<String>,
        runs_on: String,
        steps: Vec<Step>,
        restore: usize,
        save: usize,
        build: usize,
        upload: usize,
    }

    fn one(steps: &[Step], what: &str, f: impl Fn(&Step) -> bool) -> usize {
        let found: Vec<usize> = (0..steps.len()).filter(|&i| f(&steps[i])).collect();
        assert!(
            found.len() == 1,
            "`{JOB}` has {} {what} steps, not one: {:?}",
            found.len(),
            found.iter().map(|&i| &steps[i].name).collect::<Vec<_>>()
        );
        found[0]
    }

    fn image_job(text: &str) -> ImageJob {
        let doc = parse(text);
        let job = &doc["jobs"][JOB];
        assert!(!job.is_badvalue(), "{WORKFLOW} has no `{JOB}` job");
        let steps = steps_of(job);
        assert!(
            !steps.iter().any(|s| s.uses.starts_with("actions/cache@")),
            "`{JOB}` has an `actions/cache@` step, which saves in every run it restores in"
        );
        let restore = one(&steps, "actions/cache/restore", |s| {
            s.uses.starts_with("actions/cache/restore@")
        });
        let save = one(&steps, "actions/cache/save", |s| {
            s.uses.starts_with("actions/cache/save@")
        });
        let build = one(&steps, "build", |s| {
            s.run
                .lines()
                .any(|l| l.trim_start().starts_with(BUILD_SCRIPT))
        });
        let upload = one(&steps, "image upload", |s| {
            s.uses.starts_with("actions/upload-artifact@")
                && s.with
                    .get("name")
                    .is_some_and(|n| n.starts_with(KEY_PREFIX))
        });
        ImageJob {
            job_if: scalar(&job["if"]),
            runs_on: scalar(&job["runs-on"]).unwrap_or_default(),
            steps,
            restore,
            save,
            build,
            upload,
        }
    }

    /// The step id and output named by a key `wsl-image-${{ steps.<id>.outputs.<out> }}`.
    fn recipe_ref(key: &str) -> (String, String) {
        let parts: Option<Vec<&str>> = key
            .strip_prefix(KEY_PREFIX)
            .and_then(|k| k.strip_prefix("${{"))
            .and_then(|k| k.strip_suffix("}}"))
            .map(|k| k.trim().split('.').collect());
        match parts.as_deref() {
            Some(["steps", id, "outputs", out]) => (id.to_string(), out.to_string()),
            _ => {
                panic!("the key {key:?} is not `{KEY_PREFIX}` and the recipe key, a step's output")
            }
        }
    }

    /// The PC's recipe key, as `wsl.ps1`'s `Get-RecipeKey` computes it: the SHA-256 of its scheme line and one line per
    /// file of `$RecipeFiles`, `<path> <sha256 of its bytes>`, each ending in `\n`.
    fn pc_recipe_key(ps: &str) -> String {
        let files_line = ps
            .lines()
            .find(|l| l.trim_start().starts_with("$RecipeFiles = @("))
            .expect("wsl.ps1 sets $RecipeFiles");
        let files: Vec<String> = files_line
            .split('\'')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect();
        assert!(!files.is_empty(), "wsl.ps1's $RecipeFiles is empty");
        let body = ps
            .split("function Get-RecipeKey {")
            .nth(1)
            .expect("wsl.ps1 has Get-RecipeKey");
        let scheme = body
            .split("@('")
            .nth(1)
            .and_then(|s| s.split('\'').next())
            .expect("Get-RecipeKey's scheme line");
        let mut text = format!("{scheme}\n");
        for f in &files {
            let bytes = std::fs::read(root().join(f)).unwrap_or_else(|e| panic!("read {f}: {e}"));
            text.push_str(&format!("{f} {:x}\n", Sha256::digest(&bytes)));
        }
        format!("{:x}", Sha256::digest(text.as_bytes()))
    }

    /// The PC's key is lowercase hex, as `sha256sum`'s, which the hosted step hashes: `Get-Sha256` lowercases
    /// `Get-FileHash`'s uppercase hash (its lines in the key), and `Get-TextSha256` formats the key's bytes `x2`. Without
    /// either, the PC's key differs from the hosted one for every recipe. Off Windows there is no PowerShell to run them,
    /// so their lines are read.
    fn check_pc_key_is_lowercase_hex(ps: &str) {
        let body = |name: &str| -> String {
            let start = ps
                .find(&format!("function {name}("))
                .unwrap_or_else(|| panic!("wsl.ps1 has no {name}"));
            let rest = &ps[start..];
            let end = rest
                .find("\n}")
                .unwrap_or_else(|| panic!("{name} has no end"));
            rest[..end].to_owned()
        };
        let file = body("Get-Sha256");
        assert!(
        file.contains("Get-FileHash -Algorithm SHA256") && file.contains(".Hash.ToLowerInvariant()"),
        "wsl.ps1's Get-Sha256 does not lowercase Get-FileHash's hash, so the PC's recipe lines are not the hosted \
         step's `sha256sum` lines: {file:?}"
    );
        let text = body("Get-TextSha256");
        assert!(
        text.contains("ToString('x2')"),
        "wsl.ps1's Get-TextSha256 does not format the key as lowercase hex (`x2`), so the PC's key is not the \
         hosted one: {text:?}"
    );
        assert!(
        text.contains("[Text.Encoding]::UTF8.GetBytes((($Lines -join \"`n\") + \"`n\"))"),
        "wsl.ps1's Get-TextSha256 does not hash its lines as `echo` writes them, each ending in a newline: {text:?}"
    );
    }

    #[test]
    fn qa_m0_62_the_pc_s_recipe_key_is_lowercase_hex() {
        check_pc_key_is_lowercase_hex(&read(PS_SCRIPT));
    }

    negative_control!(
        qa_m0_62_the_pc_s_recipe_key_is_lowercase_hex,
        "Get-Sha256 without its lowercasing, so each recipe line carries an uppercase hash",
        expected = "Get-Sha256 does not lowercase",
        check_pc_key_is_lowercase_hex(
            &read(PS_SCRIPT).replace(".Hash.ToLowerInvariant()", ".Hash")
        )
    );

    #[cfg(feature = "controls")]
    mod lowercase_controls {
        use super::*;

        mod an_uppercase_key {
            use super::*;
            negative_control!(
                qa_m0_62_the_pc_s_recipe_key_is_lowercase_hex,
                "Get-TextSha256 formatting the key `X2`, uppercase",
                expected = "does not format the key as lowercase hex",
                check_pc_key_is_lowercase_hex(
                    &read(PS_SCRIPT).replace("ToString('x2')", "ToString('X2')")
                )
            );
        }

        mod no_last_newline {
            use super::*;
            negative_control!(
                qa_m0_62_the_pc_s_recipe_key_is_lowercase_hex,
                "Get-TextSha256 without the last line's newline",
                expected = "does not hash its lines as `echo` writes them",
                check_pc_key_is_lowercase_hex(
                    &read(PS_SCRIPT)
                        .replace("(($Lines -join \"`n\") + \"`n\")", "($Lines -join \"`n\")")
                )
            );
        }
    }

    static RUN_NO: AtomicUsize = AtomicUsize::new(0);

    /// Runs a step's `run:` in bash as GitHub runs it (`bash --noprofile --norc -eo pipefail`), at the repository's root,
    /// and returns what it wrote to `$GITHUB_OUTPUT`.
    fn run_step_outputs(script: &str) -> BTreeMap<String, String> {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "qa_m0_62_{}_{}",
            std::process::id(),
            RUN_NO.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("step.sh");
        let output = dir.join("output");
        std::fs::write(&path, script).unwrap();
        std::fs::write(&output, "").unwrap();
        let out = Command::new("bash")
            .args(["--noprofile", "--norc", "-eo", "pipefail"])
            .arg(&path)
            .env("GITHUB_OUTPUT", &output)
            .current_dir(root())
            .timed_output()
            .expect("run the recipe step in bash");
        assert!(
            out.status.success(),
            "the recipe step failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = std::fs::read_to_string(&output).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        text.lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect()
    }

    /// R-1004's (4): the job restores `wsl-image-<recipe key>` in every run, the key the PC's cache on E: uses.
    fn check_restore(text: &str, ps: &str) {
        let j = image_job(text);
        assert!(
            j.runs_on.starts_with("ubuntu-"),
            "`{JOB}` is not the hosted job (runs-on {:?})",
            j.runs_on
        );
        let restore = &j.steps[j.restore];
        let save = &j.steps[j.save];
        let key = restore.with.get("key").cloned().unwrap_or_default();
        assert!(
            !restore.with.contains_key("restore-keys"),
            "`{JOB}` restores with restore keys, {:?}: another recipe's image is never this one's",
            restore.with["restore-keys"]
        );
        let (id, out) = recipe_ref(&key);
        assert_eq!(
            save.with.get("key"),
            Some(&key),
            "`{JOB}` saves another key than it restores"
        );
        let recipe = j
            .steps
            .iter()
            .position(|s| s.id.as_deref() == Some(id.as_str()))
            .unwrap_or_else(|| panic!("no step of `{JOB}` has the id {id:?} its key names"));
        assert!(
            recipe < j.restore,
            "`{JOB}` computes the recipe key after it restores"
        );
        let outputs = run_step_outputs(&j.steps[recipe].run);
        let got = outputs
            .get(&out)
            .unwrap_or_else(|| panic!("the recipe step wrote no `{out}` output: {outputs:?}"));
        let want = pc_recipe_key(ps);
        assert_eq!(
        got, &want,
        "the key's recipe part is {got}, the PC's recipe key (wsl.ps1's Get-RecipeKey) is {want}"
    );
        let mut ran = false;
        for run in runs() {
            let c = ctx(run, None);
            if !holds(j.job_if.as_deref(), &c) {
                continue;
            }
            ran = true;
            assert!(
                holds(restore.cond.as_deref(), &c),
                "`{JOB}` does not restore in every run: not in {run:?} (if: {:?})",
                restore.cond
            );
        }
        assert!(ran, "`{JOB}` runs in none of the runs modelled");
    }

    /// Built only on a miss; for `wsl-proofs`, always (proof 5, R-1004's (i)).
    fn check_build(text: &str) {
        let j = image_job(text);
        let restore_id = j.steps[j.restore].id.clone();
        assert!(
            restore_id.is_some(),
            "`{JOB}`'s restore has no id, so no step can read whether it hit"
        );
        assert!(j.restore < j.build, "`{JOB}` builds before it restores");
        let build = &j.steps[j.build];
        let mut proofs = false;
        let mut register = false;
        for run in runs() {
            let c = ctx(run, restore_id.as_deref());
            if !holds(j.job_if.as_deref(), &c) {
                continue;
            }
            proofs |= run.only == "wsl-proofs";
            register |= run.only == "wsl-register";
            let builds = holds(build.cond.as_deref(), &c);
            if run.only == "wsl-proofs" {
                assert!(
                builds,
                "wsl-proofs does not rebuild the image in {run:?}: proof 5 is this run's rebuild (R-1004's (i))"
            );
            } else if hit(run) {
                assert!(!builds, "`{JOB}` builds on a hit, in {run:?}");
            } else {
                assert!(builds, "`{JOB}` does not build on a miss, in {run:?}");
            }
        }
        assert!(
            proofs && register,
            "`{JOB}` doesn't run for both wsl-register and wsl-proofs"
        );
        let doc = parse(text);
        for needer in ["wsl-register", "wsl-proofs"] {
            let needs = &doc["jobs"][needer]["needs"];
            let names: Vec<String> = match needs {
                Yaml::Array(a) => a.iter().filter_map(scalar).collect(),
                other => scalar(other).into_iter().collect(),
            };
            assert!(
                names.iter().any(|n| n == JOB),
                "`{needer}` does not need `{JOB}`, this run's image"
            );
        }
    }

    /// Saved only from a `wsl-register` dispatch on `main`, after the build, the restored key and path; the one Actions
    /// cache in the file.
    fn check_save(text: &str) {
        let j = image_job(text);
        let restore_id = j.steps[j.restore].id.clone();
        let save = &j.steps[j.save];
        assert!(j.build < j.save, "`{JOB}` saves before it builds");
        assert_eq!(
            save.with.get("path"),
            j.steps[j.restore].with.get("path"),
            "`{JOB}` saves another path than it restores"
        );
        let mut saved = false;
        for run in runs() {
            let c = ctx(run, restore_id.as_deref());
            if !holds(j.job_if.as_deref(), &c) {
                continue;
            }
            let saves = holds(save.cond.as_deref(), &c);
            if saves {
                assert!(
                register_dispatch_on_main(run),
                "`{JOB}` saves in a {} run on {} for {:?}: only a wsl-register dispatch on main saves (R-1004)",
                run.event,
                run.git_ref,
                run.only
            );
            }
            if register_dispatch_on_main(run) && !hit(run) {
                assert!(
                saves,
                "`{JOB}` does not save the build of a wsl-register dispatch on main on a miss ({run:?})"
            );
                saved = true;
            }
        }
        assert!(
            saved,
            "`{JOB}` never runs in a wsl-register dispatch on main"
        );
        let doc = parse(text);
        for (id, job) in doc["jobs"].as_hash().expect("jobs") {
            let id = scalar(id).unwrap_or_default();
            if id == JOB {
                continue;
            }
            if job["steps"].as_vec().is_none() {
                continue;
            }
            for s in steps_of(job) {
                assert!(
                !is_cache(&s),
                "`{id}` has an Actions cache step ({}): `{JOB}`'s is the one Actions cache in {WORKFLOW}",
                s.uses
            );
            }
        }
    }

    /// Uploaded as now: in every run, the cached path, after the build.
    fn check_upload(text: &str) {
        let j = image_job(text);
        let restore_id = j.steps[j.restore].id.clone();
        let upload = &j.steps[j.upload];
        assert!(j.build < j.upload, "`{JOB}` uploads before it builds");
        let path = j.steps[j.restore]
            .with
            .get("path")
            .cloned()
            .unwrap_or_default();
        assert!(!path.trim().is_empty(), "`{JOB}` restores no path");
        assert_eq!(
            upload.with.get("path"),
            Some(&path),
            "`{JOB}` uploads another path than it caches"
        );
        let built = path.replace("${{ runner.temp }}", "$RUNNER_TEMP");
        assert!(
            j.steps[j.build]
                .run
                .contains(&format!("{BUILD_SCRIPT} \"{built}\"")),
            "`{JOB}` builds somewhere other than the cached path {path:?}"
        );
        for run in runs() {
            let c = ctx(run, restore_id.as_deref());
            if !holds(j.job_if.as_deref(), &c) {
                continue;
            }
            assert!(
                holds(upload.cond.as_deref(), &c),
                "`{JOB}` does not upload the image in {run:?}"
            );
        }
    }

    // ---- No credential on the PC ---------------------------------------------------------------------------------------

    fn hosted(runs_on: &Yaml) -> bool {
        scalar(runs_on).is_some_and(|r| {
            ["ubuntu-", "macos-", "windows-"]
                .iter()
                .any(|p| r.starts_with(p))
                && !r.contains("${{")
        })
    }

    fn only_contents_read(p: &Yaml) -> bool {
        p.as_hash().is_some_and(|h| {
            h.len() == 1
                && h.get(&Yaml::String("contents".into())) == Some(&Yaml::String("read".into()))
        })
    }

    /// Every string in `y`, keys included, with the key path that leads to it.
    fn walk<'a>(y: &'a Yaml, at: &str, out: &mut Vec<(String, &'a str)>) {
        match y {
            Yaml::String(s) => out.push((at.to_owned(), s)),
            Yaml::Array(a) => {
                for (i, v) in a.iter().enumerate() {
                    walk(v, &format!("{at}[{i}]"), out);
                }
            }
            Yaml::Hash(h) => {
                for (key, v) in h {
                    let k = scalar(key).unwrap_or_default();
                    let here = format!("{at}.{k}");
                    if let Yaml::String(ks) = key {
                        out.push((format!("{here} (key)"), ks.as_str()));
                    }
                    walk(v, &here, out);
                }
            }
            _ => {}
        }
    }

    fn check_no_credential(files: &[(String, String)]) {
        let mut seen = 0;
        for (file, text) in files {
            let doc = parse(text);
            let Some(jobs) = doc["jobs"].as_hash() else {
                continue;
            };
            let self_hosted: Vec<(String, &Yaml)> = jobs
                .iter()
                .filter(|(_, j)| !hosted(&j["runs-on"]) && !j["runs-on"].is_badvalue())
                .map(|(k, j)| (scalar(k).unwrap_or_default(), j))
                .collect();
            if self_hosted.is_empty() {
                continue;
            }
            assert!(
            only_contents_read(&doc["permissions"]),
            "{file}, which has a self-hosted job, grants workflow permissions other than `contents: read` alone: {:?}",
            doc["permissions"]
        );
            let mut strings = Vec::new();
            walk(&doc["env"], &format!("{file} env"), &mut strings);
            walk(&doc["defaults"], &format!("{file} defaults"), &mut strings);
            for (id, job) in &self_hosted {
                seen += 1;
                let at = format!("{file} job `{id}`");
                assert!(
                    job["permissions"].is_badvalue() || only_contents_read(&job["permissions"]),
                    "{at}, on the PC, is given permissions {:?}: no credential on the PC (R-1004)",
                    job["permissions"]
                );
                assert!(
                    job["secrets"].is_badvalue(),
                    "{at}, on the PC, is passed secrets: no credential on the PC (R-1004)"
                );
                walk(job, &at, &mut strings);
                if let Some(steps) = job["steps"].as_vec() {
                    for s in steps {
                        let uses = scalar(&s["uses"]).unwrap_or_default();
                        if uses.starts_with("actions/checkout@") {
                            assert!(
                            scalar(&s["with"]["persist-credentials"]).as_deref() == Some("false"),
                            "{at}: a checkout persists its credentials in the PC's .git/config: no credential on the PC (R-1004)"
                        );
                        }
                    }
                }
            }
            for (at, s) in strings {
                let lower = s.to_ascii_lowercase();
                let key = at.ends_with("(key)");
                assert!(
                    !(lower.contains("secrets.")
                        || lower.contains("github.token")
                        || s.contains("GITHUB_TOKEN")
                        || (key && lower.contains("token"))),
                    "{at}: {s:?} puts a credential on the PC (R-1004: \"No credential on the PC\")"
                );
            }
        }
        assert!(seen > 0, "no self-hosted job found: the parser read none");
    }

    // ---- Tests ---------------------------------------------------------------------------------------------------------

    #[test]
    fn qa_m0_62_wsl_image_restores_the_pc_s_recipe_key_in_every_run() {
        check_restore(&win_gpu(), &read(PS_SCRIPT));
    }

    negative_control!(
        qa_m0_62_wsl_image_restores_the_pc_s_recipe_key_in_every_run,
        "the cache keyed on the commit, not the recipe",
        expected = "is not `wsl-image-` and the recipe key",
        check_restore(
            &edited(
                &win_gpu(),
                "key: wsl-image-${{ steps.recipe.outputs.key }}",
                "key: wsl-image-${{ github.sha }}"
            ),
            &read(PS_SCRIPT)
        )
    );

    #[cfg(feature = "controls")]
    mod recipe_controls {
        use super::*;

        mod a_key_named_for_another_cache {
            use super::*;
            negative_control!(
                qa_m0_62_wsl_image_restores_the_pc_s_recipe_key_in_every_run,
                "the cache keyed `wsl-` and the recipe, not `wsl-image-`",
                expected = "is not `wsl-image-` and the recipe key",
                check_restore(
                    &edited(
                        &win_gpu(),
                        "key: wsl-image-${{ steps.recipe.outputs.key }}",
                        "key: wsl-${{ steps.recipe.outputs.key }}"
                    ),
                    &read(PS_SCRIPT)
                )
            );
        }

        mod a_recipe_without_the_toolchain {
            use super::*;
            negative_control!(
                qa_m0_62_wsl_image_restores_the_pc_s_recipe_key_in_every_run,
                "the recipe key computed without rust-toolchain.toml, so not the PC's",
                expected = "the PC's recipe key",
                check_restore(
                    &edited(
                        &win_gpu(),
                        " scripts/wsl/manifest.sha256 rust-toolchain.toml)",
                        " scripts/wsl/manifest.sha256)"
                    ),
                    &read(PS_SCRIPT)
                )
            );
        }

        mod a_recipe_in_another_order {
            use super::*;
            negative_control!(
                qa_m0_62_wsl_image_restores_the_pc_s_recipe_key_in_every_run,
                "the recipe's files hashed in another order than the PC's",
                expected = "the PC's recipe key",
                check_restore(
                    &edited(
                        &win_gpu(),
                        "files=(scripts/wsl/build-image.sh scripts/wsl/manifest.sh ",
                        "files=(scripts/wsl/manifest.sh scripts/wsl/build-image.sh "
                    ),
                    &read(PS_SCRIPT)
                )
            );
        }

        mod another_scheme_line {
            use super::*;
            negative_control!(
                qa_m0_62_wsl_image_restores_the_pc_s_recipe_key_in_every_run,
                "the recipe key's scheme line changed here and not on the PC",
                expected = "the PC's recipe key",
                check_restore(
                    &edited(
                        &win_gpu(),
                        "echo 'principia-wsl recipe 1'",
                        "echo 'principia-wsl recipe 2'"
                    ),
                    &read(PS_SCRIPT)
                )
            );
        }

        mod a_restore_on_main_alone {
            use super::*;
            negative_control!(
            qa_m0_62_wsl_image_restores_the_pc_s_recipe_key_in_every_run,
        "the restore limited to `main`, so another branch's dispatch always builds",
        expected = "does not restore in every run",
        check_restore(
            &edited(
                &win_gpu(),
                "        id: cache\n        uses: actions/cache/restore@",
                "        id: cache\n        if: github.ref == 'refs/heads/main'\n        uses: actions/cache/restore@"
            ),
            &read(PS_SCRIPT)
        )
    );
        }

        mod a_restore_key {
            use super::*;
            negative_control!(
            qa_m0_62_wsl_image_restores_the_pc_s_recipe_key_in_every_run,
        "a restore key that admits another recipe's image",
        expected = "restores with restore keys",
        check_restore(
            &edited(
                &win_gpu(),
                "        uses: actions/cache/restore@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0\n        with:\n          path: ${{ runner.temp }}/wsl-image\n          key: wsl-image-${{ steps.recipe.outputs.key }}\n",
                "        uses: actions/cache/restore@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0\n        with:\n          path: ${{ runner.temp }}/wsl-image\n          key: wsl-image-${{ steps.recipe.outputs.key }}\n          restore-keys: wsl-image-\n"
            ),
            &read(PS_SCRIPT)
        )
    );
        }
    }

    #[cfg(feature = "controls")]
    const BUILD_IF: &str =
        "        if: steps.cache.outputs.cache-hit != 'true' || inputs.only == 'wsl-proofs'\n";

    #[test]
    fn qa_m0_62_wsl_image_builds_only_on_a_miss_and_always_for_wsl_proofs() {
        check_build(&win_gpu());
    }

    negative_control!(
        qa_m0_62_wsl_image_builds_only_on_a_miss_and_always_for_wsl_proofs,
        "the build unconditioned, as before R-1004",
        expected = "builds on a hit",
        check_build(&edited(&win_gpu(), BUILD_IF, ""))
    );

    #[cfg(feature = "controls")]
    mod build_controls {
        use super::*;

        mod proofs_skip_the_rebuild_on_a_hit {
            use super::*;
            negative_control!(
                qa_m0_62_wsl_image_builds_only_on_a_miss_and_always_for_wsl_proofs,
                "the build on a miss alone, so wsl-proofs takes the cached image on a hit",
                expected = "wsl-proofs does not rebuild the image",
                check_build(&edited(
                    &win_gpu(),
                    BUILD_IF,
                    "        if: steps.cache.outputs.cache-hit != 'true'\n"
                ))
            );
        }

        mod a_build_on_a_hit_alone {
            use super::*;
            negative_control!(
            qa_m0_62_wsl_image_builds_only_on_a_miss_and_always_for_wsl_proofs,
            "the build for wsl-proofs alone, so a register dispatch's miss uploads nothing built",
            expected = "does not build on a miss",
            check_build(&edited(
                &win_gpu(),
                BUILD_IF,
                "        if: inputs.only == 'wsl-proofs'\n"
            ))
        );
        }
    }

    #[cfg(feature = "controls")]
    const SAVE_IF: &str = "        if: github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main' && inputs.only == 'wsl-register' && steps.cache.outputs.cache-hit != 'true'\n";
    #[cfg(feature = "controls")]
    const JOB_IF: &str = "    if: github.repository == 'Ma1achy/Principia' && github.actor == 'Ma1achy' && github.event_name == 'workflow_dispatch' && (inputs.only == 'wsl-register' || inputs.only == 'wsl-proofs')\n";
    #[cfg(feature = "controls")]
    const SAVE_STEP: &str = "      - name: Keep the build in the Actions cache\n";

    #[test]
    fn qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main() {
        check_save(&win_gpu());
    }

    negative_control!(
    qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main,
    "the job run on pull requests too, and its save not limited to the dispatch",
    expected = "saves in a pull_request run",
    check_save(&edited(
        &edited(
            &win_gpu(),
            JOB_IF,
            "    if: github.event_name == 'pull_request' || (github.repository == 'Ma1achy/Principia' && github.actor == 'Ma1achy' && github.event_name == 'workflow_dispatch' && (inputs.only == 'wsl-register' || inputs.only == 'wsl-proofs'))\n"
        ),
        SAVE_IF,
        "        if: ((github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main' && inputs.only == 'wsl-register') || github.event_name == 'pull_request') && steps.cache.outputs.cache-hit != 'true'\n"
    ))
);

    #[cfg(feature = "controls")]
    mod save_controls {
        use super::*;

        mod a_save_on_a_push_to_another_branch {
            use super::*;
            negative_control!(
            qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main,
        "the job run on pushes too, and its save on any miss",
        expected = "saves in a push run on refs/heads/task/",
        check_save(&edited(
            &edited(
                &win_gpu(),
                JOB_IF,
                "    if: github.event_name == 'push' || (github.repository == 'Ma1achy/Principia' && github.actor == 'Ma1achy' && github.event_name == 'workflow_dispatch' && (inputs.only == 'wsl-register' || inputs.only == 'wsl-proofs'))\n"
            ),
            SAVE_IF,
            "        if: ((github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main' && inputs.only == 'wsl-register') || (github.event_name == 'push' && github.ref != 'refs/heads/main')) && steps.cache.outputs.cache-hit != 'true'\n"
        ))
    );
        }

        mod a_save_from_another_branch_s_dispatch {
            use super::*;
            negative_control!(
            qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main,
        "the save's `main` term dropped",
        expected = "saves in a workflow_dispatch run on refs/heads/task/",
        check_save(&edited(
            &win_gpu(),
            SAVE_IF,
            "        if: github.event_name == 'workflow_dispatch' && inputs.only == 'wsl-register' && steps.cache.outputs.cache-hit != 'true'\n"
        ))
    );
        }

        mod a_save_from_wsl_proofs {
            use super::*;
            negative_control!(
            qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main,
        "the save's `wsl-register` term dropped, so a wsl-proofs dispatch saves",
        expected = "saves in a workflow_dispatch run on refs/heads/main for \"wsl-proofs\"",
        check_save(&edited(
            &win_gpu(),
            SAVE_IF,
            "        if: github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main' && steps.cache.outputs.cache-hit != 'true'\n"
        ))
    );
        }

        mod a_save_never_run {
            use super::*;
            negative_control!(
            qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main,
        "the save conditioned on a hit, so a miss is never kept",
        expected = "does not save the build of a wsl-register dispatch on main",
        check_save(&edited(
            &win_gpu(),
            SAVE_IF,
            "        if: github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main' && inputs.only == 'wsl-register' && steps.cache.outputs.cache-hit == 'true'\n"
        ))
    );
        }

        mod no_save_step {
            use super::*;
            negative_control!(
                qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main,
                "the save step removed, so nothing is kept",
                expected = "actions/cache/save steps, not one",
                check_save(&{
                    let text = win_gpu();
                    let start = text.find(SAVE_STEP).unwrap();
                    let end = text[start..].find("      - name: The image\n").unwrap() + start;
                    format!("{}{}", &text[..start], &text[end..])
                })
            );
        }

        mod a_save_of_another_path {
            use super::*;
            negative_control!(
            qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main,
        "the save of the runner's whole temp directory",
        expected = "saves another path than it restores",
        check_save(&edited(
            &win_gpu(),
            "        uses: actions/cache/save@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0\n        with:\n          path: ${{ runner.temp }}/wsl-image\n",
            "        uses: actions/cache/save@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0\n        with:\n          path: ${{ runner.temp }}\n"
        ))
    );
        }

        mod a_save_before_the_build {
            use super::*;
            negative_control!(
                qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main,
                "the save moved ahead of the build, saving an empty directory",
                expected = "saves before it builds",
                check_save(&{
                    let text = win_gpu();
                    let build_start = text
                        .find("      - name: scripts/wsl/build-image.sh\n")
                        .unwrap();
                    let save_start = text.find(SAVE_STEP).unwrap();
                    let save_end = text[save_start..]
                        .find("      - name: The image\n")
                        .unwrap()
                        + save_start;
                    let save = &text[save_start..save_end];
                    format!(
                        "{}{}{}{}",
                        &text[..build_start],
                        save,
                        &text[build_start..save_start],
                        &text[save_end..]
                    )
                })
            );
        }

        mod a_second_cache_on_the_pc {
            use super::*;
            negative_control!(
            qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main,
        "wsl-register, on the PC, given an Actions cache step of the image",
        expected = "`wsl-register` has an Actions cache step",
        check_save(&edited(
            &win_gpu(),
            "      - name: The image cache on E:, there and writable\n",
            "      - name: The image, from the Actions cache\n        uses: actions/cache/restore@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0\n        with:\n          path: ${{ runner.temp }}/wsl-image\n          key: wsl-image-x\n      - name: The image cache on E:, there and writable\n"
        ))
    );
        }
    }

    #[test]
    fn qa_m0_62_wsl_image_uploads_the_image_in_every_run() {
        check_upload(&win_gpu());
    }

    negative_control!(
    qa_m0_62_wsl_image_uploads_the_image_in_every_run,
    "the upload on a miss alone, so a hit gives the PC no image",
    expected = "does not upload the image",
    check_upload(&edited(
        &win_gpu(),
        "      - name: The image\n        uses: actions/upload-artifact@",
        "      - name: The image\n        if: steps.cache.outputs.cache-hit != 'true'\n        uses: actions/upload-artifact@"
    ))
);

    #[test]
    fn qa_m0_62_no_self_hosted_job_holds_a_credential() {
        check_no_credential(&workflows());
    }

    #[cfg(feature = "controls")]
    const REGISTER_HEAD: &str =
    "    needs: [wsl-image]\n    runs-on: [self-hosted, windows, nvidia]\n    timeout-minutes: 95\n";

    negative_control!(
    qa_m0_62_no_self_hosted_job_holds_a_credential,
    "wsl-register given `actions: read`, to download another run's image",
    expected = "job `wsl-register`, on the PC, is given permissions",
    check_no_credential(&files_edited(
        REGISTER_HEAD,
        "    needs: [wsl-image]\n    runs-on: [self-hosted, windows, nvidia]\n    timeout-minutes: 95\n    permissions:\n      contents: read\n      actions: read\n"
    ))
);

    #[cfg(feature = "controls")]
    mod credential_controls {
        use super::*;

        mod a_workflow_permission {
            use super::*;
            negative_control!(
                qa_m0_62_no_self_hosted_job_holds_a_credential,
                "win-gpu.yml granting `actions: read` to every job",
                expected = "grants workflow permissions other than `contents: read` alone",
                check_no_credential(&files_edited(
                    "permissions:\n  contents: read\n",
                    "permissions:\n  contents: read\n  actions: read\n"
                ))
            );
        }

        mod a_token_input {
            use super::*;
            negative_control!(
            qa_m0_62_no_self_hosted_job_holds_a_credential,
        "wsl-register's download given the run's token",
        expected = "puts a credential on the PC",
        check_no_credential(&files_edited(
            "          name: wsl-image-${{ github.run_id }}\n          path: ${{ runner.temp }}/wsl-image\n      - name: Check this run's image\n",
            "          name: wsl-image-${{ github.run_id }}\n          path: ${{ runner.temp }}/wsl-image\n          github-token: ${{ github.token }}\n      - name: Check this run's image\n"
        ))
    );
        }

        mod a_secret_in_the_env {
            use super::*;
            negative_control!(
            qa_m0_62_no_self_hosted_job_holds_a_credential,
        "a secret in a self-hosted step's environment",
        expected = "puts a credential on the PC",
        check_no_credential(&files_edited(
            "        env:\n          WSL_IMAGE: ${{ runner.temp }}/wsl-image\n",
            "        env:\n          WSL_IMAGE: ${{ runner.temp }}/wsl-image\n          PC_KEY: ${{ secrets.PC_KEY }}\n"
        ))
    );
        }

        mod a_token_named_variable {
            use super::*;
            negative_control!(
            qa_m0_62_no_self_hosted_job_holds_a_credential,
        "a self-hosted step's environment naming a token, whatever its value",
        expected = "puts a credential on the PC",
        check_no_credential(&files_edited(
            "        env:\n          WSL_IMAGE: ${{ runner.temp }}/wsl-image\n",
            "        env:\n          WSL_IMAGE: ${{ runner.temp }}/wsl-image\n          GH_TOKEN: x\n"
        ))
    );
        }

        mod a_persisted_checkout {
            use super::*;
            negative_control!(
            qa_m0_62_no_self_hosted_job_holds_a_credential,
        "a self-hosted job's checkout keeping its token in .git/config",
        expected = "a checkout persists its credentials",
        check_no_credential(&files_edited(
            "          persist-credentials: false\n          fetch-depth: 1\n          clean: true\n",
            "          persist-credentials: true\n          fetch-depth: 1\n          clean: true\n"
        ))
    );
        }
    }
}

mod image_cache {
    //! QA's tests for PR #509, the PC's cache of the WSL2 image, written from the owner's words of 12 Nov 2026 ("Cache the
    //! verified image on E:, filed by SHA-256. Register from the cache when the expected hash is present; download only
    //! otherwise. Always check length + SHA-256 against the current run's expected values before registering; never trust a
    //! cached file by name. Keep at most the current and previous image." ... "key the image on the recipe (build script +
    //! Ubuntu snapshot date)" ... "within the runner rules: no secrets, no new triggers, E: only") and the brief's Phase B
    //! (the cache at `E:\runner-tools\wsl-cache\`, made by the owner), not from how the change is built:
    //!
    //! - the image is never registered without the length and SHA-256 check on the cached copy;
    //! - the cache keeps at most two images and deletes nothing else;
    //! - the job fails, naming the folder, when `E:\runner-tools\wsl-cache\` is missing, before anything is written;
    //! - every write the cache makes is under E:;
    //! - the recipe key changes when any input of the build changes;
    //! - no self-hosted job has a `pull_request` trigger or a token.
    //!
    //! Off Windows there is no PowerShell, so `.github/scripts/wsl.ps1`, `scripts/wsl/build-image.sh` and the workflows
    //! are read as text and YAML. The cache's name filter is evaluated, not compared as text: a small reader of the regular
    //! expressions PowerShell's `-match` takes, run over names the cache does and doesn't make. Each test has its negative
    //! controls (R-176): an edited copy that breaks the guarantee, which the same check must reject.

    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    use validation::negative_control;
    use yaml_rust2::{Yaml, YamlLoader};

    const WORKFLOW: &str = ".github/workflows/win-gpu.yml";
    const WORKFLOWS: &str = ".github/workflows";
    const PS: &str = ".github/scripts/wsl.ps1";
    const BUILD: &str = "scripts/wsl/build-image.sh";
    /// The folder the brief names, which the owner makes on the PC.
    const CACHE_DIR: &str = r"E:\runner-tools\wsl-cache";

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn read(rel: &str) -> String {
        std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }

    fn parse(text: &str) -> Yaml {
        YamlLoader::load_from_str(text)
            .expect("the workflow parses")
            .remove(0)
    }

    /// `text` with `from` replaced by `to`, once; the edit's target must be there.
    #[cfg(feature = "controls")]
    fn edited(text: &str, from: &str, to: &str) -> String {
        assert!(
            text.contains(from),
            "qa control: the edit's target is gone: {from}"
        );
        text.replacen(from, to, 1)
    }

    /// `text` without the first line containing `needle`; the line must be there.
    #[cfg(feature = "controls")]
    fn without_line(text: &str, needle: &str) -> String {
        let at = text
            .find(needle)
            .unwrap_or_else(|| panic!("qa control: the line is gone: {needle}"));
        let start = text[..at].rfind('\n').map_or(0, |s| s + 1);
        let end = text[at..].find('\n').map_or(text.len(), |e| at + e + 1);
        format!("{}{}", &text[..start], &text[end..])
    }

    // ---- Reading wsl.ps1 ----------------------------------------------------------------------------------------------

    /// The block opened by the line starting `header` (indentation included) through the `}` closing it at the same
    /// indentation.
    fn block<'a>(script: &'a str, header: &str) -> &'a str {
        let start = script
            .match_indices(header)
            .map(|(i, _)| i)
            .find(|&i| i == 0 || script.as_bytes()[i - 1] == b'\n')
            .unwrap_or_else(|| panic!("{PS} has no block `{header}`"));
        let indent = header.len() - header.trim_start().len();
        let close = format!("\n{}}}\n", " ".repeat(indent));
        let rest = &script[start..];
        let end = rest
            .find(&close)
            .unwrap_or_else(|| panic!("{PS}: `{header}` never closes"));
        &rest[..end + close.len()]
    }

    fn function<'a>(script: &'a str, name: &str) -> &'a str {
        for open in [format!("function {name} "), format!("function {name}(")] {
            if script.contains(&format!("\n{open}")) {
                return block(script, &open);
            }
        }
        panic!("{PS} has no function {name}")
    }

    fn arm<'a>(script: &'a str, verb: &str) -> &'a str {
        block(script, &format!("    '{verb}' {{"))
    }

    /// The code lines of `text`, indentation kept, without blank lines and comments.
    fn code(text: &str) -> Vec<&str> {
        text.lines()
            .filter(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with('#')
            })
            .collect()
    }

    fn indent(line: &str) -> usize {
        line.len() - line.trim_start().len()
    }

    /// The variables a piece of PowerShell names, in order: `$name`, `${name}`, `$env:NAME`; a property access ends the
    /// name.
    fn variables(text: &str) -> Vec<String> {
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'$' {
                if bytes.get(i + 1) == Some(&b'{') {
                    if let Some(e) = text[i + 2..].find('}') {
                        out.push(text[i + 2..i + 2 + e].to_string());
                        i += e + 3;
                        continue;
                    }
                }
                let name: String = text[i + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == ':')
                    .collect();
                if !name.is_empty() {
                    i += name.len();
                    out.push(name);
                }
            }
            i += 1;
        }
        out
    }

    /// The right-hand sides of the assignments to `$name` among `lines` (a property assignment isn't one).
    fn assignments<'a>(lines: &[&'a str], name: &str) -> Vec<&'a str> {
        let lead = format!("${name} = ");
        lines
            .iter()
            .filter_map(|l| l.trim().strip_prefix(lead.as_str()))
            .collect()
    }

    // ---- 1. Never registered without the length and SHA-256 check on the cached copy -----------------------------------

    /// `register` imports a tarball from a folder whose path is the cache's, and checks that folder with `Assert-Image`,
    /// unconditionally, after anything puts the image there and before the import; `Assert-Image` fails on a length or a
    /// SHA-256 that isn't the recorded one; `Fail` ends the script non-zero; and nothing else imports a distro.
    fn check_checked(script: &str) {
        let imports = code(script)
            .iter()
            .filter(|l| l.contains("wsl.exe --import"))
            .count();
        assert_eq!(
            imports, 1,
            "wsl.ps1 imports a distro in more than one place"
        );

        let reg = arm(script, "register");
        let lines = code(reg);
        let top = indent(lines[0]) + 4;
        let at = lines
            .iter()
            .position(|l| l.contains("wsl.exe --import"))
            .expect("register imports the distro");
        let toks: Vec<&str> = lines[at].split_whitespace().collect();
        let flag = toks
            .iter()
            .position(|t| *t == "--import")
            .expect("--import");
        let tarball = toks
            .get(flag + 3)
            .and_then(|t| t.strip_prefix('$'))
            .expect("register imports a tarball named by a variable");
        let before = &lines[..at];
        let set = assignments(before, tarball);
        let folder = match set.as_slice() {
            [rhs] => rhs
                .strip_prefix("Join-Path ")
                .and_then(|r| variables(r).into_iter().next()),
            _ => None,
        };
        let from_cache = folder.as_deref().is_some_and(|f| {
            matches!(assignments(before, f).as_slice(),
            [rhs] if variables(rhs).first().map(String::as_str) == Some("CacheRoot"))
        });
        assert!(
            from_cache,
            "register imports a tarball from outside the cache: ${tarball} = {set:?}"
        );
        let folder = folder.expect("the folder");

        let placed = before
            .iter()
            .rposition(|l| {
                let t = l.trim();
                ["Save-Image", "Move-Item", "Copy-Item", "Rename-Item"]
                    .iter()
                    .any(|w| t.contains(w))
            })
            .map_or(0, |p| p + 1);
        let check = format!("Assert-Image ${folder}");
        let checked = (placed..at).any(|p| {
            indent(lines[p]) == top
                && lines[p].trim() == check
                && lines[p + 1..at].iter().all(|l| {
                    let t = l.trim();
                    !t.starts_with(&format!("${folder} = "))
                        && !t.starts_with(&format!("${tarball} = "))
                        && !["Save-Image", "Move-Item", "Copy-Item", "Rename-Item"]
                            .iter()
                            .any(|w| t.contains(w))
                })
        });
        assert!(
        checked,
        "register imports the cached image without checking it, unconditionally, after it is cached and before the import"
    );

        // The check itself: the length and the SHA-256 against what was recorded, each a failure when it differs.
        let body = code(function(script, "Assert-Image"));
        let rhs_of = |v: &str| assignments(&body, v).join(" ");
        let fails: Vec<Vec<String>> = body
            .iter()
            .filter(|l| l.contains("Fail ") && l.trim_start().starts_with("if ("))
            .map(|l| {
                let cond = &l[l.find("if (").expect("if") + 4..l.find(") {").unwrap_or(l.len())];
                variables(cond)
            })
            .collect();
        let compares = |a: &[&str], b: &[&str]| {
            fails.iter().any(|vars| {
                let has = |needles: &[&str]| {
                    vars.iter()
                        .any(|v| needles.iter().any(|n| rhs_of(v).contains(n)))
                };
                has(a) && has(b)
            })
        };
        assert!(
            compares(&[".Length"], &["rootfs.bytes"]),
            "Assert-Image doesn't fail on a length other than the recorded one"
        );
        assert!(
            compares(&["Get-Sha256", "Get-FileHash"], &["rootfs.sha256"]),
            "Assert-Image doesn't fail on a SHA-256 other than the recorded one"
        );
        let fail = function(script, "Fail");
        let exits = code(fail)
            .iter()
            .filter_map(|l| l.trim().strip_prefix("exit "))
            .any(|code| code.trim().parse::<u8>().is_ok_and(|c| c != 0));
        assert!(exits, "Fail doesn't exit non-zero");
    }

    pub(super) fn registers_only_the_checked_cached_copy() {
        check_checked(&read(PS));
    }

    negative_control!(
        wsl_cache_never_registers_an_unchecked_image,
        "the cached copy imported without its check",
        expected = "register imports the cached image without checking it",
        check_checked(&edited(
            &read(PS),
            "        Assert-Image $image\n        $hash = Get-Sha256 $manifest\n",
            "        $hash = Get-Sha256 $manifest\n"
        ))
    );

    #[cfg(feature = "controls")]
    mod qa_checked_on_a_miss_only {
        use super::*;
        // The check moves into the miss branch: a hit registers whatever the folder named by the key holds.
        negative_control!(
        wsl_cache_never_registers_an_unchecked_image,
        "the cached copy checked only on a miss",
        expected = "register imports the cached image without checking it",
        check_checked(&edited(
            &edited(
                &read(PS),
                "        Assert-Image $image\n        $hash = Get-Sha256 $manifest\n",
                "        $hash = Get-Sha256 $manifest\n"
            ),
            "            Save-Image $env:WSL_IMAGE $image $pinned\n",
            "            Save-Image $env:WSL_IMAGE $image $pinned\n            Assert-Image $image\n"
        ))
    );
    }

    #[cfg(feature = "controls")]
    mod qa_download_imported {
        use super::*;
        negative_control!(
            wsl_cache_never_registers_an_unchecked_image,
            "this run's download imported, not the cache's copy",
            expected = "register imports a tarball from outside the cache",
            check_checked(&edited(
                &read(PS),
                "        $rootfs = Join-Path $image 'rootfs.tar.gz'\n",
                "        $rootfs = Join-Path $env:WSL_IMAGE 'rootfs.tar.gz'\n"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_length_unchecked {
        use super::*;
        negative_control!(
            wsl_cache_never_registers_an_unchecked_image,
            "the check without its length",
            expected = "Assert-Image doesn't fail on a length other than the recorded one",
            check_checked(&without_line(&read(PS), "if ($copiedLength -lt"))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_hash_unchecked {
        use super::*;
        negative_control!(
            wsl_cache_never_registers_an_unchecked_image,
            "the check without its SHA-256",
            expected = "Assert-Image doesn't fail on a SHA-256 other than the recorded one",
            check_checked(&without_line(&read(PS), "if ($copied -ne $built)"))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_fail_exits_zero {
        use super::*;
        negative_control!(
            wsl_cache_never_registers_an_unchecked_image,
            "a failed check that exits 0",
            expected = "Fail doesn't exit non-zero",
            check_checked(&edited(&read(PS), "    exit 125\n", "    exit 0\n"))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_second_import {
        use super::*;
        negative_control!(
        wsl_cache_never_registers_an_unchecked_image,
        "a second import, of the download",
        expected = "wsl.ps1 imports a distro in more than one place",
        check_checked(&format!(
            "{}\n& wsl.exe --import principia-wsl E:\\wsl\\x (Join-Path $env:WSL_IMAGE 'rootfs.tar.gz')\n",
            read(PS)
        ))
    );
    }

    // ---- 2. At most two images, and nothing else deleted ---------------------------------------------------------------

    /// A regular expression as .NET reads the subset used here: literals, `\` escapes, `.`, classes with ranges, groups,
    /// and the quantifiers `?`, `*`, `+` and `{n}`, `{n,}`, `{n,m}`; `^` and `$` as anchors. Anything else stops the test.
    #[derive(Debug)]
    enum Atom {
        Lit(char),
        Any,
        Class(Vec<(char, char)>, bool),
        Group(Vec<Piece>),
    }

    #[derive(Debug)]
    struct Piece {
        atom: Atom,
        min: usize,
        max: usize,
    }

    struct Pattern {
        start: bool,
        end: bool,
        pieces: Vec<Piece>,
    }

    fn pattern(text: &str) -> Pattern {
        let mut chars: Vec<char> = text.chars().collect();
        let start = chars.first() == Some(&'^');
        if start {
            chars.remove(0);
        }
        let end = chars.last() == Some(&'$') && chars.len() >= 2 && chars[chars.len() - 2] != '\\';
        if end {
            chars.pop();
        }
        let mut i = 0;
        let pieces = sequence(&chars, &mut i, text);
        assert_eq!(i, chars.len(), "qa: the test can't read the pattern {text}");
        Pattern { start, end, pieces }
    }

    fn sequence(c: &[char], i: &mut usize, text: &str) -> Vec<Piece> {
        let mut out = Vec::new();
        while *i < c.len() && c[*i] != ')' {
            let atom = match c[*i] {
                '\\' => {
                    *i += 1;
                    match c.get(*i) {
                        Some('d') => Atom::Class(vec![('0', '9')], false),
                        Some(&ch) if !ch.is_ascii_alphanumeric() => Atom::Lit(ch),
                        _ => panic!("qa: the test can't read the pattern {text}"),
                    }
                }
                '.' => Atom::Any,
                '[' => {
                    *i += 1;
                    let neg = c.get(*i) == Some(&'^');
                    if neg {
                        *i += 1;
                    }
                    let mut ranges = Vec::new();
                    while *i < c.len() && c[*i] != ']' {
                        let lo = c[*i];
                        if c.get(*i + 1) == Some(&'-') && c.get(*i + 2).is_some_and(|h| *h != ']') {
                            ranges.push((lo, c[*i + 2]));
                            *i += 3;
                        } else {
                            ranges.push((lo, lo));
                            *i += 1;
                        }
                    }
                    assert!(*i < c.len(), "qa: the test can't read the pattern {text}");
                    Atom::Class(ranges, neg)
                }
                '(' => {
                    *i += 1;
                    if c.get(*i) == Some(&'?') && c.get(*i + 1) == Some(&':') {
                        *i += 2;
                    }
                    let inner = sequence(c, i, text);
                    assert!(
                        c.get(*i) == Some(&')'),
                        "qa: the test can't read the pattern {text}"
                    );
                    Atom::Group(inner)
                }
                '|' | '^' | '$' | '*' | '+' | '?' | '{' => {
                    panic!("qa: the test can't read the pattern {text}")
                }
                ch => Atom::Lit(ch),
            };
            *i += 1;
            let (min, max) = match c.get(*i) {
                Some('?') => (0, 1),
                Some('*') => (0, usize::MAX),
                Some('+') => (1, usize::MAX),
                Some('{') => {
                    let close = c[*i..]
                        .iter()
                        .position(|ch| *ch == '}')
                        .unwrap_or_else(|| panic!("qa: the test can't read the pattern {text}"));
                    let inside: String = c[*i + 1..*i + close].iter().collect();
                    *i += close;
                    let n = |s: &str| {
                        s.parse::<usize>().unwrap_or_else(|_| {
                            panic!("qa: the test can't read the pattern {text}")
                        })
                    };
                    match inside.split_once(',') {
                        None => (n(&inside), n(&inside)),
                        Some((lo, "")) => (n(lo), usize::MAX),
                        Some((lo, hi)) => (n(lo), n(hi)),
                    }
                }
                _ => {
                    *i -= 1;
                    (1, 1)
                }
            };
            *i += 1;
            out.push(Piece { atom, min, max });
        }
        out
    }

    fn atom_ends(atom: &Atom, s: &[char], at: usize) -> Vec<usize> {
        match atom {
            Atom::Lit(c) => s
                .get(at)
                .filter(|x| *x == c)
                .map(|_| at + 1)
                .into_iter()
                .collect(),
            Atom::Any => s.get(at).map(|_| at + 1).into_iter().collect(),
            Atom::Class(ranges, neg) => s
                .get(at)
                .filter(|x| ranges.iter().any(|(lo, hi)| (lo..=hi).contains(x)) != *neg)
                .map(|_| at + 1)
                .into_iter()
                .collect(),
            Atom::Group(inner) => ends(inner, s, at),
        }
    }

    fn ends(pieces: &[Piece], s: &[char], at: usize) -> Vec<usize> {
        let Some((p, rest)) = pieces.split_first() else {
            return vec![at];
        };
        let mut out = BTreeSet::new();
        let mut frontier: BTreeSet<usize> = [at].into();
        let mut k = 0;
        loop {
            if k >= p.min {
                for f in &frontier {
                    out.extend(ends(rest, s, *f));
                }
            }
            if k >= p.max || k > s.len() {
                break;
            }
            frontier = frontier
                .iter()
                .flat_map(|f| atom_ends(&p.atom, s, *f))
                .collect();
            if frontier.is_empty() {
                break;
            }
            k += 1;
        }
        out.into_iter().collect()
    }

    /// Whether `name` matches as `-match` (a search, not a whole-string match unless anchored) would find it,
    /// case-sensitively or not.
    fn finds(p: &Pattern, name: &str, case_sensitive: bool) -> bool {
        let forms: Vec<String> = if case_sensitive {
            vec![name.to_string()]
        } else {
            vec![name.to_string(), name.to_lowercase(), name.to_uppercase()]
        };
        forms.iter().any(|form| {
            let s: Vec<char> = form.chars().collect();
            let starts: Vec<usize> = if p.start {
                vec![0]
            } else {
                (0..=s.len()).collect()
            };
            starts.into_iter().any(|st| {
                ends(&p.pieces, &s, st)
                    .into_iter()
                    .any(|e| !p.end || e == s.len())
            })
        })
    }

    /// `register` calls the sweep, `Limit-Cache`, unconditionally; the sweep marks this image as just used, keeps it and
    /// the one image used most recently before it, removes only what isn't kept, and only folders whose names are those
    /// the cache makes: a recipe key (64 lowercase hex digits, `Get-TextSha256`'s `x2`) or one being filled
    /// (`<key>.partial`). Nothing else the owner or anyone keeps in the folder is touched.
    fn check_keep_two(script: &str) {
        let reg = code(arm(script, "register"));
        let top = indent(reg[0]) + 4;
        assert!(
            reg.iter()
                .any(|l| indent(l) == top && l.trim().starts_with("Limit-Cache ")),
            "register never sweeps the cache"
        );
        let sweep = function(script, "Limit-Cache");
        assert!(
            code(sweep)
                .iter()
                .any(
                    |l| (l.contains(".LastWriteTimeUtc =") || l.contains(".LastWriteTime ="))
                        && l.contains("$CacheRoot")
                        && l.contains("$Current")
                ),
            "the sweep doesn't mark this image as just used"
        );
        let firsts: Vec<&str> = sweep
            .split("-First ")
            .skip(1)
            .map(|r| r.split(|c: char| !c.is_ascii_digit()).next().unwrap_or(""))
            .collect();
        assert!(
            !firsts.is_empty() && firsts.iter().all(|n| *n == "1"),
            "the sweep keeps more than one image besides this one"
        );
        let sorted = code(sweep)
            .iter()
            .any(|l| l.contains("Sort-Object LastWriteTime") && l.contains("-Descending"));
        assert!(
            sorted,
            "the sweep keeps an image older than the one used before this one"
        );
        let lines = code(sweep);
        let removes: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.contains("Remove-Item"))
            .map(|(i, _)| i)
            .collect();
        assert!(!removes.is_empty(), "the sweep removes nothing");
        for r in &removes {
            // The block the removal is in opens with the line before it at a lesser indentation.
            let guarded = lines[..*r]
                .iter()
                .rev()
                .find(|l| indent(l) < indent(lines[*r]))
                .is_some_and(|l| l.contains("$keep") && l.contains("-notcontains"));
            assert!(guarded, "the sweep removes an image it keeps");
        }

        // What the sweep may remove: the entries, folders filtered by name.
        let entries = lines
            .iter()
            .find(|l| l.trim().starts_with("$entries = "))
            .expect("the sweep lists the cache's entries");
        assert!(
            entries.contains("Get-ChildItem") && entries.contains("-Directory"),
            "the sweep reaches files in the cache's folder"
        );
        let (op, rest) = ["-cmatch", "-imatch", "-match"]
            .iter()
            .find_map(|op| {
                entries
                    .split_once(&format!(" {op} '"))
                    .map(|(_, r)| (*op, r))
            })
            .unwrap_or_else(|| {
                panic!("qa: the sweep's filter isn't a match the test reads: {entries}")
            });
        let pat = pattern(&rest[..rest.find('\'').expect("the pattern closes")]);
        let case_sensitive = op == "-cmatch";
        let key = "0123456789abcdef".repeat(4);
        for name in [key.clone(), format!("{key}.partial")] {
            assert!(
                finds(&pat, &name, case_sensitive),
                "the sweep never removes the cache's own {name}"
            );
        }
        for name in [
            "README".to_string(),
            "notes".to_string(),
            ".write-probe-4242".to_string(),
            format!("{key}.old"),
            format!("{key}-copy"),
            format!("{key}.partial.bak"),
            format!("x{key}"),
            format!("{key}0"),
            key[..63].to_string(),
        ] {
            assert!(
                !finds(&pat, &name, case_sensitive),
                "the sweep removes {name}, which the cache never makes"
            );
        }
        let upper = key.to_uppercase();
        assert!(
        !finds(&pat, &upper, case_sensitive),
        "the sweep removes a folder named in capitals, {upper}, which the cache never makes: no recipe key has a capital (`{op}` is case-insensitive)"
    );
    }

    pub(super) fn keeps_two_and_deletes_nothing_else() {
        check_keep_two(&read(PS));
    }

    negative_control!(
        wsl_cache_keeps_this_image_and_the_one_before,
        "two images kept besides this one",
        expected = "the sweep keeps more than one image besides this one",
        check_keep_two(&edited(
            &read(PS),
            "Select-Object -First 1",
            "Select-Object -First 2"
        ))
    );

    #[cfg(feature = "controls")]
    mod qa_oldest_kept {
        use super::*;
        negative_control!(
            wsl_cache_keeps_this_image_and_the_one_before,
            "the oldest image kept, not the previous",
            expected = "the sweep keeps an image older than the one used before this one",
            check_keep_two(&edited(
                &read(PS),
                "Sort-Object LastWriteTimeUtc -Descending",
                "Sort-Object LastWriteTimeUtc"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_never_swept {
        use super::*;
        negative_control!(
            wsl_cache_keeps_this_image_and_the_one_before,
            "register without the sweep",
            expected = "register never sweeps the cache",
            check_keep_two(&without_line(&read(PS), "        Limit-Cache $key"))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_current_unmarked {
        use super::*;
        negative_control!(
            wsl_cache_keeps_this_image_and_the_one_before,
            "this image not marked as just used",
            expected = "the sweep doesn't mark this image as just used",
            check_keep_two(&without_line(
                &read(PS),
                ".LastWriteTimeUtc = [DateTime]::UtcNow"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_kept_removed {
        use super::*;
        negative_control!(
            wsl_cache_keeps_this_image_and_the_one_before,
            "the removal unguarded by what is kept",
            expected = "the sweep removes an image it keeps",
            check_keep_two(&edited(
                &read(PS),
                "if ($keep -notcontains $e.Name) {",
                "if ($true) {"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_files_swept {
        use super::*;
        negative_control!(
            wsl_cache_keeps_this_image_and_the_one_before,
            "the sweep over files as well as folders",
            expected = "the sweep reaches files in the cache's folder",
            check_keep_two(&edited(
                &read(PS),
                "Get-ChildItem -LiteralPath $CacheRoot -Directory",
                "Get-ChildItem -LiteralPath $CacheRoot"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_prefix_swept {
        use super::*;
        // The filter loses its end anchor and suffix: any folder whose name starts with a key goes.
        negative_control!(
            wsl_cache_keeps_this_image_and_the_one_before,
            "every folder whose name starts with a key swept",
            expected = ", which the cache never makes",
            check_keep_two(&edited(
                &read(PS),
                "'^[0-9a-f]{64}(\\.partial)?$'",
                "'^[0-9a-f]{64}'"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_capitals_swept {
        use super::*;
        // PowerShell's `-match` ignores case: a filter written with it sweeps a folder named in capitals.
        negative_control!(
            wsl_cache_keeps_this_image_and_the_one_before,
            "the filter case-insensitive",
            expected = "the sweep removes a folder named in capitals",
            check_keep_two(&read(PS).replace(" -cmatch ", " -match "))
        );
    }

    // ---- 3. A missing folder fails the job, named, before anything is written -------------------------------------------

    /// Writing cmdlets and methods, as the test recognises them in a line.
    const WRITES: &[&str] = &[
        "Remove-Item",
        "New-Item",
        "Move-Item",
        "Copy-Item",
        "Rename-Item",
        "Set-Content",
        "Add-Content",
        "Out-File",
        "WriteAll",
        "AppendAll",
        "CreateDirectory",
        "LastWriteTime =",
        "LastWriteTimeUtc =",
        "wsl.exe --import",
        "mkdir ",
    ];

    fn writes(line: &str) -> bool {
        WRITES.iter().any(|w| line.contains(w))
    }

    /// `wsl-register` checks the folder in a step of its own, before it looks up, downloads, checks or registers an image,
    /// that step can't be skipped or tolerated and passes its exit on; the check is `cache-ready`'s first statement and
    /// precedes the first write in every block that writes in the cache; it fails, with `::error::` and a non-zero exit,
    /// naming `E:\runner-tools\wsl-cache\`, on a missing folder (or a file in its place); and nothing makes the folder.
    fn check_folder(script: &str, workflow: &str) {
        let doc = parse(workflow);
        let steps = doc["jobs"]["wsl-register"]["steps"]
            .as_vec()
            .expect("wsl-register's steps");
        let run = |s: &Yaml| s["run"].as_str().unwrap_or("").to_string();
        let ready = steps
            .iter()
            .position(|s| run(s).contains("wsl.ps1 cache-ready"))
            .expect("wsl-register never checks the cache's folder");
        let step = &steps[ready];
        assert!(
            !matches!(step["continue-on-error"], Yaml::Boolean(true))
                && step["continue-on-error"].as_str().is_none(),
            "a missing cache folder doesn't fail wsl-register: its check tolerates failure"
        );
        assert!(
            step["if"].is_badvalue(),
            "wsl-register can skip the cache folder's check"
        );
        assert!(
            run(step).contains("exit $LASTEXITCODE"),
            "the cache folder's check doesn't pass its exit on"
        );
        for (i, s) in steps.iter().enumerate() {
            let r = run(s);
            let image = s["uses"]
                .as_str()
                .is_some_and(|u| u.starts_with("actions/download-artifact@"))
                || ["cache-lookup", "check-image", "wsl.ps1 register"]
                    .iter()
                    .any(|v| r.contains(v));
            assert!(
                !image || i > ready,
                "wsl-register reaches the image before checking the cache's folder"
            );
        }

        let top: Vec<&str> = code(script)
            .into_iter()
            .filter(|l| indent(l) == 0)
            .collect();
        let root = assignments(&top, "CacheRoot");
        assert_eq!(
            root,
            [format!("'{CACHE_DIR}'").as_str()],
            "wsl.ps1's cache isn't {CACHE_DIR}\\"
        );

        let ready_arm = code(arm(script, "cache-ready"));
        let first = ready_arm[1].trim();
        let check = if first.starts_with("if ") {
            ready_arm[1..].join("\n")
        } else {
            function(
                script,
                first.split_whitespace().next().expect("a statement"),
            )
            .to_string()
        };
        let check_lines = code(&check);
        let at = check_lines
            .iter()
            .position(|l| l.contains("Test-Path") && l.contains("$CacheRoot"))
            .expect("cache-ready's first statement doesn't test the cache's folder");
        let test = check_lines[at];
        // The failure: on the test's line, or in the block it opens.
        let failure: Vec<&str> = std::iter::once(test)
            .chain(
                check_lines[at + 1..]
                    .iter()
                    .copied()
                    .take_while(|l| indent(l) > indent(test)),
            )
            .collect();
        assert!(
            test.contains("-PathType Container"),
            "cache-ready takes a file named wsl-cache for the folder"
        );
        assert!(
            failure.iter().any(|l| l
                .find("Fail \"")
                .is_some_and(|f| l[f..].contains("$CacheRoot"))),
            "the missing folder's failure doesn't name it"
        );
        assert!(
            !check_lines.iter().any(|l| writes(l)),
            "the cache folder's check makes or writes something"
        );
        let fail = code(function(script, "Fail")).join("\n");
        assert!(
            fail.contains("::error::"),
            "a failure isn't reported as an error"
        );

        // Each block that writes in the cache checks the folder before its first write.
        let name = check_lines[0]
            .trim()
            .strip_prefix("function ")
            .and_then(|r| r.split([' ', '(', '{']).next())
            .unwrap_or("");
        for (what, text) in [
            ("Save-Image", function(script, "Save-Image")),
            ("Limit-Cache", function(script, "Limit-Cache")),
            ("cache-ready", arm(script, "cache-ready")),
        ] {
            let lines = code(text);
            let w = lines
                .iter()
                .skip(1)
                .position(|l| writes(l))
                .unwrap_or(lines.len());
            let c = lines.iter().skip(1).position(|l| {
                let t = l.trim();
                (!name.is_empty() && t == name)
                    || (t.contains("Test-Path") && t.contains("$CacheRoot"))
            });
            assert!(
                c.is_some_and(|c| c < w),
                "{what} writes in the cache before checking its folder is there"
            );
        }

        // Nothing makes the folder itself.
        for l in code(script) {
            let t = l.trim();
            let makes = ["New-Item", "CreateDirectory", "mkdir "]
                .iter()
                .any(|w| t.contains(w));
            let direct = t.contains("-Path $CacheRoot")
                || t.contains("-LiteralPath $CacheRoot")
                || t.contains("($CacheRoot)")
                || t.ends_with(" $CacheRoot");
            assert!(!(makes && direct), "wsl.ps1 makes the cache's folder: {t}");
        }
    }

    pub(super) fn fails_cleanly_naming_a_missing_folder() {
        check_folder(&read(PS), &read(WORKFLOW));
    }

    negative_control!(
    wsl_cache_fails_cleanly_without_its_folder,
    "the folder's check tolerated",
    expected = "a missing cache folder doesn't fail wsl-register",
    check_folder(
        &read(PS),
        &edited(
            &read(WORKFLOW),
            "      - name: The image cache on E:, there and writable\n        run: |",
            "      - name: The image cache on E:, there and writable\n        continue-on-error: true\n        run: |"
        )
    )
);

    #[cfg(feature = "controls")]
    mod qa_folder_check_skippable {
        use super::*;
        negative_control!(
        wsl_cache_fails_cleanly_without_its_folder,
        "the folder's check conditional",
        expected = "wsl-register can skip the cache folder's check",
        check_folder(
            &read(PS),
            &edited(
                &read(WORKFLOW),
                "      - name: The image cache on E:, there and writable\n        run: |",
                "      - name: The image cache on E:, there and writable\n        if: steps.cache.outcome == 'success'\n        run: |"
            )
        )
    );
    }

    #[cfg(feature = "controls")]
    mod qa_folder_checked_late {
        use super::*;
        // The step moves after the downloads, just before the registration.
        negative_control!(
            wsl_cache_fails_cleanly_without_its_folder,
            "the folder checked after the download",
            expected = "wsl-register reaches the image before checking the cache's folder",
            {
                let step = "      - name: The image cache on E:, there and writable\n        run: |\n          powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File .github\\scripts\\wsl.ps1 cache-ready\n          exit $LASTEXITCODE\n";
                let moved = edited(&read(WORKFLOW), step, "");
                let moved = edited(
                    &moved,
                    "      - name: Register principia-wsl\n",
                    &format!("{step}      - name: Register principia-wsl\n"),
                );
                check_folder(&read(PS), &moved)
            }
        );
    }

    #[cfg(feature = "controls")]
    mod qa_folder_unnamed {
        use super::*;
        negative_control!(
            wsl_cache_fails_cleanly_without_its_folder,
            "the failure without the folder's name",
            expected = "the missing folder's failure doesn't name it",
            check_folder(
                &edited(
                    &read(PS),
                    "Fail \"the image cache $CacheRoot\\ doesn't exist",
                    "Fail \"the image cache doesn't exist"
                ),
                &read(WORKFLOW)
            )
        );
    }

    #[cfg(feature = "controls")]
    mod qa_folder_made {
        use super::*;
        negative_control!(
        wsl_cache_fails_cleanly_without_its_folder,
        "the check makes the folder it should find",
        expected = "the cache folder's check makes or writes something",
        check_folder(
            &edited(
                &read(PS),
                "function Assert-Cache {\n",
                "function Assert-Cache {\n    New-Item -ItemType Directory -Force -Path $CacheRoot | Out-Null\n"
            ),
            &read(WORKFLOW)
        )
    );
    }

    #[cfg(feature = "controls")]
    mod qa_file_for_folder {
        use super::*;
        negative_control!(
            wsl_cache_fails_cleanly_without_its_folder,
            "a file in the folder's place taken for it",
            expected = "cache-ready takes a file named wsl-cache for the folder",
            check_folder(
                &edited(&read(PS), "$CacheRoot -PathType Container", "$CacheRoot"),
                &read(WORKFLOW)
            )
        );
    }

    #[cfg(feature = "controls")]
    mod qa_saved_unchecked {
        use super::*;
        // New-Item makes missing parents, so a Save-Image without the check would make the folder.
        negative_control!(
            wsl_cache_fails_cleanly_without_its_folder,
            "Save-Image writing before the folder's check",
            expected = "Save-Image writes in the cache before checking its folder is there",
            check_folder(
                &edited(
                    &read(PS),
                    "[string]$Pinned) {\n    Assert-Cache\n",
                    "[string]$Pinned) {\n"
                ),
                &read(WORKFLOW)
            )
        );
    }

    // ---- 4. Every write the cache makes is under E: ---------------------------------------------------------------------

    /// The expression a write targets, in `line`.
    fn target(line: &str) -> Option<String> {
        let t = line.trim();
        let arg = |flag: &str| -> Option<String> {
            let at = t.find(flag)? + flag.len();
            let rest = t[at..].trim_start();
            if rest.starts_with('(') {
                let mut depth = 0;
                for (i, c) in rest.char_indices() {
                    match c {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                return Some(rest[1..i].to_string());
                            }
                        }
                        _ => {}
                    }
                }
                None
            } else {
                Some(
                    rest.split(|c: char| c.is_whitespace() || c == ')' || c == ';' || c == ',')
                        .next()?
                        .to_string(),
                )
            }
        };
        if t.contains("Move-Item") || t.contains("Copy-Item") {
            return arg("-Destination ");
        }
        if t.contains("New-Item") {
            return arg("-Path ").or_else(|| arg("-LiteralPath "));
        }
        if [
            "Remove-Item",
            "Rename-Item",
            "Set-Content",
            "Add-Content",
            "Out-File",
        ]
        .iter()
        .any(|w| t.contains(w))
        {
            return arg("-LiteralPath ")
                .or_else(|| arg("-Path "))
                .or_else(|| arg("-FilePath "));
        }
        if t.contains("LastWriteTime =") || t.contains("LastWriteTimeUtc =") {
            return arg("-LiteralPath ").or_else(|| arg("-Path "));
        }
        for m in [
            "WriteAllText(",
            "WriteAllBytes(",
            "AppendAllText(",
            "CreateDirectory(",
        ] {
            if let Some(at) = t.find(m) {
                let rest = &t[at + m.len()..];
                return Some(rest.split([',', ')']).next()?.trim().to_string());
            }
        }
        if t.contains("wsl.exe --import") {
            let toks: Vec<&str> = t.split_whitespace().collect();
            let f = toks.iter().position(|x| *x == "--import")?;
            return toks.get(f + 2).map(|s| (*s).to_string());
        }
        None
    }

    /// `line` with its quoted strings blanked, so a `>` inside one isn't a redirection.
    fn unquoted(line: &str) -> String {
        let mut out = String::new();
        let mut quote = None;
        for c in line.chars() {
            match quote {
                Some(q) if c == q => quote = None,
                Some(_) => {}
                None if c == '\'' || c == '"' => quote = Some(c),
                None => out.push(c),
            }
        }
        out
    }

    /// A redirection's target in `line`, if it redirects anywhere but `$null` or another stream.
    fn redirect(line: &str) -> Option<String> {
        let plain = unquoted(line);
        let at = plain.find('>')?;
        let rest = plain[at..].trim_start_matches('>').trim_start();
        if rest.starts_with("$null") || rest.starts_with('&') {
            return None;
        }
        // The original line holds the target, quotes included.
        let original = &line[line.rfind('>').expect(">") + 1..];
        Some(original.split_whitespace().next().unwrap_or("").to_string())
    }

    /// The blocks holding the cache's code.
    fn cache_blocks(script: &str) -> Vec<(String, &str)> {
        let mut out: Vec<(String, &str)> =
            ["Assert-Cache", "Save-Image", "Limit-Cache", "Get-RecipeKey"]
                .iter()
                .map(|f| ((*f).to_string(), function(script, f)))
                .collect();
        for verb in ["cache-ready", "cache-lookup", "register"] {
            out.push((verb.to_string(), arm(script, verb)));
        }
        out
    }

    /// Whether `expr`, in `block`, is a path under E:, followed through assignments, `foreach` lists, function parameters
    /// and their call sites, and the script's top-level assignments; anything not followed to an `E:\` literal isn't.
    fn under_e(expr: &str, block: &str, script: &str, depth: usize) -> Result<(), String> {
        let e = expr.trim();
        if depth > 12 {
            return Err(format!("{e}: followed too far"));
        }
        if e.starts_with('\'') || e.starts_with('"') && !e.starts_with("\"$") {
            let lit = e.trim_matches(|c| c == '\'' || c == '"');
            return if lit.to_ascii_uppercase().starts_with("E:\\") {
                Ok(())
            } else {
                Err(format!("{e} isn't under E:"))
            };
        }
        let body = e.strip_prefix("Join-Path ").unwrap_or(e);
        let Some(var) = variables(body).into_iter().next() else {
            return Err(format!("{e}: no path the test can follow"));
        };
        let var = var.split('.').next().unwrap_or("").to_string();
        if var.contains(':') {
            return Err(format!("{e} is under ${var}, not E:"));
        }
        let lines = code(block);
        let mut sources: Vec<(String, String)> = Vec::new();
        for rhs in assignments(&lines, &var) {
            sources.push((rhs.to_string(), block.to_string()));
        }
        let each = format!("foreach (${var} in ");
        for l in &lines {
            if let Some(r) = l.trim().strip_prefix(each.as_str()) {
                let list = &r[..r.find(')').unwrap_or(r.len())];
                for item in list.split(',') {
                    sources.push((item.trim().to_string(), block.to_string()));
                }
            }
        }
        let top: Vec<&str> = code(script)
            .into_iter()
            .filter(|l| indent(l) == 0)
            .collect();
        if sources.is_empty() {
            for rhs in assignments(&top, &var) {
                sources.push((rhs.to_string(), script.to_string()));
            }
        }
        if sources.is_empty() {
            // A parameter: the matching argument at each call site.
            let header = lines.first().copied().unwrap_or("");
            if let Some(sig) = header
                .trim()
                .strip_prefix("function ")
                .and_then(|r| r.split_once('('))
            {
                let name = sig.0.trim();
                let params: Vec<String> = sig.1[..sig.1.find(')').unwrap_or(sig.1.len())]
                    .split(',')
                    .filter_map(|p| variables(p).into_iter().next())
                    .collect();
                if let Some(pos) = params.iter().position(|p| *p == var) {
                    for (_, caller) in cache_blocks(script) {
                        for l in code(caller) {
                            let t = l.trim();
                            if let Some(args) = t.strip_prefix(&format!("{name} ")) {
                                let arg = args.split_whitespace().nth(pos).unwrap_or("");
                                sources.push((arg.to_string(), caller.to_string()));
                            }
                        }
                    }
                }
            }
        }
        if sources.is_empty() {
            return Err(format!(
                "{e}: ${var} isn't set anywhere the test can follow"
            ));
        }
        for (src, ctx) in sources {
            under_e(&src, &ctx, script, depth + 1).map_err(|m| format!("{e} <- {m}"))?;
        }
        Ok(())
    }

    /// Every write in the cache's code (its functions and the `cache-ready`, `cache-lookup` and `register` verbs) targets a
    /// path under E:: the cache's folder, the distro's disk, or anything derived from them.
    fn check_e_only(script: &str) {
        let mut seen = 0;
        for (what, text) in cache_blocks(script) {
            for l in code(text) {
                let to = if let Some(r) = redirect(l) {
                    Some(r)
                } else if writes(l) {
                    Some(target(l).unwrap_or_else(|| {
                        panic!("qa: the test can't read the write `{}` in {what}", l.trim())
                    }))
                } else {
                    None
                };
                if let Some(to) = to {
                    seen += 1;
                    if let Err(why) = under_e(&to, text, script, 0) {
                        panic!(
                            "the image cache writes outside E: in {what}: `{}`: {why}",
                            l.trim()
                        );
                    }
                }
            }
        }
        assert!(seen > 0, "qa: the test found no write in the cache's code");
    }

    pub(super) fn writes_only_under_e() {
        check_e_only(&read(PS));
    }

    negative_control!(
        wsl_cache_writes_only_under_e,
        "the cache on C:",
        expected = "the image cache writes outside E:",
        check_e_only(&edited(
            &read(PS),
            "$CacheRoot = 'E:\\runner-tools\\wsl-cache'",
            "$CacheRoot = 'C:\\runner-tools\\wsl-cache'"
        ))
    );

    #[cfg(feature = "controls")]
    mod qa_partial_in_temp {
        use super::*;
        negative_control!(
            wsl_cache_writes_only_under_e,
            "the image filled in the user's temp folder",
            expected = "the image cache writes outside E:",
            check_e_only(&edited(
                &read(PS),
                "$partial = \"$Entry.partial\"",
                "$partial = Join-Path $env:TEMP 'wsl-image.partial'"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_copy_to_profile {
        use super::*;
        negative_control!(
        wsl_cache_writes_only_under_e,
        "a copy of the image in the user's profile",
        expected = "the image cache writes outside E:",
        check_e_only(&edited(
            &read(PS),
            "        Limit-Cache $key\n",
            "        Limit-Cache $key\n        Copy-Item -LiteralPath $rootfs -Destination (Join-Path $env:LOCALAPPDATA 'rootfs.tar.gz')\n"
        ))
    );
    }

    #[cfg(feature = "controls")]
    mod qa_redirect_to_c {
        use super::*;
        negative_control!(
            wsl_cache_writes_only_under_e,
            "the key written to C: by a redirection",
            expected = "the image cache writes outside E:",
            check_e_only(&edited(
                &read(PS),
                "        Limit-Cache $key\n",
                "        Limit-Cache $key\n        \"$key\" > 'C:\\wsl-key.txt'\n"
            ))
        );
    }

    // ---- 5. The recipe key changes when any input of the build changes -------------------------------------------------

    /// The repository files `build-image.sh` reads (`$here` is `scripts/wsl`, `$repo` the repository), and the script
    /// itself.
    fn build_inputs(build: &str) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = [BUILD.to_string()].into();
        for (var, base) in [("$here/", "scripts/wsl/"), ("$repo/", "")] {
            for (at, _) in build.match_indices(var) {
                let rest = &build[at + var.len()..];
                let path: String = rest
                    .chars()
                    .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | ')' | ';'))
                    .collect();
                if !path.is_empty() && !path.starts_with("..") {
                    out.insert(format!("{base}{path}"));
                }
            }
        }
        out
    }

    /// The key hashes the bytes of every file the build reads, and the build takes nothing from outside them: no
    /// environment default, no file it sources, no `env:` from the workflow; the Ubuntu snapshot date is fixed in the
    /// script; the lookup and the registration both file the image under that key.
    fn check_recipe(script: &str, build: &str, workflow: &str) {
        for (at, _) in build.match_indices("${") {
            let rest = &build[at + 2..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let after = &rest[name.len()..];
            let defaulted = [":-", ":=", "-", "="].iter().any(|d| after.starts_with(d));
            if defaulted && !name.chars().all(|c| c.is_ascii_digit()) {
                panic!("build-image.sh reads {name} from its environment, which the recipe key doesn't hold");
            }
        }
        for l in build.lines() {
            let t = l.trim_start();
            assert!(
                !(t.starts_with("source ") || t.starts_with(". ")),
                "build-image.sh sources a file: {t}"
            );
        }
        let snapshot = build
            .lines()
            .find_map(|l| l.strip_prefix("SNAPSHOT="))
            .expect("build-image.sh fixes no Ubuntu snapshot date");
        assert!(
            !snapshot.contains('$') && !snapshot.is_empty(),
            "build-image.sh's Ubuntu snapshot date isn't fixed in it"
        );

        let doc = parse(workflow);
        let job = &doc["jobs"]["wsl-image"];
        assert!(
            job["env"].is_badvalue(),
            "the hosted build takes inputs from the workflow"
        );
        for s in job["steps"].as_vec().expect("wsl-image's steps") {
            if s["run"]
                .as_str()
                .is_some_and(|r| r.contains("build-image.sh"))
            {
                assert!(
                    s["env"].is_badvalue() && s["with"].is_badvalue(),
                    "the hosted build takes inputs from the workflow"
                );
            }
        }

        let top: Vec<&str> = code(script)
            .into_iter()
            .filter(|l| indent(l) == 0)
            .collect();
        let list = assignments(&top, "RecipeFiles");
        let files: BTreeSet<String> = list
            .first()
            .expect("wsl.ps1 lists no recipe files")
            .split('\'')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect();
        for input in build_inputs(build) {
            assert!(
                files.contains(&input),
                "the recipe key leaves out {input}, which the build reads"
            );
        }
        for f in &files {
            assert!(
                root().join(f).is_file(),
                "the recipe key names {f}, which isn't there"
            );
        }

        let key = function(script, "Get-RecipeKey");
        let each = key.split("foreach (").skip(1).find_map(|r| {
            let (v, rest) = r.split_once(" in $RecipeFiles)")?;
            Some((v.trim_start_matches('$').to_string(), rest))
        });
        let hashed = each.is_some_and(|(v, rest)| {
            let body = &rest[..rest.find('}').unwrap_or(rest.len())];
            body.contains(&format!("Get-Sha256 ${v}"))
                || body.contains(&format!("Get-FileHash -LiteralPath ${v}"))
        });
        assert!(
            hashed,
            "the recipe key doesn't hash each recipe file's bytes"
        );
        assert!(
            code(key)
                .iter()
                .any(|l| l.contains("Get-TextSha256") || l.contains("SHA256")),
            "the recipe key isn't a hash"
        );

        for verb in ["cache-lookup", "register"] {
            let lines = code(arm(script, verb));
            let keyed: Vec<String> = lines
                .iter()
                .filter_map(|l| {
                    let t = l.trim();
                    let (v, rhs) = t.strip_prefix('$')?.split_once(" = ")?;
                    (rhs == "Get-RecipeKey").then(|| v.to_string())
                })
                .collect();
            let filed = lines.iter().any(|l| {
                let t = l.trim();
                t.contains("= Join-Path $CacheRoot ")
                    && keyed
                        .iter()
                        .any(|k| t.ends_with(&format!("Join-Path $CacheRoot ${k}")))
            });
            assert!(filed, "{verb} doesn't file the image by the recipe key");
        }
    }

    pub(super) fn recipe_key_changes_with_every_build_input() {
        check_recipe(&read(PS), &read(BUILD), &read(WORKFLOW));
    }

    negative_control!(
        wsl_recipe_key_covers_what_the_build_reads,
        "the toolchain file left out of the key",
        expected = "the recipe key leaves out rust-toolchain.toml",
        check_recipe(
            &edited(&read(PS), ", 'rust-toolchain.toml')", ")"),
            &read(BUILD),
            &read(WORKFLOW)
        )
    );

    #[cfg(feature = "controls")]
    mod qa_new_input {
        use super::*;
        negative_control!(
            wsl_recipe_key_covers_what_the_build_reads,
            "a new file the build reads, not in the key",
            expected = "the recipe key leaves out scripts/wsl/extra.conf",
            check_recipe(
                &read(PS),
                &format!("{}\ncat \"$here/extra.conf\" > /dev/null\n", read(BUILD)),
                &read(WORKFLOW)
            )
        );
    }

    #[cfg(feature = "controls")]
    mod qa_snapshot_from_env {
        use super::*;
        negative_control!(
            wsl_recipe_key_covers_what_the_build_reads,
            "the snapshot date overridable from the environment",
            expected = "build-image.sh reads SNAPSHOT from its environment",
            {
                let build = read(BUILD);
                let line = build
                    .lines()
                    .find(|l| l.starts_with("SNAPSHOT="))
                    .expect("qa control: the snapshot line is gone")
                    .to_string();
                let date = line.trim_start_matches("SNAPSHOT=");
                check_recipe(
                    &read(PS),
                    &edited(&build, &line, &format!("SNAPSHOT=${{SNAPSHOT:-{date}}}")),
                    &read(WORKFLOW),
                )
            }
        );
    }

    #[cfg(feature = "controls")]
    mod qa_names_only {
        use super::*;
        negative_control!(
            wsl_recipe_key_covers_what_the_build_reads,
            "the key over the files' names only",
            expected = "the recipe key doesn't hash each recipe file's bytes",
            check_recipe(
                &edited(&read(PS), "\"$f $(Get-Sha256 $f)\"", "\"$f\""),
                &read(BUILD),
                &read(WORKFLOW)
            )
        );
    }

    #[cfg(feature = "controls")]
    mod qa_build_env {
        use super::*;
        negative_control!(
        wsl_recipe_key_covers_what_the_build_reads,
        "the hosted build given an input by the workflow",
        expected = "the hosted build takes inputs from the workflow",
        check_recipe(
            &read(PS),
            &read(BUILD),
            &edited(
                &read(WORKFLOW),
                "      - name: scripts/wsl/build-image.sh\n",
                "      - name: scripts/wsl/build-image.sh\n        env:\n          SNAPSHOT: 20261201T000000Z\n"
            )
        )
    );
    }

    #[cfg(feature = "controls")]
    mod qa_lookup_unkeyed {
        use super::*;
        negative_control!(
            wsl_recipe_key_covers_what_the_build_reads,
            "the lookup by a fixed name",
            expected = "cache-lookup doesn't file the image by the recipe key",
            check_recipe(
                &edited(
                    &read(PS),
                    "        $entry = Join-Path $CacheRoot $key\n",
                    "        $entry = Join-Path $CacheRoot 'latest'\n"
                ),
                &read(BUILD),
                &read(WORKFLOW)
            )
        );
    }

    // ---- 6. No self-hosted job has a pull_request trigger or a token ----------------------------------------------------

    fn all_workflows() -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = std::fs::read_dir(root().join(WORKFLOWS))
            .expect("the workflows")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".yml") || n.ends_with(".yaml"))
            .map(|n| {
                let text = read(&format!("{WORKFLOWS}/{n}"));
                (n, text)
            })
            .collect();
        out.sort();
        out
    }

    fn yaml_strings<'a>(y: &'a Yaml, keys: &mut Vec<&'a str>, values: &mut Vec<&'a str>) {
        match y {
            Yaml::String(s) => values.push(s),
            Yaml::Array(a) => a.iter().for_each(|v| yaml_strings(v, keys, values)),
            Yaml::Hash(h) => {
                for (k, v) in h {
                    if let Some(k) = k.as_str() {
                        keys.push(k);
                    }
                    yaml_strings(v, keys, values);
                }
            }
            _ => {}
        }
    }

    fn self_hosted(job: &Yaml) -> bool {
        let mut k = Vec::new();
        let mut v = Vec::new();
        yaml_strings(&job["runs-on"], &mut k, &mut v);
        v.iter().any(|s| s.contains("self-hosted"))
    }

    /// In every workflow with a self-hosted job: the triggers are push, schedule and dispatch only; the token's permissions
    /// are `contents: read` only; no self-hosted job (nor the workflow's env and defaults around it) names a secret or a
    /// token; every checkout drops its credentials; and no script such a job runs from `.github/scripts/` handles a token.
    /// `scripts` overrides a script's text by its file name.
    fn check_no_pr_no_token(files: &[(String, String)], scripts: &[(&str, String)]) {
        for (file, text) in files {
            let doc = parse(text);
            let Some(jobs) = doc["jobs"].as_hash() else {
                continue;
            };
            let hosted: Vec<(&str, &Yaml)> = jobs
                .iter()
                .filter(|(_, j)| self_hosted(j))
                .filter_map(|(k, j)| Some((k.as_str()?, j)))
                .collect();
            if hosted.is_empty() {
                continue;
            }
            let on = &doc["on"];
            let triggers: Vec<String> = match on {
                Yaml::String(s) => vec![s.clone()],
                Yaml::Array(a) => a
                    .iter()
                    .filter_map(|t| t.as_str().map(str::to_string))
                    .collect(),
                Yaml::Hash(h) => h
                    .keys()
                    .filter_map(|t| t.as_str().map(str::to_string))
                    .collect(),
                _ => panic!("{file}: no triggers the test reads"),
            };
            for t in &triggers {
                assert!(
                    !t.starts_with("pull_request"),
                    "{file}: a self-hosted job under the trigger `{t}`"
                );
                assert!(
                ["push", "schedule", "workflow_dispatch"].contains(&t.as_str()),
                "{file}: a self-hosted job under a trigger beyond push, schedule and dispatch: `{t}`"
            );
            }
            let read_only = |p: &Yaml| match p {
                Yaml::BadValue => true,
                Yaml::Hash(h) => h.len() == 1 && p["contents"].as_str() == Some("read"),
                _ => false,
            };
            assert!(
                read_only(&doc["permissions"]) && !doc["permissions"].is_badvalue(),
                "{file}: the token holds a permission beyond contents: read"
            );
            for (name, job) in &hosted {
                assert!(
                    read_only(&job["permissions"]),
                    "{file}/{name}: the token holds a permission beyond contents: read"
                );
                let mut keys = Vec::new();
                let mut values = Vec::new();
                yaml_strings(job, &mut keys, &mut values);
                yaml_strings(&doc["env"], &mut keys, &mut values);
                yaml_strings(&doc["defaults"], &mut keys, &mut values);
                for k in &keys {
                    let lc = k.to_ascii_lowercase();
                    assert!(
                        !lc.contains("token") && !lc.contains("secret"),
                        "{file}/{name} hands a job a token or secret: `{k}`"
                    );
                }
                for v in &values {
                    let lc = v.to_ascii_lowercase();
                    for word in [
                        "secrets",
                        "github.token",
                        "github_token",
                        "actions_runtime_token",
                    ] {
                        assert!(
                            !lc.contains(word),
                            "{file}/{name} hands a job a token or secret: `{v}`"
                        );
                    }
                }
                for s in job["steps"].as_vec().map(Vec::as_slice).unwrap_or(&[]) {
                    if s["uses"]
                        .as_str()
                        .is_some_and(|u| u.starts_with("actions/checkout@"))
                    {
                        let p = &s["with"]["persist-credentials"];
                        assert!(
                            matches!(p, Yaml::Boolean(false)) || p.as_str() == Some("false"),
                            "{file}/{name} leaves the token in the checkout"
                        );
                    }
                    let run = s["run"].as_str().unwrap_or("");
                    for part in run.split(".github\\scripts\\").skip(1) {
                        let script: String = part
                            .chars()
                            .take_while(|c| {
                                c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
                            })
                            .collect();
                        let body = scripts
                            .iter()
                            .find(|(n, _)| *n == script)
                            .map(|(_, t)| t.clone())
                            .unwrap_or_else(|| read(&format!(".github/scripts/{script}")));
                        for l in code(&body) {
                            let lc = l.to_ascii_lowercase();
                            for word in ["token", "authorization", "secret", "-headers"] {
                                assert!(
                                    !lc.contains(word),
                                    "{script}, which {file}/{name} runs, handles a token: `{}`",
                                    l.trim()
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn qa_self_hosted_jobs_have_no_pr_trigger_and_no_token() {
        check_no_pr_no_token(&all_workflows(), &[]);
    }

    /// The workflows with win-gpu.yml's text replaced by `text`.
    #[cfg(feature = "controls")]
    fn with_win_gpu(text: String) -> Vec<(String, String)> {
        let mut files = all_workflows();
        let at = files
            .iter()
            .position(|(n, _)| n == "win-gpu.yml")
            .expect("win-gpu.yml");
        files[at].1 = text;
        files
    }

    negative_control!(
        qa_self_hosted_jobs_have_no_pr_trigger_and_no_token,
        "pull_request added to the PC's workflow",
        expected = "win-gpu.yml: a self-hosted job under the trigger `pull_request`",
        check_no_pr_no_token(
            &with_win_gpu(edited(
                &read(WORKFLOW),
                "on:\n  push:\n",
                "on:\n  pull_request:\n  push:\n"
            )),
            &[]
        )
    );

    #[cfg(feature = "controls")]
    mod qa_pr_target_listed {
        use super::*;
        negative_control!(
            qa_self_hosted_jobs_have_no_pr_trigger_and_no_token,
            "pull_request_target in a list of triggers",
            expected = "win-gpu.yml: a self-hosted job under the trigger `pull_request_target`",
            {
                let text = read(WORKFLOW);
                let at = text.find("\non:\n").expect("qa control: on:") + 1;
                let end = at
                    + text[at..]
                        .find("\npermissions:")
                        .expect("qa control: permissions:")
                    + 1;
                let text = format!(
                    "{}on: [pull_request_target, push]\n\n{}",
                    &text[..at],
                    &text[end..]
                );
                check_no_pr_no_token(&with_win_gpu(text), &[])
            }
        );
    }

    #[cfg(feature = "controls")]
    mod qa_new_trigger {
        use super::*;
        negative_control!(
            qa_self_hosted_jobs_have_no_pr_trigger_and_no_token,
            "a workflow_run trigger, a new one",
            expected =
                "win-gpu.yml: a self-hosted job under a trigger beyond push, schedule and dispatch",
            check_no_pr_no_token(
                &with_win_gpu(edited(
                    &read(WORKFLOW),
                    "on:\n  push:\n",
                    "on:\n  workflow_run:\n    workflows: [ci]\n  push:\n"
                )),
                &[]
            )
        );
    }

    #[cfg(feature = "controls")]
    mod qa_token_to_register {
        use super::*;
        negative_control!(
        qa_self_hosted_jobs_have_no_pr_trigger_and_no_token,
        "the run's token handed to the registration",
        expected = "win-gpu.yml/wsl-register hands a job a token or secret",
        check_no_pr_no_token(
            &with_win_gpu(edited(
                &read(WORKFLOW),
                "          WSL_CACHE_HIT: ${{ steps.cache.outcome }}\n",
                "          WSL_CACHE_HIT: ${{ steps.cache.outcome }}\n          GH: ${{ github.token }}\n"
            )),
            &[]
        )
    );
    }

    #[cfg(feature = "controls")]
    mod qa_actions_read {
        use super::*;
        negative_control!(
            qa_self_hosted_jobs_have_no_pr_trigger_and_no_token,
            "actions: read granted, which a ranged artifact download needs",
            expected = "win-gpu.yml: the token holds a permission beyond contents: read",
            check_no_pr_no_token(
                &with_win_gpu(edited(
                    &read(WORKFLOW),
                    "permissions:\n  contents: read\n",
                    "permissions:\n  contents: read\n  actions: read\n"
                )),
                &[]
            )
        );
    }

    #[cfg(feature = "controls")]
    mod qa_checkout_keeps_token {
        use super::*;
        negative_control!(
            qa_self_hosted_jobs_have_no_pr_trigger_and_no_token,
            "a checkout that keeps the token",
            expected = "win-gpu.yml/wsl-register leaves the token in the checkout",
            {
                // wsl-register's own checkout.
                let text = read(WORKFLOW);
                let job = text
                    .find("\n  wsl-register:\n")
                    .expect("qa control: wsl-register");
                let at = job
                    + text[job..]
                        .find("persist-credentials: false")
                        .expect("qa control: wsl-register's checkout");
                let text = format!(
                    "{}persist-credentials: true{}",
                    &text[..at],
                    &text[at + "persist-credentials: false".len()..]
                );
                check_no_pr_no_token(&with_win_gpu(text), &[])
            }
        );
    }

    #[cfg(feature = "controls")]
    mod qa_script_token {
        use super::*;
        negative_control!(
            qa_self_hosted_jobs_have_no_pr_trigger_and_no_token,
            "wsl.ps1 fetching with the run's token",
            expected = "wsl.ps1, which win-gpu.yml/wsl-register runs, handles a token",
            check_no_pr_no_token(
                &all_workflows(),
                &[(
                    "wsl.ps1",
                    format!(
                        "{}\n$h = @{{ Authorization = \"Bearer $env:GITHUB_TOKEN\" }}\n",
                        read(PS)
                    )
                )]
            )
        );
    }
}

mod download_retry {
    //! QA's tests for the Windows workflow's artifact downloads (PR #500, "win-gpu survives a download that ends short;
    //! job-only re-runs find their artifacts"), written from what the change must guarantee, not from how it is built:
    //!
    //! - a download that hangs, fails or ends short never reaches registration unretried;
    //! - the retried image is checked, its length and SHA-256 against those built, before registration;
    //! - the job fails, naming the artifact, when both tries fail;
    //! - a re-run of the failed jobs alone finds the artifacts by name, and a re-run of the uploading job replaces them;
    //! - the per-try time limits fit inside the job's limit, and a try's limit doesn't cut off a whole download.
    //!
    //! Off Windows there is no PowerShell, so the workflow is read and its steps' `if:` conditions are evaluated by a small
    //! model of GitHub Actions' step semantics (`continue-on-error`, `timeout-minutes`, `outcome` against `conclusion`,
    //! the implicit `success()`), driven through every pair of download results. Each test has its negative control
    //! (R-176): an edited copy of the workflow or script that breaks the guarantee, which the same check must reject.

    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    use validation::negative_control;
    use yaml_rust2::{Yaml, YamlLoader};

    const WORKFLOW: &str = ".github/workflows/win-gpu.yml";
    const PS: &str = ".github/scripts/wsl.ps1";
    const BUILD: &str = "scripts/wsl/build-image.sh";

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn read(rel: &str) -> String {
        std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }

    /// `text` with `from` replaced by `to`, once; the edit's target must be there.
    #[cfg(feature = "controls")]
    fn edited(text: &str, from: &str, to: &str) -> String {
        assert!(
            text.contains(from),
            "qa control: the edit's target is gone: {from}"
        );
        text.replacen(from, to, 1)
    }

    fn parse(text: &str) -> Yaml {
        YamlLoader::load_from_str(text)
            .expect("the workflow parses")
            .remove(0)
    }

    fn job<'a>(doc: &'a Yaml, name: &str) -> &'a Yaml {
        let job = &doc["jobs"][name];
        assert!(!job.is_badvalue(), "the workflow has no job {name}");
        job
    }

    fn steps(job: &Yaml) -> &[Yaml] {
        job["steps"].as_vec().expect("the job has steps")
    }

    fn text<'a>(step: &'a Yaml, key: &str) -> Option<&'a str> {
        step[key].as_str()
    }

    fn is_download(step: &Yaml) -> bool {
        text(step, "uses").is_some_and(|u| u.starts_with("actions/download-artifact@"))
    }

    fn is_upload(step: &Yaml) -> bool {
        text(step, "uses").is_some_and(|u| u.starts_with("actions/upload-artifact@"))
    }

    /// The artifact a download or upload step names, without its `-${{ … }}` suffix: `wsl-image`, `wsl-manifest`, ….
    fn artifact(step: &Yaml) -> String {
        let name = step["with"]["name"]
            .as_str()
            .expect("an artifact step names its artifact");
        name.split("-${{").next().unwrap().to_string()
    }

    /// One try of a download, as download-artifact v4.3.0 has been seen to end on the PC.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Try {
        /// Finished, the whole file written, `download-path` set.
        Whole,
        /// Stalled mid-stream and still exited 0: the step green, `download-path` set, part of the file written.
        Short,
        /// No output until its time limit ended it: outcome failure, no `download-path`, part of the file written.
        Hung,
        /// Failed outright: outcome failure, no `download-path`.
        Failed,
    }

    const TRIES: [Try; 4] = [Try::Whole, Try::Short, Try::Hung, Try::Failed];

    #[derive(Debug, Default)]
    struct Run {
        /// The target step ran, with each artifact's state then (`true` = the whole file is there).
        reached: Option<HashMap<String, bool>>,
        /// The job failed at a step: its `::error::` line, or its name.
        failed_with: Option<String>,
        /// A hang ran to the job's own limit: the job was cancelled.
        cancelled: bool,
        /// Downloads made, per artifact.
        downloads: HashMap<String, usize>,
        /// Minutes spent in hung downloads, each ended by its step's limit.
        hung_minutes: i64,
    }

    #[derive(Clone)]
    struct StepState {
        outcome: &'static str,
        conclusion: &'static str,
        download_path: bool,
    }

    /// Evaluates an `if:` condition, as GitHub Actions does for the terms the workflow uses: `&&` of `steps.<id>.outcome`,
    /// `.conclusion` or `.outputs.<name>` compared with `==` / `!=` to a quoted literal, and the status functions. A
    /// condition with no status function has an implicit `success()`.
    fn holds(cond: Option<&str>, states: &HashMap<String, StepState>, job_failed: bool) -> bool {
        let cond = cond.unwrap_or("success()").trim();
        let cond = cond
            .strip_prefix("${{")
            .and_then(|c| c.strip_suffix("}}"))
            .unwrap_or(cond)
            .trim();
        assert!(
            !cond.contains("||"),
            "the model reads only && conditions: {cond}"
        );
        let status = ["success()", "failure()", "always()", "cancelled()"];
        let mut value = if status.iter().any(|s| cond.contains(s)) {
            true
        } else {
            !job_failed
        };
        for term in cond.split("&&").map(str::trim) {
            let term_value = match term {
                "success()" => !job_failed,
                "failure()" => job_failed,
                "always()" => true,
                "cancelled()" => false,
                _ => {
                    let (lhs, rhs, equal) = if let Some((l, r)) = term.split_once("!=") {
                        (l.trim(), r.trim(), false)
                    } else if let Some((l, r)) = term.split_once("==") {
                        (l.trim(), r.trim(), true)
                    } else {
                        panic!("the model can't read the term {term}")
                    };
                    let literal = rhs
                        .strip_prefix('\'')
                        .and_then(|r| r.strip_suffix('\''))
                        .unwrap_or_else(|| panic!("the model reads only quoted literals: {rhs}"));
                    let path: Vec<&str> = lhs.split('.').collect();
                    assert_eq!(path[0], "steps", "the model reads only steps.*: {lhs}");
                    let state = states.get(path[1]).cloned().unwrap_or(StepState {
                        outcome: "",
                        conclusion: "",
                        download_path: false,
                    });
                    let actual: String = match &path[2..] {
                        ["outcome"] => state.outcome.into(),
                        ["conclusion"] => state.conclusion.into(),
                        ["outputs", "download-path"] => {
                            if state.download_path {
                                "C:\\runner\\_temp\\somewhere".into()
                            } else {
                                String::new()
                            }
                        }
                        other => panic!("the model can't read steps.{}.{other:?}", path[1]),
                    };
                    (actual == literal) == equal
                }
            };
            value &= term_value;
        }
        value
    }

    /// Runs `job`'s steps from its first download through the step whose script contains `target`, each artifact's
    /// downloads ending as `tries` gives, in order.
    fn simulate(doc: &Yaml, job_name: &str, target: &str, tries: &HashMap<&str, Vec<Try>>) -> Run {
        let job = job(doc, job_name);
        let job_limit = job["timeout-minutes"]
            .as_i64()
            .expect("the job has a time limit");
        let all = steps(job);
        let first = all
            .iter()
            .position(is_download)
            .expect("the job downloads an artifact");
        let mut run = Run::default();
        let mut states: HashMap<String, StepState> = HashMap::new();
        let mut whole: HashMap<String, bool> = HashMap::new();
        let mut job_failed = false;
        for step in &all[first..] {
            let id = text(step, "id").map(str::to_string);
            let script = text(step, "run").unwrap_or("");
            let continues = step["continue-on-error"].as_bool().unwrap_or(false);
            let record = |states: &mut HashMap<String, StepState>, s: StepState| {
                if let Some(id) = &id {
                    states.insert(id.clone(), s);
                }
            };
            if script.contains(target) {
                if holds(text(step, "if"), &states, job_failed) {
                    run.reached = Some(whole.clone());
                }
                return run;
            }
            if !holds(text(step, "if"), &states, job_failed) {
                record(
                    &mut states,
                    StepState {
                        outcome: "skipped",
                        conclusion: "skipped",
                        download_path: false,
                    },
                );
                continue;
            }
            let (succeeded, download_path) = if is_download(step) {
                let name = artifact(step);
                let n = run.downloads.entry(name.clone()).or_default();
                let t = *tries
                    .get(name.as_str())
                    .and_then(|ts| ts.get(*n))
                    .unwrap_or_else(|| panic!("the model has no try {} of {name}", *n + 1));
                *n += 1;
                match t {
                    Try::Whole => {
                        whole.insert(name, true);
                        (true, true)
                    }
                    Try::Short => {
                        whole.insert(name, false);
                        (true, true)
                    }
                    Try::Hung => {
                        match step["timeout-minutes"].as_i64() {
                            Some(limit) if limit < job_limit => run.hung_minutes += limit,
                            _ => {
                                run.cancelled = true;
                                return run;
                            }
                        }
                        whole.insert(name, false);
                        (false, false)
                    }
                    Try::Failed => {
                        whole.entry(name).or_insert(false);
                        (false, false)
                    }
                }
            } else if script.contains("check-image") {
                (whole.get("wsl-image").copied().unwrap_or(false), false)
            } else if script.contains("exit 1") && !script.contains("powershell") {
                (false, false)
            } else {
                (true, false)
            };
            let outcome = if succeeded { "success" } else { "failure" };
            let conclusion = if succeeded || continues {
                "success"
            } else {
                "failure"
            };
            record(
                &mut states,
                StepState {
                    outcome,
                    conclusion,
                    download_path,
                },
            );
            if !succeeded && !continues && !job_failed {
                job_failed = true;
                let message = script
                    .lines()
                    .find(|l| l.contains("::error::"))
                    .map(str::to_string)
                    .unwrap_or_else(|| text(step, "name").unwrap_or("").to_string());
                run.failed_with = Some(message);
            }
        }
        panic!("{job_name} has no step running {target}")
    }

    /// Every pair of tries of the image's download, through `wsl-register`.
    fn check_register(workflow: &str) {
        let doc = parse(workflow);
        for t1 in TRIES {
            for t2 in TRIES {
                let tries = HashMap::from([("wsl-image", vec![t1, t2])]);
                let run = simulate(&doc, "wsl-register", "wsl.ps1 register", &tries);
                let case = format!("tries {t1:?} then {t2:?}");
                assert!(
                    !run.cancelled,
                    "qa: a hung image download ran to the job's limit ({case})"
                );
                if let Some(state) = &run.reached {
                    assert!(
                        state.get("wsl-image").copied().unwrap_or(false),
                        "qa: registration reached an image that is not whole ({case})"
                    );
                }
                let any_whole = t1 == Try::Whole || t2 == Try::Whole;
                if any_whole {
                    assert!(
                        run.reached.is_some(),
                        "qa: a whole try never reached registration ({case}): failed with {:?}",
                        run.failed_with
                    );
                } else {
                    assert!(
                        run.reached.is_none(),
                        "qa: registration reached with no whole try ({case})"
                    );
                    let message = run.failed_with.clone().unwrap_or_default();
                    assert!(
                    message.contains("::error::") && message.contains("the image"),
                    "qa: both tries failed and the job didn't fail naming the image ({case}): {message:?}"
                );
                }
                if t1 == Try::Whole {
                    assert_eq!(
                        run.downloads.get("wsl-image").copied(),
                        Some(1),
                        "qa: a whole first try was downloaded again ({case})"
                    );
                }
            }
        }
    }

    #[test]
    fn qa_image_download_retries_and_registers_only_a_whole_image() {
        check_register(&read(WORKFLOW));
    }

    // The retry runs only when the first download failed outright, not when it ended short with exit 0.
    negative_control!(
        qa_image_download_retries_and_registers_only_a_whole_image,
        "a retry that skips a short first try must fail",
        expected = "qa: a whole try never reached registration (tries Short then Whole)",
        check_register(&edited(
            &read(WORKFLOW),
            "if: steps.image-check.outcome != 'success'\n",
            "if: steps.image.outcome != 'success'\n"
        ))
    );

    #[cfg(feature = "controls")]
    mod qa_image_download_hang_control {
        use super::*;
        // The first try has no limit of its own: a hang runs to the job's.
        negative_control!(
            qa_image_download_retries_and_registers_only_a_whole_image,
            "a first try with no time limit of its own must fail",
            expected = "qa: a hung image download ran to the job's limit",
            check_register(&edited(
                &read(WORKFLOW),
                "        id: image\n        timeout-minutes: 25\n",
                "        id: image\n"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_image_retry_unchecked_control {
        use super::*;
        // The stop step looks at the second download's own outcome, so a short second try, exit 0, goes unchecked.
        negative_control!(
            qa_image_download_retries_and_registers_only_a_whole_image,
            "an unchecked retried image must fail",
            expected = "qa: registration reached an image that is not whole",
            check_register(&edited(
                &read(WORKFLOW),
                "&& steps.image-check-again.outcome != 'success'",
                "&& steps.image-again.outcome != 'success'"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_image_failure_unnamed_control {
        use super::*;
        // The stop step fails without naming the image.
        negative_control!(
            qa_image_download_retries_and_registers_only_a_whole_image,
            "a failure that doesn't name the image must fail",
            expected = "qa: both tries failed and the job didn't fail naming the image",
            check_register(&edited(&read(WORKFLOW), "twice (the image)", "twice"))
        );
    }

    #[cfg(feature = "controls")]
    mod qa_image_failure_missing_control {
        use super::*;
        // No stop step: both tries bad and the job goes on to register.
        negative_control!(
            qa_image_download_retries_and_registers_only_a_whole_image,
            "a job that goes on after two bad tries must fail",
            expected = "qa: registration reached",
            check_register(&edited(
                &read(WORKFLOW),
                "the length and SHA-256 built'\n          exit 1\n",
                "the length and SHA-256 built'\n          exit 0\n"
            ))
        );
    }

    /// `wsl-proofs`' two small downloads: each retried after a hang or a failure, and the job failing naming it when
    /// both tries fail.
    fn check_proofs(workflow: &str) {
        let doc = parse(workflow);
        for (name, word) in [("wsl-manifest", "manifest"), ("wsl-parity", "parity")] {
            for t1 in [Try::Whole, Try::Hung, Try::Failed] {
                for t2 in [Try::Whole, Try::Hung, Try::Failed] {
                    let mut tries = HashMap::from([
                        ("wsl-manifest", vec![Try::Whole, Try::Whole]),
                        ("wsl-parity", vec![Try::Whole, Try::Whole]),
                    ]);
                    tries.insert(name, vec![t1, t2]);
                    let run = simulate(&doc, "wsl-proofs", "wsl.ps1 proofs", &tries);
                    let case = format!("{name}: tries {t1:?} then {t2:?}");
                    assert!(
                        !run.cancelled,
                        "qa: a hung download ran to the job's limit ({case})"
                    );
                    if t1 == Try::Whole || t2 == Try::Whole {
                        assert!(
                            run.reached.is_some(),
                            "qa: a whole try never reached the proofs ({case}): failed with {:?}",
                            run.failed_with
                        );
                    } else {
                        assert!(
                            run.reached.is_none(),
                            "qa: the proofs ran with no download ({case})"
                        );
                        let message = run.failed_with.clone().unwrap_or_default();
                        assert!(
                        message.contains("::error::") && message.contains(word),
                        "qa: both tries failed and the job didn't fail naming the {word} ({case}): {message:?}"
                    );
                    }
                }
            }
        }
    }

    #[test]
    fn qa_proofs_downloads_retry_and_fail_naming_the_artifact() {
        check_proofs(&read(WORKFLOW));
    }

    // The parity results' retry is gone: a failed first try and the job stops though a second would have been whole.
    negative_control!(
        qa_proofs_downloads_retry_and_fail_naming_the_artifact,
        "a download with no retry must fail",
        expected = "qa: a whole try never reached the proofs (wsl-parity",
        check_proofs(&edited(
            &read(WORKFLOW),
            "if: steps.parity.outputs.download-path == ''\n",
            "if: steps.parity.outputs.download-path != ''\n"
        ))
    );

    #[cfg(feature = "controls")]
    mod qa_proofs_hang_control {
        use super::*;
        // The manifest's first try has no limit of its own.
        negative_control!(
            qa_proofs_downloads_retry_and_fail_naming_the_artifact,
            "a manifest try with no time limit must fail",
            expected = "qa: a hung download ran to the job's limit (wsl-manifest",
            check_proofs(&edited(
                &read(WORKFLOW),
                "        id: manifest\n        timeout-minutes: 5\n",
                "        id: manifest\n"
            ))
        );
    }

    /// Every artifact a job downloads is uploaded under the same name, a name without the attempt, and the upload
    /// overwrites: a re-run of the failed jobs alone (a new attempt) finds the first attempt's, and a re-run of the
    /// uploading job replaces it rather than failing on a name already taken.
    fn check_names(workflow: &str) {
        let doc = parse(workflow);
        let jobs = doc["jobs"].as_hash().expect("the workflow has jobs");
        let mut uploads: Vec<(&str, bool)> = Vec::new();
        let mut downloads: Vec<&str> = Vec::new();
        for (_, job) in jobs {
            let Some(steps) = job["steps"].as_vec() else {
                continue;
            };
            for step in steps {
                let name = step["with"]["name"].as_str();
                if is_upload(step) {
                    let overwrite = step["with"]["overwrite"].as_bool().unwrap_or(false);
                    uploads.push((name.expect("an upload names its artifact"), overwrite));
                } else if is_download(step) {
                    downloads.push(name.expect("a download names its artifact"));
                }
            }
        }
        assert!(!downloads.is_empty(), "qa: the workflow downloads nothing");
        for name in downloads {
            assert!(
            !name.contains("run_attempt"),
            "qa: a download names the run's attempt, which a re-run of the failed jobs changes: {name}"
        );
            let matching: Vec<bool> = uploads
                .iter()
                .filter(|(u, _)| *u == name)
                .map(|(_, o)| *o)
                .collect();
            assert!(!matching.is_empty(), "qa: no upload is named {name}");
            assert!(
            matching.iter().all(|o| *o),
            "qa: the upload of {name} doesn't overwrite, so a re-run of its job can't replace it"
        );
        }
    }

    #[test]
    fn qa_reruns_find_their_artifacts_by_name() {
        check_names(&read(WORKFLOW));
    }

    // The image's upload names the attempt again; its download doesn't.
    negative_control!(
    qa_reruns_find_their_artifacts_by_name,
    "an upload that names the attempt must fail",
    expected = "qa: no upload is named wsl-image-",
    check_names(&edited(
        &read(WORKFLOW),
        "name: wsl-image-${{ github.run_id }}\n          path: ${{ runner.temp }}/wsl-image\n          retention-days",
        "name: wsl-image-${{ github.run_id }}-${{ github.run_attempt }}\n          path: ${{ runner.temp }}/wsl-image\n          retention-days"
    ))
);

    #[cfg(feature = "controls")]
    mod qa_names_overwrite_control {
        use super::*;
        // The parity results' upload doesn't overwrite.
        negative_control!(
        qa_reruns_find_their_artifacts_by_name,
        "an upload that doesn't overwrite must fail",
        expected = "qa: the upload of wsl-parity-",
        check_names(&edited(
            &read(WORKFLOW),
            "path: ${{ runner.temp }}/wsl-parity\n          retention-days: 90\n          overwrite: true\n",
            "path: ${{ runner.temp }}/wsl-parity\n          retention-days: 90\n"
        ))
    );
    }

    #[cfg(feature = "controls")]
    mod qa_names_attempt_control {
        use super::*;
        // Both sides name the attempt again: they match, but a re-run of the failed jobs looks for an attempt never made.
        negative_control!(
            qa_reruns_find_their_artifacts_by_name,
            "a download that names the attempt must fail",
            expected = "qa: a download names the run's attempt",
            check_names(&read(WORKFLOW).replace(
                "wsl-manifest-${{ github.run_id }}\n",
                "wsl-manifest-${{ github.run_id }}-${{ github.run_attempt }}\n"
            ))
        );
    }

    /// The slower of the two whole downloads of the image on the PC, in minutes: 16 min 27.8 s (run 42954587933, the
    /// evidence the workflow cites).
    const SLOWER_WHOLE_IMAGE_MINUTES: f64 = 16.0 + 27.8 / 60.0;
    /// The rest of `wsl-register`'s time, in minutes, as the workflow's own budget states it: reaching the download (4),
    /// the two checks' SHA-256 (5), and the registration (31).
    const REST_OF_REGISTER: i64 = 4 + 5 + 31;

    /// A try's limit lets a whole download finish; two tries that each run to their limit, and the rest of the job, fit in
    /// the job's limit; and every download of `wsl-proofs` is limited well inside its job's.
    fn check_limits(workflow: &str) {
        let doc = parse(workflow);
        let register = job(&doc, "wsl-register");
        let job_limit = register["timeout-minutes"]
            .as_i64()
            .expect("wsl-register has a limit");
        let image: Vec<i64> = steps(register)
            .iter()
            .filter(|s| is_download(s) && artifact(s) == "wsl-image")
            .map(|s| {
                s["timeout-minutes"]
                    .as_i64()
                    .expect("qa: an image download has no time limit of its own")
            })
            .collect();
        assert_eq!(
            image.len(),
            2,
            "qa: the image is not downloaded at most twice"
        );
        for limit in &image {
            assert!(
            *limit as f64 > SLOWER_WHOLE_IMAGE_MINUTES,
            "qa: a try's limit of {limit} min cuts off a whole download ({SLOWER_WHOLE_IMAGE_MINUTES:.2} min)"
        );
        }
        let worst = image.iter().sum::<i64>() + REST_OF_REGISTER;
        assert!(
        worst <= job_limit,
        "qa: two tries to their limits and the rest take {worst} min, over wsl-register's {job_limit}"
    );
        let proofs = job(&doc, "wsl-proofs");
        let proofs_limit = proofs["timeout-minutes"]
            .as_i64()
            .expect("wsl-proofs has a limit");
        let downloads: i64 = steps(proofs)
            .iter()
            .filter(|s| is_download(s))
            .map(|s| {
                s["timeout-minutes"]
                    .as_i64()
                    .expect("qa: a proofs download has no time limit of its own")
            })
            .sum();
        assert!(
            downloads < proofs_limit,
            "qa: wsl-proofs' downloads can take {downloads} min, its whole limit {proofs_limit}"
        );
    }

    #[test]
    fn qa_download_limits_fit_inside_the_job() {
        check_limits(&read(WORKFLOW));
    }

    // Each try gets 40 minutes: two of them and the rest no longer fit in 90.
    negative_control!(
    qa_download_limits_fit_inside_the_job,
    "tries too long for the job must fail",
    expected = "qa: two tries to their limits and the rest take",
    check_limits(&read(WORKFLOW).replace(
        "        timeout-minutes: 25\n        continue-on-error: true\n        uses: actions/download-artifact",
        "        timeout-minutes: 40\n        continue-on-error: true\n        uses: actions/download-artifact"
    ))
);

    #[cfg(feature = "controls")]
    mod qa_limits_short_try_control {
        use super::*;
        // A try's limit below the slower whole download.
        negative_control!(
            qa_download_limits_fit_inside_the_job,
            "a try that cuts off a whole download must fail",
            expected = "qa: a try's limit of 15 min cuts off a whole download",
            check_limits(&edited(
                &read(WORKFLOW),
                "        id: image\n        timeout-minutes: 25\n",
                "        id: image\n        timeout-minutes: 15\n"
            ))
        );
    }

    /// The body of `name`'s definition in `script`, through its closing brace at the start of a line.
    fn ps_function<'a>(script: &'a str, name: &str) -> Option<&'a str> {
        let start = script.find(&format!("function {name}("))?;
        let rest = &script[start..];
        let end = rest.find("\n}").map(|e| e + 2).unwrap_or(rest.len());
        Some(&rest[..end])
    }

    /// The text of `verb`'s arm of wsl.ps1's switch, through to the next arm.
    fn ps_arm_only<'a>(script: &'a str, verb: &str) -> &'a str {
        let open = format!("    '{verb}' {{");
        let start = script
            .find(&open)
            .unwrap_or_else(|| panic!("qa: wsl.ps1 has no {verb} verb"));
        let rest = &script[start + open.len()..];
        let end = rest.find("\n    '").unwrap_or(rest.len());
        &rest[..end]
    }

    /// The words of `arm` that name a function `script` defines, each with its byte offset in `arm` and its body.
    fn ps_calls<'a>(script: &'a str, arm: &str) -> Vec<(usize, &'a str)> {
        let mut calls = Vec::new();
        let mut offset = 0;
        for word in arm.split(|c: char| !(c.is_alphanumeric() || c == '-')) {
            let at = offset;
            offset += word.len() + 1;
            if word.contains('-') {
                if let Some(body) = ps_function(script, word) {
                    calls.push((at, body));
                }
            }
        }
        calls
    }

    /// `check-image`, which the workflow runs after each try, and `register`, before its import, each check the image's
    /// length (from `rootfs.bytes`) and its SHA-256 (from `rootfs.sha256`), failing on a short copy by name.
    fn check_ps(script: &str) {
        for verb in ["check-image", "register"] {
            let arm = ps_arm_only(script, verb);
            let mut seen = arm.to_string();
            for (_, body) in ps_calls(script, arm) {
                seen.push('\n');
                seen.push_str(body);
            }
            for needle in ["rootfs.bytes", "rootfs.sha256", ".Length", "Get-Sha256"] {
                assert!(
                    seen.contains(needle),
                    "qa: wsl.ps1 {verb} doesn't check the image by {needle}"
                );
            }
            assert!(
                seen.contains("short"),
                "qa: wsl.ps1 {verb} doesn't name a short copy"
            );
        }
        let register = ps_arm_only(script, "register");
        let import = register
            .find("--import")
            .expect("qa: register imports nothing");
        let check = register.find("rootfs.bytes").into_iter().chain(
            ps_calls(script, register)
                .into_iter()
                .filter(|(_, body)| body.contains("rootfs.bytes"))
                .map(|(at, _)| at),
        );
        assert!(
            check.min().is_some_and(|at| at < import),
            "qa: wsl.ps1 register imports before it checks the image's length"
        );
    }

    #[test]
    fn qa_each_try_and_registration_check_the_image() {
        check_ps(&read(PS));
    }

    // check-image looks only at the hash: a short copy is not named as one.
    negative_control!(
    qa_each_try_and_registration_check_the_image,
    "a check without the length must fail",
    expected = "qa: wsl.ps1 check-image doesn't check the image by rootfs.bytes",
    check_ps(&edited(
        &read(PS),
        "    'check-image' {\n        Assert-Image $env:WSL_IMAGE\n",
        "    'check-image' {\n        $null = Get-Sha256 (Join-Path $env:WSL_IMAGE 'rootfs.tar.gz')\n"
    ))
);

    /// The line of build-image.sh that writes `rootfs.bytes`, run in bash on a file of known length, writes that length
    /// as bare digits, which is what the check reads (`^[0-9]+$`), and only that.
    #[cfg(unix)]
    fn check_length_file(build: &str) {
        let line = build
            .lines()
            .find(|l| l.contains("rootfs.bytes") && !l.trim_start().starts_with('#'))
            .expect("qa: build-image.sh writes no rootfs.bytes");
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "qa-win-download-retry-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let length = 98_765usize;
        std::fs::write(dir.join("rootfs.tar.gz"), vec![7u8; length]).unwrap();
        let status = std::process::Command::new("bash")
            .arg("-c")
            .arg(format!("set -euo pipefail; out=\"$1\"; {line}"))
            .arg("bash")
            .arg(&dir)
            .status()
            .expect("bash runs");
        let written = std::fs::read_to_string(dir.join("rootfs.bytes")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            status.success(),
            "qa: build-image.sh's rootfs.bytes line failed: {line}"
        );
        assert_eq!(
            written,
            length.to_string(),
            "qa: rootfs.bytes is not the image's length as bare digits"
        );
    }

    #[cfg(unix)]
    #[test]
    fn qa_build_writes_the_images_length() {
        check_length_file(&read(BUILD));
    }

    // `wc -c` given the file by name writes its name after the length.
    #[cfg(unix)]
    negative_control!(
        qa_build_writes_the_images_length,
        "a length file holding more than the length must fail",
        expected = "qa: rootfs.bytes is not the image's length as bare digits",
        check_length_file(&edited(
            &read(BUILD),
            "wc -c < \"$out/rootfs.tar.gz\"",
            "wc -c \"$out/rootfs.tar.gz\""
        ))
    );
}
