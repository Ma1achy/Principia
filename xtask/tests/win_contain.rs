//! `.github/scripts/win_contain.ps1`, Windows' counterpart of `scripts/contain.sh` (the owner's CI shape order of 8 Nov
//! 2026, step 1: "run tests and mutants inside a Job Object with kill-on-close, a process limit and an 8 GiB per-process
//! memory cap (REQ-VAL-181's equivalent of prlimit). Prove it with the same kill test contain.sh check uses."), and
//! `win-gpu.yml`'s `win-contain`, the job on the self-hosted runner that proves it.
//!
//! Off Windows there is no PowerShell, so, as `ci_self_hosted.rs` does with the .git guard, these read the script and the
//! workflow: the limits it sets and their values, the order in which it starts its command, the scenarios its check runs,
//! and that the job runs only when dispatched for it alone. The proof itself is `win_contain.ps1 check`, run by that job on the runner. Each test has
//! its negative controls (R-176).

use std::path::{Path, PathBuf};

use validation::negative_control;
use yaml_rust2::{Yaml, YamlLoader};

const SCRIPT: &str = ".github/scripts/win_contain.ps1";
const CONTAIN: &str = "scripts/contain.sh";
const WORKFLOW: &str = ".github/workflows/win-gpu.yml";
const JOB: &str = "win-contain";
/// The job's whole condition: the runner's guard, then a dispatch naming this job alone; never a push, the schedule or
/// `all`, until the proof has passed.
const DISPATCH_ONLY: &str = "github.repository == 'Ma1achy/Principia' && github.actor == 'Ma1achy' && github.event_name == 'workflow_dispatch' && inputs.only == 'win-contain'";
/// The check's step, started fail closed through the record, as `ci_self_hosted.rs` asks of every script.
const CHECK_CALL: &str = "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File .github\\scripts\\win_measure.ps1 run contain-check powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File .github\\scripts\\win_contain.ps1 check";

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

/// The number after `prefix` on the line that starts with it, after leading spaces.
fn number_after(text: &str, prefix: &str) -> Option<u64> {
    text.lines()
        .find_map(|l| l.trim_start().strip_prefix(prefix))
        .and_then(|rest| {
            rest.split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|n| n.parse().ok())
        })
}

/// The number in contain.sh's `prlimit --as=` probe: REQ-VAL-181's cap as Linux CI applies it.
fn prlimit_cap(contain: &str) -> u64 {
    let at = contain
        .find("prlimit --as=")
        .unwrap_or_else(|| panic!("{CONTAIN} has no `prlimit --as=`"));
    contain[at + "prlimit --as=".len()..]
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{CONTAIN}'s `prlimit --as=` has no number"))
}

// ---- The three limits ---------------------------------------------------------------------------------------------

fn check_limits(script: &str, contain: &str) {
    for line in [
        "public const uint KillOnJobClose = 0x2000;",
        "public const uint ActiveProcess = 0x8;",
        "public const uint ProcessMemory = 0x100;",
        "public const uint Limits = KillOnJobClose | ActiveProcess | ProcessMemory;",
        "info.Basic.LimitFlags = Limits;",
        "info.Basic.ActiveProcessLimit = processLimit;",
        "info.ProcessMemoryLimit = new UIntPtr(memoryCap);",
    ] {
        assert!(
            script.lines().any(|l| l.trim() == line),
            "{SCRIPT} doesn't set the job's limits as the order asks: no `{line}`"
        );
    }
    let cap = number_after(script, "$MemoryCap = ").expect("no $MemoryCap");
    assert_eq!(
        cap,
        prlimit_cap(contain),
        "{SCRIPT}'s memory cap isn't REQ-VAL-181's, as {CONTAIN} applies it"
    );
    let limit = number_after(script, "$ProcessLimit = ").expect("no $ProcessLimit");
    let low = number_after(script, "$CheckProcessLimit = ").expect("no $CheckProcessLimit");
    assert!(
        0 < low && low < limit,
        "{SCRIPT}'s check doesn't test the process limit below the one runs get: {low} against {limit}"
    );
}

#[test]
fn win_contain_sets_the_three_limits() {
    check_limits(&read(SCRIPT), &read(CONTAIN));
    job_object::cap_is_eight_gib();
}

negative_control!(
    win_contain_sets_the_three_limits,
    "kill-on-close dropped from the job's flags",
    expected = "doesn't set the job's limits as the order asks",
    check_limits(
        &edited(
            &read(SCRIPT),
            "Limits = KillOnJobClose | ActiveProcess | ProcessMemory;",
            "Limits = ActiveProcess | ProcessMemory;"
        ),
        &read(CONTAIN)
    )
);

mod cap {
    use super::*;
    negative_control!(
        win_contain_sets_the_three_limits,
        "a cap one byte off REQ-VAL-181's",
        expected = "memory cap isn't REQ-VAL-181's",
        check_limits(
            &edited(
                &read(SCRIPT),
                "$MemoryCap = 8589934592",
                "$MemoryCap = 8589934593"
            ),
            &read(CONTAIN)
        )
    );
}

mod low_limit {
    use super::*;
    negative_control!(
        win_contain_sets_the_three_limits,
        "the check's low limit at the runs' limit, so scenario 45 never runs",
        expected = "doesn't test the process limit below the one runs get",
        check_limits(
            &edited(
                &read(SCRIPT),
                "$CheckProcessLimit = 6",
                "$CheckProcessLimit = 1024"
            ),
            &read(CONTAIN)
        )
    );
}

// ---- The command is in the job before it runs a line ----------------------------------------------------------------

/// The body of the C# `Run`.
fn run_body(script: &str) -> &str {
    let start = script
        .find("public static int Run(")
        .unwrap_or_else(|| panic!("{SCRIPT} has no Run"));
    let end = script[start..]
        .find("\n    }\n")
        .unwrap_or_else(|| panic!("{SCRIPT}'s Run has no end"));
    &script[start..start + end]
}

/// The body of the C# `Start`.
fn start_body(script: &str) -> &str {
    let start = script
        .find("static ProcessInformation Start(")
        .unwrap_or_else(|| panic!("{SCRIPT} has no Start"));
    let end = script[start..]
        .find("\n    }\n")
        .unwrap_or_else(|| panic!("{SCRIPT}'s Start has no end"));
    &script[start..start + end]
}

