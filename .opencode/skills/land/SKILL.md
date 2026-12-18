---
name: land
description: Use when implemented changes are ready to be committed, pushed and landed on the default branch. Opens the PR, waits for the required check and squash-merges it for low and medium risk; high risk stops at the open PR for the user. Use when the user says "land", "open-pr", "commit this", "push it", "open a PR", "maak een PR", "commit en push", or after `implement` finishes and the working tree holds the finished change.
---

# Land

Goal: the finished change on `main` for low and medium risk, and an open PR waiting for the user for high risk. The PR is the carrier of the required check, not a review step. The skill does not change code; a red check stops it.

Everything in English.

## 0. Gates

Stop before any git write when:
- There is nothing to ship: a clean working tree and no unpushed commits.
- A merge or rebase is in progress, or there are conflict markers in the diff.
- There is no issue. Follow `.agents/shared/intake.md`: `land` needs an **Issue** to close. No issue → offer to create one (`gh issue create`), and stop until it exists.

Read `docs/factory.md` and classify the risk from the issue labels and the diff; the diff wins. The landing step depends on it, so say the risk and why in the report.

**Worktree sweep.** Run the sweep from `.agents/shared/worktree.md` before committing or pushing, and include its one-line result in the Output. When the sweep removes this branch's worktree — its PR is already merged — there is nothing to land: stop after the sweep and say so. Never remove the worktree at the end of this skill while its PR is still open; `watch-pr` may still need it for fixes.

## 1. Checks

- Run the checks the diff can affect, on the full workspace, never a filtered subset:
  - `cargo fmt --all -- --check`
  - `cargo test --workspace --locked`
  - `cargo build -p simhub-app --locked` (the repository keeps builds warning-free; this is the command in `AGENTS.md`)
  - when `Cargo.toml`, `Cargo.lock` or `deny.toml` changed: `cargo machete`, `cargo deny check`, `cargo audit`
- If `implement` reported these checks this session on the same diff, reuse its results and say so.
- The review passes of `implement` step 5a did not run this session on this diff, and it holds code → run them here (target `worktree`, issue text as the input), or at minimum one `review-pass` with the `fit` lens. A critical or high finding in the diff stops this skill like a failing check: report it, commit nothing.
- A failure that is not a documented pre-existing one → stop and report it. Do not commit.

## 2. What goes in

Read `git status` and the full diff. Then:
- Stage explicit paths only (`git add <path>…`, never `git add -A` or `.`).
- Check scope per hunk, not only per file: every hunk traces to the plan, a recorded deviation, or the request. Hunks that don't (review cleanups, refactors, renames, reformatting, fixes in neighbouring code) stay out of this PR: list them with `file:line` and offer to move them to their own branch. A file that holds both kinds → ask how to split it; never use interactive `git add -p`. The diff turns out to hold more than one goal → stop and propose a split.
- Leave these out, and name each one to the user: files no plan step or request traces to, debug/temporary code, local config, generated output, secrets or credentials, large binaries.
- The diff touches a security trigger (the list in the `plan` skill, step 4) and that review did not run this session → do it first, on the changed files.

## 3. Commit message

Follow the repo's convention, read from `git log -20 --no-merges --format=%s <default-branch>`: capitalised imperative sentences with no type prefix, as the history uses. No clear convention → an imperative summary.
- Subject: imperative, ≤ 72 characters, says what changes for the user or system.
- Body: why, plus anything a reviewer must know (a telemetry offset, saved config, a follow-up). No file-by-file list. The PR body carries `Fixes #<n>`; the squash commit replaces this message on `main`.
- End with the attribution lines the harness requires, if any.

## 4. Commit, push, PR

The user has agreed in advance to commit, push, open the PR and — for low and medium risk — merge it once the required check is green. Don't ask. The decisions that do need the user (a hunk outside the goal, a split, a failing check, a high risk) were made in steps 0–2; with one still open, this step does not start. Run the steps in order:

1. **Commit** — `git commit`.
2. **Sync with the base, then push** — follow `.agents/shared/pr-sync.md` (*before* the push): fetch the default branch, merge it locally when behind (`git merge --no-edit origin/<default-branch>`; conflicts stop this skill before anything is pushed, the local commit stays), and re-run step 1's checks on the merged tree — results from before the merge do not count for the pushed head. Then one `git push -u origin <branch>`. Never force-push, never push to the default branch.
3. **Pull request** — `gh pr create --base <default-branch> --title … --body-file …` when no PR exists for the branch yet. After the push, the body always goes through pr-sync's *after* half; for a new PR, the body created here is checked the same way below before it is created.
4. **Issue status** — follow `.agents/shared/issue-status.md` (assign it; a no-op when `implement` already did it).

A step that fails → stop there and report it; the steps before it stay done, the steps after it do not run. A PR already exists for the branch → no create in step 3; its body is reconciled with the pushed head there (`gh pr edit <n> --body-file …`), also without asking.

