#!/usr/bin/env python3
"""The release notes of an indev build: the pull requests merged since the previous indev tag, a link to the known
gaps and the feedback link, written to a file for `gh release create --notes-file`.

Pull request titles are text anyone with write access chose, so they only ever go into the file: never into a shell
command line, and an `@` is broken so a title cannot notify anyone.
"""
import argparse
import re
import subprocess
import sys

TASK_ID = re.compile(r"\s*\((?:TASK-[A-Z0-9-]+(?:\s*(?:to|,|and)\s*[A-Z0-9-]+)*)\)")
MERGE = re.compile(r"^Merge pull request #(\d+) from \S+$")
SQUASH = re.compile(r"^(.*)\s\(#(\d+)\)$")
FALLBACK_LIMIT = 30


def plain_title(title: str) -> str:
    """A title as the notes show it: no trailing plan-task id, no mention, one line."""
    title = TASK_ID.sub("", title).strip()
    return title.replace("@", "@​")


def parse_log(log: str) -> list[tuple[int, str]]:
    """(number, title) per pull request from `git log --first-parent --format=%x1e%P%x1f%s%x1f%b`, newest first."""
    out = []
    for record in log.split("\x1e"):
        if not record.strip():
            continue
        parents, subject, body = (record.split("\x1f") + ["", ""])[:3]
        subject = subject.strip()
        merge = MERGE.match(subject)
        if merge and len(parents.split()) >= 2:
            lines = body.strip().splitlines()
            title = lines[0] if lines else subject
            out.append((int(merge.group(1)), plain_title(title)))
            continue
        squash = SQUASH.match(subject)
        if squash and len(parents.split()) == 1:
            out.append((int(squash.group(2)), plain_title(squash.group(1))))
    return out


def git(*args: str) -> str:
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def previous_tag(head: str) -> str:
    """The newest indev tag reachable from `head` other than one on `head` itself, or "" when there is none."""
    tags = git("tag", "--merged", head, "--list", "indev-*", "--sort=-refname").split()
    on_head = set(git("tag", "--points-at", head, "--list", "indev-*").split())
    return next((t for t in tags if t not in on_head), "")


def notes(repo: str, tag: str, head: str, date: str, prev: str, prs: list[tuple[int, str]]) -> str:
    base = f"https://github.com/{repo}"
    if re.fullmatch(r"\d{8}", date):
        date = f"{date[:4]}-{date[4:6]}-{date[6:]}"
    lines = [
        f"Indev build of {date}, commit `{head[:7]}`. Unsigned, for trying out and giving feedback; expect rough edges.",
        "",
        "## What changed",
        "",
    ]
    if prs:
        lines += [f"- {title} (#{number})" for number, title in prs]
    elif prev:
        lines.append(f"No pull requests were merged since `{prev}`.")
    else:
        lines.append("No merged pull requests were found.")
    if not prev:
        lines += ["", f"This is the first indev build, so the list is the last {FALLBACK_LIMIT} merges at most."]
    lines += [
        "",
        "## Known gaps",
        "",
        f"[What is known not to work yet]({base}/blob/{head}/plan/KNOWN.md)",
        "",
        "## Give feedback",
        "",
        f"[Open the feedback form for this build]({base}/issues/new?template=feedback.yml&build={tag})",
        "",
    ]
    return "\n".join(lines)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True)
    ap.add_argument("--tag", required=True)
    ap.add_argument("--head", required=True)
    ap.add_argument("--date", required=True)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    prev = previous_tag(args.head)
    fmt = "--format=%x1e%P%x1f%s%x1f%b"
    if prev:
        log = git("log", "--first-parent", fmt, f"{prev}..{args.head}")
    else:
        log = git("log", "--first-parent", fmt, f"--max-count={FALLBACK_LIMIT * 4}", args.head)
    prs = parse_log(log)
    if not prev:
        prs = prs[:FALLBACK_LIMIT]
    with open(args.out, "w", encoding="utf-8") as f:
        f.write(notes(args.repo, args.tag, args.head, args.date, prev, prs))
    return 0


if __name__ == "__main__":
    sys.exit(main())