fn check_start_order(script: &str) {
    let body = run_body(script);
    // Whether `a` comes before `b` in Run, both being there.
    let before = |a: &str, b: &str| match (body.find(a), body.find(b)) {
        (Some(a), Some(b)) => a < b,
        _ => false,
    };
    assert!(
        body.contains("Start(line.ToString(), CreateSuspended | CreateNewConsole, true, job)"),
        "{SCRIPT} doesn't start its command suspended, in its job, on a console of its own"
    );
    // Created in the job: PROC_THREAD_ATTRIBUTE_JOB_LIST, so there is no moment the command is outside it.
    let start = start_body(script);
    assert!(
        script.contains("static readonly IntPtr JobListAttribute = new IntPtr(0x2000D);")
            && script.contains("const uint ExtendedStartupInfoPresent = 0x80000;")
            && start.contains("Marshal.WriteIntPtr(jobs, job);")
            && start.contains("UpdateProcThreadAttribute(list, 0, JobListAttribute, jobs,")
            && start.contains("si.AttributeList = list;")
            && start.contains("flags |= ExtendedStartupInfoPresent;"),
        "{SCRIPT} doesn't create its command in the job"
    );
    // A console that exists, which CREATE_NO_WINDOW doesn't promise, with its window hidden.
    assert!(
        script.contains("const uint CreateNewConsole = 0x10;")
            && script.contains("const short HideWindow = 0;")
            && start.contains("si.Info.Flags = UseStdHandles | UseShowWindow;")
            && start.contains("si.Info.ShowWindow = HideWindow;"),
        "{SCRIPT} doesn't give its command a hidden console of its own"
    );
    assert!(
        before("NewJob(", "Start(")
            && before("Start(", "IsProcessInJob(pi.Process, job, out inJob)")
            && before(
                "IsProcessInJob(pi.Process, job, out inJob)",
                "ResumeThread("
            )
            && body.contains("if (!asked || !inJob) {"),
        "{SCRIPT} lets its command run before it is in the job"
    );
    assert!(
        before("WaitForSingleObject(", "TerminateJobObject(")
            && before("TerminateJobObject(", "ActiveProcesses(job)"),
        "{SCRIPT} doesn't end what its command left, and wait for it"
    );
}

#[test]
fn win_contain_starts_its_command_inside_the_job() {
    check_start_order(&read(SCRIPT));
}

negative_control!(
    win_contain_starts_its_command_inside_the_job,
    "the command resumed before its job is read back",
    expected = "lets its command run before it is in the job",
    check_start_order(&{
        let script = read(SCRIPT);
        let body = run_body(&script).to_owned();
        let check = "        bool asked = IsProcessInJob(pi.Process, job, out inJob);";
        let resume = "        if (ResumeThread(pi.Thread) == 0xFFFFFFFF) {";
        let swapped = edited(&edited(&body, check, "@@CHECK@@"), resume, "@@RESUME@@")
            .replacen("@@CHECK@@", resume, 1)
            .replacen("@@RESUME@@", check, 1);
        script.replacen(&body, &swapped, 1)
    })
);

mod suspended {
    use super::*;
    negative_control!(
        win_contain_starts_its_command_inside_the_job,
        "the command started running",
        expected = "doesn't start its command suspended",
        check_start_order(&edited(
            &read(SCRIPT),
            "CreateSuspended | CreateNewConsole, true, job",
            "CreateNewConsole, true, job"
        ))
    );
}

mod job_list {
    use super::*;
    negative_control!(
        win_contain_starts_its_command_inside_the_job,
        "the attribute list built and never passed",
        expected = "doesn't create its command in the job",
        check_start_order(&edited(
            &read(SCRIPT),
            "flags |= ExtendedStartupInfoPresent;",
            ""
        ))
    );
}

mod job_list_value {
    use super::*;
    negative_control!(
        win_contain_starts_its_command_inside_the_job,
        "the wrong attribute, 0x2000C, set",
        expected = "doesn't create its command in the job",
        check_start_order(&edited(
            &read(SCRIPT),
            "new IntPtr(0x2000D)",
            "new IntPtr(0x2000C)"
        ))
    );
}

mod no_window {
    use super::*;
    negative_control!(
        win_contain_starts_its_command_inside_the_job,
        "CREATE_NO_WINDOW in place of a console of its own",
        expected = "doesn't give its command a hidden console of its own",
        check_start_order(&edited(
            &read(SCRIPT),
            "const uint CreateNewConsole = 0x10;",
            "const uint CreateNewConsole = 0x08000000;"
        ))
    );
}

mod shown {
    use super::*;
    negative_control!(
        win_contain_starts_its_command_inside_the_job,
        "the console's window not hidden",
        expected = "doesn't give its command a hidden console of its own",
        check_start_order(&edited(
            &read(SCRIPT),
            "si.Info.Flags = UseStdHandles | UseShowWindow;",
            "si.Info.Flags = UseStdHandles;"
        ))
    );
}

mod left {
    use super::*;
    negative_control!(
        win_contain_starts_its_command_inside_the_job,
        "nothing ends what the command left",
        expected = "doesn't end what its command left",
        check_start_order(&edited(
            &read(SCRIPT),
            "        TerminateJobObject(job, 1);\n",
            ""
        ))
    );
}

// ---- The check runs contain.sh check's scenarios --------------------------------------------------------------------

/// The text of the script's `<verb>` arm.
fn arm<'a>(script: &'a str, verb: &str) -> &'a str {
    let head = format!("\n    '{verb}' {{\n");
    let start = script
        .find(&head)
        .unwrap_or_else(|| panic!("{SCRIPT} has no `{verb}`"));
    let end = script[start + 1..]
        .find("\n    }\n")
        .unwrap_or_else(|| panic!("{SCRIPT}'s `{verb}` has no end"));
    &script[start..start + 1 + end]
}