PR body, unless the repo has a template:

```
## Issue
Fixes #<n>

## Risk
low | medium | high — <why>

## What and why
<2-4 sentences>

## Verified
- `<command>` → <actual result from step 1>

## Screenshots
Before/after on the same demo data, embedded from the evidence branch (see below). Remove this section when nothing visual changed; when a layout change could not be captured, write "Not captured: <reason>" here instead.

## Notes
<saved config, telemetry offset, known limitation — or "None">
```

Before creating the PR — or updating its body after a push, per `.agents/shared/pr-sync.md` — check the body against the diff and the step 1 output **for the pushed head** (after the step-2 base merge, when one happened):
- Every claim in it ("fixed width", "normalises X", "covers Y") is visible in the diff. A claim the diff doesn't support is removed or the code is fixed first.
- Every result under "Verified" is output from checks you saw this session on the pushed head. A check that didn't run on this head is written as **not run**.
- No promise of later work on the PR ("results follow in a comment") unless it is done before this skill ends.

**Screenshots for a layout/UI change.** `ship` phase 4 captures `<kind>-before.png` and `<kind>-after.png` with `scripts/capture-dashboard.sh` (after changing that script, run `scripts/test-capture-dashboard.sh`). Standalone `land` (no ship phase 4 ran): if the diff is a layout/UI change, capture them now the same way, or write "Not captured: <reason>". A `watch-pr` fix that changes the layout, a step-2 base merge, or a `gh pr update-branch` after capture likewise invalidates the embedded pair when dashboard/window files changed since: recapture and update the evidence branch and body, or replace the section with "Not captured: <reason>". The PNGs never land on the PR branch or `main`. After the PR exists (`<pr>` = the PR number, and it names the branch), push them to `pr-<pr>-evidence` under `screenshots/`: create the branch in a throwaway repo (`git init`, `git remote add origin <repo-url>`, `mkdir screenshots`, copy the PNGs in, commit, `git push origin HEAD:pr-<pr>-evidence`) or reuse it (clone `--branch pr-<pr>-evidence` into a throwaway dir, replace the same-named PNGs under `screenshots/`, commit, push `HEAD:pr-<pr>-evidence` — a fast-forward, never a force-push); delete the throwaway dir either way. If the create push is rejected because `pr-<pr>-evidence` already exists, retry via the reuse path before falling back. The evidence commit SHA (`git rev-parse HEAD` in that repo) is what the raw URLs pin; when `ship` captured only representative dashboard kind(s), the Screenshots text names which dashboard(s) are shown. Then update the PR body (pr-sync after-half) with labelled Before/After embeds at `https://raw.githubusercontent.com/<owner>/<repo>/<evidence-sha>/screenshots/<kind>-before.png` (and `-after`). If the push fails, correct the section to "Not captured: <reason>" — never leave the placeholder claiming embeds that are not there. The screenshots are evidence for the human eye gate; they never turn a high-risk layout PR mergeable by the agent.

## 5. Land

**High risk** → stop at the open PR: report it. When running interactively, start `watch-pr`, which follows the checks and review comments from there; in an unattended/background run, report and stop without starting `watch-pr`. The user merges (never auto-merge).

**Low or medium** → arm the merge:
1. Read the required check once: `gh pr checks <n> --required`. Already failing → stop and report; do not arm. Pending or green → go on.
2. `gh pr merge <n> --squash --auto --delete-branch`. GitHub squash-merges as soon as the required check is green; `Rust quality` and `Coverage` do not gate it.
3. The branch is behind (strict protection) → `gh pr update-branch <n>`, then arm. A real conflict → stop and report.
4. Report the PR and stop; do not wait for CI in this session. The merge and the issue are verified on the next run (`gh pr view <n> --json state,mergedAt,mergeCommit`, `gh issue view <n> --json state`). Still open after the merge → close it with `gh issue close <n>` and a line pointing at the merge commit.

A failure at any step stops the skill there; what already happened stays.

## Output

Merged or armed: PR URL, the merge commit or that it merges when `Rust tests` is green, the risk, and the issue state. Open (high risk): PR URL, why it stopped and whether `watch-pr` follows it, plus the risk. Report also the base sync (already up to date | merged `<sha>` — checks re-run `<result>`) and the PR body (`created` | `updated: <what changed>` | `already up to date`, per `.agents/shared/pr-sync.md`). Anything left out of the commit, with the reason, and the worktree sweep line from step 0. Then run the `learn` skill over this session.

After the merge, on the next run: verify `gh pr view` and `gh issue view`, move the session back to the main repository, remove the worktree (`worktree_remove`) and delete the local branch. Say what is left behind.

Never arm auto-merge on a red required check or for a high-risk change; never force-push, never use `--admin`, never disable or skip a check.