fn check_scenarios(script: &str) {
    let probe = arm(script, "probe");
    for code in [41, 43, 44, 45, 46] {
        assert!(
            probe.contains(&format!("exit {code}")),
            "{SCRIPT}'s probe never fails scenario {code}"
        );
    }
    assert!(
        probe.contains("probe: 42 gap"),
        "{SCRIPT}'s probe doesn't report scenario 42, the gap"
    );
    let check = arm(script, "check");
    for (mode, what) in [
        (
            "$shell + 'run' + $shell + @('probe', $Outer.Id, $ProcessLimit, 1)",
            "run",
        ),
        (
            "$shell + 'run' + $shell + 'run' + $shell + @('probe', $Outer.Id, $ProcessLimit, 2)",
            "run nested in run",
        ),
        (
            "$shell + 'run' + $shell + @('probe', $Outer.Id, $CheckProcessLimit, 1)",
            "run at the low limit",
        ),
        ("$shell + 'run' + $shell + 'hold'", "kill-on-close"),
    ] {
        assert!(
            check.contains(mode),
            "{SCRIPT}'s check doesn't run the mode {what}"
        );
    }
    for (step, what) in [
        (
            "Get-Marked $OuterMark",
            "the control finding the outside process",
        ),
        (
            "Commit([uint64]($MemoryCap + 65536))",
            "the control's commit",
        ),
        ("$leak = Get-Marked $LeakMark", "the leftover listing"),
        (
            "Stop-Process -Id $wrapper.Id -Force\n",
            "the run's process killed",
        ),
    ] {
        assert!(check.contains(step), "{SCRIPT}'s check lacks {what}");
    }
    assert!(
        check.contains("if ($env:PRIN_CONTAIN -ne 'required')")
            && arm(script, "run").contains("if ($env:PRIN_CONTAIN -ne 'required')"),
        "{SCRIPT} doesn't take PRIN_CONTAIN=required as contain.sh does"
    );
}

#[test]
fn win_contain_check_runs_every_scenario() {
    check_scenarios(&read(SCRIPT));
}

negative_control!(
    win_contain_check_runs_every_scenario,
    "the breakaway scenario dropped from the probe",
    expected = "probe never fails scenario 46",
    check_scenarios(&read(SCRIPT).replace("exit 46", "exit 0"))
);

mod nested {
    use super::*;
    negative_control!(
        win_contain_check_runs_every_scenario,
        "the nested mode dropped",
        expected = "doesn't run the mode run nested in run",
        check_scenarios(&edited(
            &read(SCRIPT),
            "$shell + 'run' + $shell + 'run' + $shell + @('probe', $Outer.Id, $ProcessLimit, 2)",
            "$shell + 'run' + $shell + @('probe', $Outer.Id, $ProcessLimit, 2)"
        ))
    );
}

mod close {
    use super::*;
    negative_control!(
        win_contain_check_runs_every_scenario,
        "the run's process never killed",
        expected = "lacks the run's process killed",
        check_scenarios(&edited(
            &read(SCRIPT),
            "Stop-Process -Id $wrapper.Id -Force\n",
            "\n"
        ))
    );
}

// ---- Scenario 45 gives its slots back; 46 counts only the breakaway refusal -------------------------------------------

/// The text of `text` from `from` to the next `to` after it, or None if either is missing.
fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let start = text.find(from)?;
    let end = text[start..].find(to)?;
    Some(&text[start..start + end])
}

fn check_slots(script: &str) {
    let probe = arm(script, "probe");
    // Scenario 45, from its base count to the console read that starts 43.
    let s45 = between(
        probe,
        "$base = [PrinContain]::ActiveProcesses",
        "probe: 43:",
    )
    .unwrap_or("");
    assert!(
        s45.contains("if ($child -gt 0) { $started += $child }")
            && s45.contains("foreach ($c in $started) { [PrinContain]::Kill($c) | Out-Null }"),
        "{SCRIPT}'s scenario 45 doesn't end the children it started"
    );
    assert!(
        s45.contains(
            "while (($active = [PrinContain]::ActiveProcesses([IntPtr]::Zero)) -gt $base)"
        ),
        "{SCRIPT}'s scenario 45 doesn't wait for its slots to come back"
    );
    assert_eq!(
        number_after(script, "$BreakawayRefused = "),
        Some(5),
        "{SCRIPT} doesn't take ERROR_ACCESS_DENIED as the breakaway refusal"
    );
    // Scenario 46's breakaway start, from its slot check to the child it leaves behind.
    let s46 = between(probe, "probe: 46: no slot free", "$left = ").unwrap_or("");
    assert!(
        probe.contains("if ($active -ge [int]$limit) { \"probe: 46: no slot free"),
        "{SCRIPT}'s scenario 46 doesn't make sure a slot is free"
    );
    assert!(
        s46.contains("if ($broke -ne -$BreakawayRefused) {"),
        "{SCRIPT}'s scenario 46 accepts any refusal of the breakaway start"
    );
}

#[test]
fn win_contain_low_limit_frees_its_slots() {
    check_slots(&read(SCRIPT));
}

negative_control!(
    win_contain_low_limit_frees_its_slots,
    "scenario 45's children left holding the job's slots",
    expected = "doesn't end the children it started",
    check_slots(&edited(
        &read(SCRIPT),
        "foreach ($c in $started) { [PrinContain]::Kill($c) | Out-Null }",
        ""
    ))
);

mod slot_wait {
    use super::*;
    negative_control!(
        win_contain_low_limit_frees_its_slots,
        "scenario 45 not waiting for its slots",
        expected = "doesn't wait for its slots to come back",
        check_slots(&edited(&read(SCRIPT), ")) -gt $base)", ")) -gt $base + 1)"))
    );
}

mod any_refusal {
    use super::*;
    negative_control!(
        win_contain_low_limit_frees_its_slots,
        "scenario 46 accepting the process limit's refusal",
        expected = "accepts any refusal of the breakaway start",
        check_slots(&edited(
            &read(SCRIPT),
            "if ($broke -ne -$BreakawayRefused) {",
            "if ($false) {"
        ))
    );
}

mod refusal_code {
    use super::*;
    negative_control!(
        win_contain_low_limit_frees_its_slots,
        "the process limit's error taken as the breakaway refusal",
        expected = "doesn't take ERROR_ACCESS_DENIED",
        check_slots(&edited(
            &read(SCRIPT),
            "$BreakawayRefused = 5",
            "$BreakawayRefused = 1816"
        ))
    );
}

mod no_free_slot {
    use super::*;
    negative_control!(
        win_contain_low_limit_frees_its_slots,
        "scenario 46 run with the job full",
        expected = "doesn't make sure a slot is free",
        check_slots(&edited(
            &read(SCRIPT),
            "if ($active -ge [int]$limit) { \"probe: 46: no slot free",
            "if ($false) { \"probe: 46: no slot free"
        ))
    );
}

/// Run's failure paths after the start close the process and thread handles; NUL's handle is checked and closed.
fn check_handles(script: &str) {
    let body = run_body(script);
    for (from, what) in [
        ("if (!asked || !inJob) {", "IsProcessInJob"),
        ("Exception e = Error(\"ResumeThread\");", "ResumeThread"),
    ] {
        let path = between(body, from, "throw e;").unwrap_or("");
        assert!(
            path.contains("CloseHandle(pi.Thread);") && path.contains("CloseHandle(pi.Process);"),
            "{SCRIPT}'s Run leaves the handles open when {what} fails"
        );
    }
    assert!(
        script.contains("if (h == new IntPtr(-1)) throw Error(\"CreateFile NUL\");")
            && script.contains("if (nul != IntPtr.Zero) CloseHandle(nul);"),
        "{SCRIPT} doesn't check and close NUL's handle"
    );
}

#[test]
fn win_contain_closes_its_handles() {
    check_handles(&read(SCRIPT));
}

negative_control!(
    win_contain_closes_its_handles,
    "the handles left open when ResumeThread fails",
    expected = "leaves the handles open when ResumeThread fails",
    check_handles(&edited(
        &read(SCRIPT),
        "Exception e = Error(\"ResumeThread\");\n            CloseHandle(pi.Thread);\n            CloseHandle(pi.Process);\n",
        "Exception e = Error(\"ResumeThread\");\n"
    ))
);

mod nul {
    use super::*;
    negative_control!(
        win_contain_closes_its_handles,
        "NUL's handle never closed",
        expected = "doesn't check and close NUL's handle",
        check_handles(&edited(
            &read(SCRIPT),
            "if (nul != IntPtr.Zero) CloseHandle(nul);",
            ""
        ))
    );
}

// ---- The job: dispatch only, running the check ----------------------------------------------------------------------

fn check_workflow(text: &str) {
    let doc = YamlLoader::load_from_str(text)
        .unwrap_or_else(|e| panic!("{WORKFLOW}: {e}"))
        .remove(0);
    let job = &doc["jobs"][JOB];
    assert!(!job.is_badvalue(), "{WORKFLOW} has no job {JOB}");
    assert_eq!(
        job["if"].as_str(),
        Some(DISPATCH_ONLY),
        "{WORKFLOW}/{JOB} runs on more than its own dispatch before its proof has passed"
    );
    let options: Vec<&str> = doc["on"]["workflow_dispatch"]["inputs"]["only"]["options"]
        .as_vec()
        .map(|o| o.iter().filter_map(Yaml::as_str).collect())
        .unwrap_or_default();
    assert!(
        options.contains(&JOB),
        "{WORKFLOW}'s dispatch can't name {JOB}"
    );
    let steps = job["steps"].as_vec().cloned().unwrap_or_default();
    let check = steps
        .iter()
        .find(|s| {
            s["run"]
                .as_str()
                .is_some_and(|r| r.contains("win_contain.ps1"))
        })
        .unwrap_or_else(|| panic!("{WORKFLOW}/{JOB} doesn't run the check"));
    assert_eq!(
        check["run"].as_str().and_then(|r| r.lines().next()),
        Some(CHECK_CALL),
        "{WORKFLOW}/{JOB} doesn't run the check through the record"
    );
    assert_eq!(
        check["env"]["PRIN_CONTAIN"].as_str(),
        Some("required"),
        "{WORKFLOW}/{JOB}'s check doesn't require containment, so it would pass having proved nothing"
    );
}

#[test]
fn win_contain_job_is_dispatch_only_and_runs_the_check() {
    check_workflow(&read(WORKFLOW));
    job_object::job_dispatch_alone();
}

negative_control!(
    win_contain_job_is_dispatch_only_and_runs_the_check,
    "the job let run on a push and the schedule before the proof",
    expected = "runs on more than its own dispatch",
    check_workflow(&edited(
        &read(WORKFLOW),
        " && github.event_name == 'workflow_dispatch' && inputs.only == 'win-contain'",
        ""
    ))
);

mod all {
    use super::*;
    negative_control!(
        win_contain_job_is_dispatch_only_and_runs_the_check,
        "the job let run on a dispatch of `all`",
        expected = "runs on more than its own dispatch",
        check_workflow(&edited(
            &read(WORKFLOW),
            "&& inputs.only == 'win-contain'",
            "&& (inputs.only == 'all' || inputs.only == 'win-contain')"
        ))
    );
}

mod not_required {
    use super::*;
    negative_control!(
        win_contain_job_is_dispatch_only_and_runs_the_check,
        "the check run without PRIN_CONTAIN, which passes saying containment isn't required",
        expected = "doesn't require containment",
        check_workflow(&edited(
            &read(WORKFLOW),
            "          PRIN_CONTAIN: required\n",
            "          PRIN_CONTAIN: optional\n"
        ))
    );
}

mod job_object {
    //! qa's tests for tooling/win-contain, written from the owner's CI shape order of 8 Nov 2026, step 1 ("run tests and
    //! mutants inside a Job Object with kill-on-close, a process limit and an 8 GiB per-process memory cap (REQ-VAL-181's
    //! equivalent of prlimit). Prove it with the same kill test contain.sh check uses."), and the criterion written before
    //! the run: each kill-test scenario contained as `contain.sh check` does, and after the job exits no process from the
    //! test remains, listed by the check; plus "nothing runs uncontained where containment is required" and the runner rules.
    //!
    //! Off Windows there is no PowerShell, so these read `.github/scripts/win_contain.ps1` and `win-gpu.yml`. Each test has
    //! its negative controls (R-176).

    use std::path::{Path, PathBuf};

    use validation::negative_control;
    use yaml_rust2::YamlLoader;

    const SCRIPT: &str = ".github/scripts/win_contain.ps1";
    const CONTAIN: &str = "scripts/contain.sh";
    const WORKFLOW: &str = ".github/workflows/win-gpu.yml";
    const OPERATIONS: &str = "plan/MACHINES.md";
    const JOB: &str = "win-contain";
    /// The owner's "8 GiB", in bytes.
    const EIGHT_GIB: u64 = 8 * 1024 * 1024 * 1024;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn read(rel: &str) -> String {
        std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }

    #[cfg(feature = "controls")]
    fn edited(text: &str, from: &str, to: &str) -> String {
        assert!(text.contains(from), "the control's target is gone: {from}");
        text.replacen(from, to, 1)
    }

    /// The text of the PowerShell `switch` arm `'<verb>' {`, up to its closing brace at the same indent.
    fn arm<'a>(script: &'a str, verb: &str) -> &'a str {
        let head = format!("\n    '{verb}' {{\n");
        let start = script
            .find(&head)
            .unwrap_or_else(|| panic!("{SCRIPT} has no arm `{verb}`"));
        let end = script[start + 1..]
            .find("\n    }\n")
            .unwrap_or_else(|| panic!("{SCRIPT}'s arm `{verb}` has no end"));
        &script[start..start + 1 + end]
    }

    /// The body of the PowerShell function `name`, up to its closing brace at column 0.
    fn function<'a>(script: &'a str, name: &str) -> &'a str {
        let head = format!("\nfunction {name}");
        let start = script
            .find(&head)
            .unwrap_or_else(|| panic!("{SCRIPT} has no function {name}"));
        let end = script[start + 1..]
            .find("\n}\n")
            .unwrap_or_else(|| panic!("{SCRIPT}'s function {name} has no end"));
        &script[start..start + 1 + end]
    }

    /// The number assigned to `$<name> = ` at the start of a line.
    fn assigned(script: &str, name: &str) -> Option<u64> {
        let prefix = format!("${name} = ");
        script
            .lines()
            .find_map(|l| l.strip_prefix(prefix.as_str()))
            .and_then(|rest| {
                rest.split(|c: char| !c.is_ascii_digit())
                    .next()
                    .and_then(|n| n.parse().ok())
            })
    }

    // ---- The cap is the owner's 8 GiB --------------------------------------------------------------------------------

    fn check_cap(script: &str) {
        assert_eq!(
            assigned(script, "MemoryCap"),
            Some(EIGHT_GIB),
            "{SCRIPT}'s per-process cap isn't the owner's 8 GiB"
        );
        // The job is built with that cap, and the C# flag for it is JOB_OBJECT_LIMIT_PROCESS_MEMORY (winnt.h: 0x100).
        assert!(
            script.contains(
                "[PrinContain]::Run([string[]]$rest, [uint32]$limit, [uint64]$MemoryCap)"
            ),
            "{SCRIPT}'s run doesn't build its job with the cap"
        );
        assert!(
            script.contains("public const uint ProcessMemory = 0x100;")
                && script.contains("public const uint KillOnJobClose = 0x2000;")
                && script.contains("public const uint ActiveProcess = 0x8;"),
            "{SCRIPT}'s limit flags aren't winnt.h's JOB_OBJECT_LIMIT_* values"
        );
    }

    pub(super) fn cap_is_eight_gib() {
        check_cap(&read(SCRIPT));
    }

    negative_control!(
        win_contain_sets_the_three_limits,
        "a decimal 8 GB cap in place of 8 GiB",
        expected = "isn't the owner's 8 GiB",
        check_cap(&edited(
            &read(SCRIPT),
            "$MemoryCap = 8589934592",
            "$MemoryCap = 8000000000"
        ))
    );

    mod qa_flag {
        use super::*;
        negative_control!(
            win_contain_sets_the_three_limits,
            "the process-memory flag given JOB_OBJECT_LIMIT_JOB_MEMORY's value",
            expected = "aren't winnt.h's JOB_OBJECT_LIMIT_* values",
            check_cap(&edited(
                &read(SCRIPT),
                "public const uint ProcessMemory = 0x100;",
                "public const uint ProcessMemory = 0x200;"
            ))
        );
    }

    // ---- Nothing runs uncontained where containment is required ------------------------------------------------------

    fn check_fail_closed(script: &str) {
        let fail = function(script, "Fail");
        assert!(
            fail.contains("exit 125"),
            "{SCRIPT}'s Fail doesn't fail the run (contain.sh's die exits 125)"
        );
        assert_eq!(
            contain_die_code(&read(CONTAIN)),
            125,
            "{CONTAIN}'s die no longer exits 125"
        );
        let run = arm(script, "run");
        let required = run
            .find("if ($env:PRIN_CONTAIN -ne 'required') {")
            .unwrap_or_else(|| panic!("{SCRIPT}'s run never asks whether containment is required"));
        // Past the pass-through, every way to the command goes through the job, and a failure of it is Fail.
        let contained = &run[required..];
        let pass_through_end = contained
            .find("\n        }\n")
            .expect("the pass-through has no end");
        let after = &contained[pass_through_end..];
        assert!(
            !after.contains("& $command"),
            "{SCRIPT}'s run starts its command outside the job where containment is required"
        );
        assert!(
            after.contains("Fail 'containment required, and this is not Windows'")
                && after.contains("Load")
                && after.contains("} catch {\n            Fail "),
            "{SCRIPT}'s run doesn't fail when containment can't be had"
        );
        let load = function(script, "Load");
        assert!(
            load.contains("} catch {\n        Fail "),
            "{SCRIPT} runs on when the Job Object API can't be loaded"
        );
    }

    /// The exit code of contain.sh's `die`.
    fn contain_die_code(contain: &str) -> u64 {
        let at = contain.find("die() {").expect("contain.sh has no die");
        let body = &contain[at..at + contain[at..].find("\n}\n").expect("die has no end")];
        body.lines()
            .find_map(|l| l.trim().strip_prefix("exit "))
            .and_then(|n| n.parse().ok())
            .expect("contain.sh's die has no exit code")
    }

    #[test]
    fn qa_win_contain_fails_closed() {
        check_fail_closed(&read(SCRIPT));
    }

    negative_control!(
        qa_win_contain_fails_closed,
        "Fail exits 0",
        expected = "Fail doesn't fail the run",
        check_fail_closed(&edited(&read(SCRIPT), "    exit 125\n}", "    exit 0\n}"))
    );

    mod qa_fallback {
        use super::*;
        negative_control!(
        qa_win_contain_fails_closed,
        "a failed job falls back to running the command plainly",
        expected = "starts its command outside the job",
        check_fail_closed(&edited(
            &read(SCRIPT),
            "            Fail \"containment required, and it failed: $(Reason $_)\"\n",
            "            $command, $commandArgs = $rest\n            & $command @commandArgs\n            exit $LASTEXITCODE\n"
        ))
    );
    }

    mod qa_load {
        use super::*;
        negative_control!(
        qa_win_contain_fails_closed,
        "an Add-Type failure only warned about",
        expected = "runs on when the Job Object API can't be loaded",
        check_fail_closed(&edited(
            &read(SCRIPT),
            "    } catch {\n        Fail \"containment required, and the Job Object API",
            "    } catch {\n        Write-Warning \"containment required, and the Job Object API"
        ))
    );
    }

    // ---- The process limit can only be lowered -----------------------------------------------------------------------

    fn check_lower_only(script: &str) {
        let get = function(script, "Get-ProcessLimit");
        assert!(
            get.contains("$n -gt $ProcessLimit")
                && get.contains("$n -lt 1")
                && get.contains("Fail "),
            "{SCRIPT} lets PRIN_CONTAIN_PROCESSES raise or drop the process limit"
        );
        // The limit the job gets is that function's, read back by NewJob before the command starts.
        assert!(
            arm(script, "run").contains("$limit = Get-ProcessLimit"),
            "{SCRIPT}'s run doesn't take its limit from Get-ProcessLimit"
        );
        assert!(
            script.contains("back.Basic.ActiveProcessLimit != processLimit")
                && script.contains("back.ProcessMemoryLimit.ToUInt64() != memoryCap")
                && script.contains("(back.Basic.LimitFlags & Limits) != Limits"),
            "{SCRIPT} uses a job without reading back all three limits"
        );
    }

    #[test]
    fn qa_win_contain_process_limit_only_lowered() {
        check_lower_only(&read(SCRIPT));
    }

    negative_control!(
        qa_win_contain_process_limit_only_lowered,
        "PRIN_CONTAIN_PROCESSES may raise the limit",
        expected = "lets PRIN_CONTAIN_PROCESSES raise or drop the process limit",
        check_lower_only(&edited(&read(SCRIPT), " -or $n -gt $ProcessLimit", ""))
    );

    mod qa_readback {
        use super::*;
        negative_control!(
            qa_win_contain_process_limit_only_lowered,
            "the cap not read back",
            expected = "without reading back all three limits",
            check_lower_only(&edited(
                &read(SCRIPT),
                "\n            || back.ProcessMemoryLimit.ToUInt64() != memoryCap",
                ""
            ))
        );
    }

    // ---- One for one with contain.sh check's probe -------------------------------------------------------------------

    /// The exit codes contain.sh's probe fails with.
    fn contain_probe_codes(contain: &str) -> Vec<u64> {
        let at = contain
            .find("local probe=")
            .expect("contain.sh has no probe");
        let body = &contain[at..at + contain[at..].find("exit 0'").expect("probe has no end")];
        let mut codes: Vec<u64> = body
            .match_indices("exit ")
            .filter_map(|(i, _)| {
                body[i + 5..]
                    .split(|c: char| !c.is_ascii_digit())
                    .next()
                    .and_then(|n| n.parse().ok())
            })
            .collect();
        codes.sort_unstable();
        codes.dedup();
        codes
    }

    fn check_one_for_one(script: &str, contain: &str) {
        let codes = contain_probe_codes(contain);
        assert!(
            codes.len() >= 4,
            "{CONTAIN}'s probe has fewer scenarios than expected: {codes:?}"
        );
        let probe = arm(script, "probe");
        for code in codes {
            assert!(
                probe.contains(&format!("exit {code}"))
                    || probe.contains(&format!("probe: {code} gap")),
                "{SCRIPT}'s probe has no counterpart of {CONTAIN}'s scenario {code}"
            );
        }
        // The cap's scenario fails both ways: under it refused, or over it granted.
        assert!(
            probe.contains("if ($granted -ne 0 -or $refused -eq 0) { exit 44 }"),
            "{SCRIPT}'s scenario 44 doesn't hold the cap at its boundary both ways"
        );
        // 41 compares every limit with what the check asked for.
        assert!(
            probe.contains("$flags -ne [PrinContain]::Limits")
                && probe.contains("$l.Basic.ActiveProcessLimit -ne [uint32]$limit")
                && probe.contains("$l.ProcessMemoryLimit.ToUInt64() -ne [uint64]$MemoryCap"),
            "{SCRIPT}'s scenario 41 doesn't compare every limit"
        );
    }

    #[test]
    fn qa_win_contain_probe_matches_contain_sh() {
        check_one_for_one(&read(SCRIPT), &read(CONTAIN));
    }

    negative_control!(
        qa_win_contain_probe_matches_contain_sh,
        "contain.sh gains a scenario the Windows probe lacks",
        expected = "has no counterpart of scripts/contain.sh's scenario 47",
        check_one_for_one(
            &read(SCRIPT),
            &edited(
                &read(CONTAIN),
                "    kill -9 -1 2> /dev/null\n",
                "    true || exit 47\n    kill -9 -1 2> /dev/null\n"
            )
        )
    );

    mod qa_cap_one_way {
        use super::*;
        negative_control!(
            qa_win_contain_probe_matches_contain_sh,
            "a granted over-cap commit passing 44",
            expected = "doesn't hold the cap at its boundary both ways",
            check_one_for_one(
                &edited(
                    &read(SCRIPT),
                    " -or $refused -eq 0) { exit 44 }",
                    ") { exit 44 }"
                ),
                &read(CONTAIN)
            )
        );
    }

    mod qa_limits_41 {
        use super::*;
        negative_control!(
            qa_win_contain_probe_matches_contain_sh,
            "41 not comparing the memory cap",
            expected = "scenario 41 doesn't compare every limit",
            check_one_for_one(
                &edited(
                    &read(SCRIPT),
                    "\n                $l.ProcessMemoryLimit.ToUInt64() -ne [uint64]$MemoryCap -or",
                    "\n               "
                ),
                &read(CONTAIN)
            )
        );
    }

    // ---- Nothing left: every process the test starts is one the check lists ------------------------------------------

    fn check_all_marked(script: &str) {
        for verb in ["probe", "hold"] {
            let body = arm(script, verb);
            let spawns = body.matches("[PrinContain]::Spawn(").count();
            let marked = body.matches("Ping-Line $LeakMark)").count();
            assert!(spawns > 0, "{SCRIPT}'s {verb} starts nothing");
            assert_eq!(
                spawns, marked,
                "{SCRIPT}'s {verb} starts a process the leftover lister can't find"
            );
        }
        let check = arm(script, "check");
        // After each mode and after the kill, a marked process left fails the check.
        assert!(
            check.contains("$leak = Get-Marked $LeakMark\n            if ($leak) {")
                && check.contains(
                    "Fail \"check: $($leak.Count) process(es) outlived ``$($mode.Name)``\""
                ),
            "{SCRIPT}'s check doesn't fail on a process left after a mode"
        );
        assert!(
            check.contains(
                "Fail \"check: $($leak.Count) process(es) outlived the job's last handle\""
            ),
            "{SCRIPT}'s check doesn't fail on a process left after kill-on-close"
        );
        // The lister would see a leftover: a marked process already running fails the check before it starts.
        assert!(
            check.contains("if (Get-Marked $LeakMark) { Fail "),
            "{SCRIPT}'s check doesn't start from no marked process"
        );
        // The check's pass is its last word: one exit 0 past the control, after kill-on-close.
        let ok = check.rfind("exit 0").expect("the check never passes");
        let kill = check
            .find("kill-on-close holds")
            .expect("the check never reports kill-on-close");
        assert!(
            check.matches("exit 0").count() == 2 && kill < ok,
            "{SCRIPT}'s check can pass before kill-on-close is proved"
        );
    }

    #[test]
    fn qa_win_contain_leftovers_are_listed() {
        check_all_marked(&read(SCRIPT));
    }

    negative_control!(
        qa_win_contain_leftovers_are_listed,
        "the probe's detached child unmarked",
        expected = "probe starts a process the leftover lister can't find",
        check_all_marked(&edited(
            &read(SCRIPT),
            "$left = [PrinContain]::Spawn((Ping-Line $LeakMark), 0x08000000)",
            "$left = [PrinContain]::Spawn((Ping-Line '127.0.0.9'), 0x08000000)"
        ))
    );

    mod qa_mode_leak {
        use super::*;
        negative_control!(
            qa_win_contain_leftovers_are_listed,
            "a leftover after a mode only reported",
            expected = "doesn't fail on a process left after a mode",
            check_all_marked(&edited(
                &read(SCRIPT),
                "Fail \"check: $($leak.Count) process(es) outlived ``$($mode.Name)``\"",
                "\"check: $($leak.Count) process(es) outlived ``$($mode.Name)``\""
            ))
        );
    }

    mod qa_early_pass {
        use super::*;
        negative_control!(
            qa_win_contain_leftovers_are_listed,
            "the check passing before the kill-on-close scenario",
            expected = "can pass before kill-on-close is proved",
            check_all_marked(&edited(
                &read(SCRIPT),
                "        # Kill-on-close: this script's stand-in",
                "        exit 0\n        # Kill-on-close: this script's stand-in"
            ))
        );
    }

    // ---- The job: the runner's, dispatched alone ---------------------------------------------------------------------

    fn check_job(workflow: &str, operations: &str) {
        let doc = YamlLoader::load_from_str(workflow)
            .unwrap_or_else(|e| panic!("{WORKFLOW}: {e}"))
            .remove(0);
        let job = &doc["jobs"][JOB];
        assert!(!job.is_badvalue(), "{WORKFLOW} has no job {JOB}");
        let labels: Vec<&str> = job["runs-on"]
            .as_vec()
            .map(|v| v.iter().filter_map(|y| y.as_str()).collect())
            .unwrap_or_default();
        assert!(
        labels.contains(&"self-hosted") && labels.contains(&"windows"),
        "{WORKFLOW}/{JOB} isn't on the self-hosted Windows runner, so runner_security.rs's rules don't reach it"
    );
        // A conjunction, every term of which must hold: one of them the dispatch, one naming this job alone.
        let cond = job["if"].as_str().expect("the job has no `if`");
        assert!(
            !cond.contains("||") && !cond.contains('!'),
            "{WORKFLOW}/{JOB}'s condition can hold on other than its own dispatch: {cond}"
        );
        let terms: Vec<&str> = cond.split("&&").map(str::trim).collect();
        for needed in [
            "github.event_name == 'workflow_dispatch'",
            "inputs.only == 'win-contain'",
            "github.repository == 'Ma1achy/Principia'",
            "github.actor == 'Ma1achy'",
        ] {
            assert!(
                terms.contains(&needed),
                "{WORKFLOW}/{JOB}'s condition lacks `{needed}`: {cond}"
            );
        }
        assert!(
            job["timeout-minutes"].as_i64().is_some_and(|m| m > 0),
            "{WORKFLOW}/{JOB} has no time limit"
        );
        assert!(
            operations.contains("gh workflow run win-gpu.yml --ref main -f only=win-contain"),
            "{OPERATIONS} doesn't say how to trigger the proof"
        );
    }

    pub(super) fn job_dispatch_alone() {
        check_job(&read(WORKFLOW), &read(OPERATIONS));
    }

    negative_control!(
    win_contain_job_is_dispatch_only_and_runs_the_check,
    "the job also run nightly",
    expected = "can hold on other than its own dispatch",
    check_job(
        &edited(
            &read(WORKFLOW),
            "github.event_name == 'workflow_dispatch' && inputs.only == 'win-contain'",
            "(github.event_name == 'schedule' || github.event_name == 'workflow_dispatch') && inputs.only == 'win-contain'"
        ),
        &read(OPERATIONS)
    )
);

    mod qa_not_push {
        use super::*;
        negative_control!(
            win_contain_job_is_dispatch_only_and_runs_the_check,
            "the job run on anything but a push",
            expected = "can hold on other than its own dispatch",
            check_job(
                &edited(
                    &read(WORKFLOW),
                    "github.event_name == 'workflow_dispatch' && inputs.only == 'win-contain'",
                    "github.event_name != 'push' && inputs.only == 'win-contain'"
                ),
                &read(OPERATIONS)
            )
        );
    }

    mod qa_hosted {
        use super::*;
        negative_control!(
        win_contain_job_is_dispatch_only_and_runs_the_check,
        "the job moved to a hosted runner",
        expected = "isn't on the self-hosted Windows runner",
        check_job(
            &edited(
                &read(WORKFLOW),
                "  win-contain:\n    if: github.repository == 'Ma1achy/Principia' && github.actor == 'Ma1achy' && github.event_name == 'workflow_dispatch' && inputs.only == 'win-contain'\n    runs-on: [self-hosted, windows, nvidia]",
                "  win-contain:\n    if: github.repository == 'Ma1achy/Principia' && github.actor == 'Ma1achy' && github.event_name == 'workflow_dispatch' && inputs.only == 'win-contain'\n    runs-on: [windows-2025]"
            ),
            &read(OPERATIONS)
        )
    );
    }

    // ---- Created in its own job, or not run at all -------------------------------------------------------------------
    //
    // The command is created in the job (PROC_THREAD_ATTRIBUTE_JOB_LIST) and stays suspended until IsProcessInJob confirms
    // it is in that job. On a host that doesn't honour the attribute, the attribute's setup or the start fails, or the
    // command comes up outside the job; each must end in Fail (125, tested above) with the command never resumed.

    /// The body of the C# method whose declaration starts `signature`, up to its closing brace at four spaces.
    fn method<'a>(script: &'a str, signature: &str) -> &'a str {
        let start = script
            .find(signature)
            .unwrap_or_else(|| panic!("{SCRIPT} has no `{signature}`"));
        let end = script[start..]
            .find("\n    }\n")
            .unwrap_or_else(|| panic!("{SCRIPT}'s `{signature}` has no end"));
        &script[start..start + end]
    }

    fn check_in_job_or_failed(script: &str) {
        let run = method(script, "public static int Run(");
        assert!(
            run.contains("IsProcessInJob(pi.Process, job, out inJob)"),
            "{SCRIPT}'s Run asks whether its command is in any job, not in its own"
        );
        let gate_at = run
            .find("if (!asked || !inJob) {")
            .unwrap_or_else(|| panic!("{SCRIPT}'s Run runs on when its command isn't in its job"));
        let gate_len = run[gate_at..]
            .find("\n        }\n")
            .expect("the in-job gate has no end");
        let gate = &run[gate_at..gate_at + gate_len];
        assert!(
            gate.contains("TerminateProcess(pi.Process") && gate.trim_end().ends_with("throw e;"),
            "{SCRIPT}'s Run resumes a command that isn't in its job"
        );
        let resume = run
            .find("ResumeThread(pi.Thread)")
            .expect("Run never resumes its command");
        assert!(
            resume > gate_at + gate_len,
            "{SCRIPT}'s Run resumes its command before the in-job gate"
        );
        let start_call = run
            .find("pi = Start(")
            .expect("Run never starts its command");
        let start_catch = &run[start_call..gate_at];
        assert!(
            start_catch.contains("} catch {") && start_catch.contains("throw;"),
            "{SCRIPT}'s Run swallows a failed start in its job"
        );
        let start = method(script, "static ProcessInformation Start(");
        for call in [
            "if (!InitializeProcThreadAttributeList(list",
            "if (!UpdateProcThreadAttribute(",
            "if (!CreateProcessW(",
        ] {
            let at = start
                .find(call)
                .unwrap_or_else(|| panic!("{SCRIPT}'s Start has no `{call}`"));
            let statement = &start[at..at + start[at..].find(';').expect("no statement end")];
            assert!(
                statement.contains("throw Error("),
                "{SCRIPT}'s Start runs on when `{call}` fails"
            );
        }
    }

    #[test]
    fn qa_win_contain_created_in_its_job_or_not_run() {
        check_in_job_or_failed(&read(SCRIPT));
    }

    negative_control!(
        qa_win_contain_created_in_its_job_or_not_run,
        "the gate asks about any job, which the runner's own would satisfy",
        expected = "asks whether its command is in any job",
        check_in_job_or_failed(&edited(
            &read(SCRIPT),
            "IsProcessInJob(pi.Process, job, out inJob)",
            "IsProcessInJob(pi.Process, IntPtr.Zero, out inJob)"
        ))
    );

    mod qa_gate_ignores_answer {
        use super::*;
        negative_control!(
            qa_win_contain_created_in_its_job_or_not_run,
            "the gate fails only when the question fails, not on a no",
            expected = "runs on when its command isn't in its job",
            check_in_job_or_failed(&edited(
                &read(SCRIPT),
                "if (!asked || !inJob) {",
                "if (!asked) {"
            ))
        );
    }

    mod qa_gate_falls_through {
        use super::*;
        negative_control!(
            qa_win_contain_created_in_its_job_or_not_run,
            "the gate cleans up and falls through to the resume",
            expected = "resumes a command that isn't in its job",
            check_in_job_or_failed(&edited(
                &read(SCRIPT),
                "            throw e;\n        }\n        if (ResumeThread",
                "        }\n        if (ResumeThread"
            ))
        );
    }

    mod qa_start_fallback {
        use super::*;
        negative_control!(
        qa_win_contain_created_in_its_job_or_not_run,
        "an older host's refusal of the job list falls back to a start outside the job",
        expected = "swallows a failed start in its job",
        check_in_job_or_failed(&edited(
            &read(SCRIPT),
            "            CloseHandle(job);\n            throw;\n",
            "            pi = Start(line.ToString(), CreateSuspended | CreateNewConsole, true, IntPtr.Zero);\n"
        ))
    );
    }

    mod qa_attribute_ignored {
        use super::*;
        negative_control!(
            qa_win_contain_created_in_its_job_or_not_run,
            "a refused PROC_THREAD_ATTRIBUTE_JOB_LIST ignored",
            expected = "runs on when `if (!UpdateProcThreadAttribute(` fails",
            check_in_job_or_failed(&edited(
                &read(SCRIPT),
                "throw Error(\"UpdateProcThreadAttribute PROC_THREAD_ATTRIBUTE_JOB_LIST\");",
                ";"
            ))
        );
    }

    mod qa_list_ignored {
        use super::*;
        negative_control!(
            qa_win_contain_created_in_its_job_or_not_run,
            "a failed attribute list initialisation ignored",
            expected = "runs on when `if (!InitializeProcThreadAttributeList(list` fails",
            check_in_job_or_failed(&edited(
                &read(SCRIPT),
                "throw Error(\"InitializeProcThreadAttributeList\");",
                ";"
            ))
        );
    }
}
