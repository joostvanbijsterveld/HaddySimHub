---
name: implement
description: Implement code changes from a written plan file. Use when the user says "implement", "implementeer het plan", "voer het plan uit", "bouw dit", points to a plan file (.md) to execute, or asks to implement a fix or feature after analysis or planning - also when the change looks too small to need a plan.
---

# Implement

Goal: the plan file, turned into working code with green tests. Tests are part of the implementation, not an extra: a behaviour change without a test is not done. Bug fix → the test comes first and must fail before the fix. Feature or change → the test may come during or after the change, but the step is not done until its test exists and passes. The plan is the source of truth; this skill executes it, it does not redesign it. Ends with an uncommitted working tree and a report — committing is a separate decision.

Everything in English: the report, code, identifiers and comments.

## 0. Plan file — the gate

A plan file on disk is required: the path in the args, one the user names, or — no path given — the single file in `.agents/plans/` at the root of the main repository whose name matches the current issue key or branch (say which one you use). Nothing else counts: not a plan in the conversation, not a plan-mode summary, not "we discussed it".

No plan file → stop before any edit. Say so in one line and offer: *"There is no plan file. Shall I write one with `plan`? (a small plan for a small change)"* A plan that exists only in the conversation → offer to write it to a file first, then continue from that file.

For a UI change, also read `.agents/shared/ui-mockup.md` and build against the image mockup named in the issue or plan. Do not invent layout details the mockup does not settle; a deviation needs an issue/plan update first.

| Rationalization | Reality |
|---|---|
| "The user said no plan is needed" | Invoking this skill is asking for plan-based work. Offer the plan; for a two-line change it is a ten-line plan. |
| "It's only two lines" | Small changes get small plans, not no plan. |
| "The plan is already in the conversation" | Write it to a file first. The file is what survives compaction and review. |
| "The user has no time for questions" | One question, before any edit. Not asking now costs more later. |

## 0a. Own worktree — before the first edit

Every implementation runs in its own git worktree, on its own branch off the up-to-date default branch. Never edit in the current checkout: it may hold another change in flight, uncommitted work, or the default branch itself.

**Sweep first.** Before creating or reusing a worktree, run the sweep from `.agents/shared/worktree.md` and put its one-line result in the report. A merged worktree for this same issue is removed by the sweep, not reused; removal at the end of this skill never happens — the work is uncommitted by design.

1. A worktree for this issue already exists (`git worktree list`, branch or path containing the issue key) → reuse it and say so.
2. Otherwise fetch the default branch and create one: `git worktree add ../<repo-abbrev>-<issue-key> -b <branch> origin/<default-branch>`, where `<repo-abbrev>` is the initials of the repo folder name (`HaddySimHub` → `hsh`). Keep the folder name short: a long path plus `target/` can pass the Windows 260-character limit. Branch name follows the project's convention (`AGENTS.md`, recent branches, usually `feat/<short-slug>` or `fix/<short-slug>`); no clear convention → `<feat|fix>/<issue-key>-<short-slug>`, from the plan's **Type** and goal. Don't ask; the report names the branch. Use the session's worktree tool (`worktree_create`) when it is available.
3. Switch the session's working directory to the worktree (`session.move`), so all edits, builds and test runs happen there. File paths in the plan that point at the original checkout map to the same relative path in the worktree.
4. Restore what a fresh checkout lacks before the first build or test: `cargo fetch --locked` for the registry cache. Don't copy secrets or local config from the original checkout without asking.
5. The plan names an issue (its key in the title, resolved as `.agents/shared/intake.md` says) → follow `.agents/shared/issue-status.md`: assign it to the user. Its one line goes into the report.

| Rationalization | Reality |
|---|---|
| "The current branch is already fresh and clean" | Still a worktree. The rule removes the judgement call, not just the dirty cases. |
| "Installing dependencies again is slow" | Slower than untangling two changes in one tree. Do it once per worktree. |
| "It's a tiny change" | Size is not the criterion; separation is. |
| "I'll clean up at the end, once merged" | Merging is the user's, outside this session. The sweep at the next start catches it; deleting here would take the uncommitted work with it. |

The report names the worktree path and branch.

Plan without a **Feature flag** section → don't ask; this repository has no feature flags. Continue without one and record it under **Deviations** as `assumed: no feature flag — the repository has none`, so the report shows it and the user can send it back to `plan`.

## 1. Check the plan against the code

Read the plan, then every file it names, before the first edit. For each step, check that the paths, symbols, line ranges and commands exist as the plan says. Classify every mismatch (table in step 3) now, not halfway through.

## 2. Execute step by step

Take the plan's **Type** (in Scope). It is missing → derive it from the issue: a bug report is `bug`, everything else is `feature`.

In the plan's order, per step:
0. The step names a **Skill** → read that skill before changing anything, and follow its rules. A rule that conflicts with the plan is a change of course: stop and ask.
1. **Bug:** write or change the step's **Test** first and run it; it must fail for the reason the step fixes. If it is already green, the test proves nothing, so fix the test first. **Feature:** no test-first requirement.
2. Make the change the step describes, and nothing from later steps or outside the plan. No renames, reformatting or cleanups of lines the step doesn't need to change, also not in the same file. A deliberate choice a reviewer would question (a normalisation, "always store, only show behind the flag", a second idiom next to the usual one, a check skipped on purpose) gets a one-line comment saying why.
3. **Feature:** now write or change the step's **Test**. It must assert the new behaviour, not the implementation. Both types: the test is green.
   **A step that must not change behaviour** (a refactor, upgrade, migration or move, in either type): its test is green before the change by design, so green proves nothing. Prove it can fail: on the changed code, reintroduce the most likely defect the change could cause (or a known past bug it guards), run the test and see it fail on an assertion, then restore the code exactly (save the hunk with `git diff > $env:TEMP\step.patch` first, check with `git diff` afterwards; not `git stash`, it is shared across worktrees). The test stays green under the mutation → it guards nothing; strengthen it.
4. Run the step's **Verify**. Record the command and the actual result.
5. Red → fix within the step's scope and re-run. Never weaken or delete a test to get green. Never disable or lower a lint/analyzer rule to get green (inline, per file or in config) either; fix the code. If a rule truly does not apply, that is a change of course: stop and ask.

A behaviour-changing step without a **Test** → add the test yourself (a gap). A step without a Verify gets the smallest check that fails if the step is wrong. Record both as deviations.

**One build per code state.** `cargo test` and `cargo build` reuse the artifacts of the previous invocation, so after each code change run the step's test or Verify once and let the next invocation reuse the build. Several filters in one crate → one invocation with the filters combined (`cargo test -p simhub-convert -- <pattern>`), not one call per filter. A Verify that is itself a build command stays as written. These runs stay in this thread and in the foreground: the next edit depends on their result.

## 3. Deviations

| Kind | Example | Action |
|---|---|---|
| **Correction** — the plan is factually wrong, the intent is unambiguous | wrong path, line number, filter syntax | Apply, record |
| **Gap** — needed to make a planned step's Verify pass, no new behaviour | test setup tweak, missing test for a planned change | Apply, record |
| **Change of course** — different approach, new behaviour, extra scope, a file no step traces to, or the plan's goal looks wrong | "while I'm here" refactor, gating another variant, a design decision the plan didn't make | Stop. Describe it and ask. Continue only on the answer, and record the question and the answer |

Found work outside the plan → list it under follow-ups; do not do it, also not when it is small or in a file you already touch. Every follow-up is a separate PR.

## 4. Finish

The full suites take minutes, and the diff review, security review and verifier don't need their results. So the suites run in the background while those checks run here, and everything found is fixed in one round afterwards.

1. **Targeted checks first.** Run every check in the plan's **Verification** section that is not a full suite. They are fast and fail fast; a red one is fixed before the suites start.
2. **Start the full suites and quality gates in the background.** Run the full workspace suite in one command: `cargo test --workspace --locked`. Run the quality gates the diff can affect: `cargo fmt --all -- --check`, `cargo build -p simhub-app --locked` (the repository keeps builds warning-free; the commands are in `AGENTS.md`), and — when the diff touches `Cargo.toml`, `Cargo.lock` or `deny.toml` — `cargo machete`, `cargo deny check` and `cargo audit`. Dispatch them as one background command chain, or as parallel `shell` calls; keep the raw output out of this thread when it is long.
   - A build or test command the project documents for the whole app (`cargo run -p simhub-app -- --demo race`) is a manual check, not a suite: run it only when the plan's Verification names it.
   - No background support → run them in the foreground, then do 3 once they return.
3. **While they run, the checks that only read.** Findings are collected here, not fixed yet.
   - Review the diff against the plan: every hunk traces to a step or a recorded deviation; every step is done.
   - Security review when the plan's **Security** says `yes`, or the diff touches a security trigger the plan did not foresee (the trigger list in the `plan` skill, step 4: UDP, SimConnect, shared memory, file paths, secrets, config, dependencies, logged telemetry). Do the review on the changed files yourself; there is no separate security skill here.
   - Dispatch the verifier (step 5).
   - Dispatch the review passes (step 5a).
   - **The tree is frozen** until the suites have reported: no edits, builds or test runs in this worktree. An edit mid-run makes the suite report on a diff that no longer exists, and a second build or test run competes for `target/` and the build lock.
4. **One fix round, once every result is in.**
   - `New failures`, or lint violations `In diff` → fix within the plan's scope. Never by suppressing the rule (see section 2).
   - Security: a finding the diff introduces → fix it and record it as a deviation. A pre-existing finding, also in a touched file → follow-up, as its own fix on its own branch; name it at the top of **Follow-ups**.
   - Verifier items → as step 5 says. Review-pass findings → as step 5a says.
   - Lint violations that are pre-existing (not in the diff) → not this change's problem. Name them as follow-ups at most.
   - `Known pre-existing` and `Flaky` → name them separately in the report; they are not new failures.
   - Then run again only the checks the fixes can affect, in the background, plus the verifier and the review passes once more when steps 5 and 5a say so. Same freeze while they run.
- A per-step test in step 2 still runs directly in this thread; only the full suites are delegated.
- Any failure that is not a documented pre-existing one → not done. Report it as such.
- No commit, no push.

## 5. Independent verification

Dispatch the `implementation-verifier` subagent with the `subagent` tool during step 4.3, while the suites run. It reads the diff and the plan, not test results, so it doesn't wait for them. Give it the plan file path, the repository root, and the list of recorded deviations. Don't give it your own assessment: it must judge the diff, not your story. Wait for its report before the fix round.
- **Blocking item in code this plan changed** → fix it in the fix round (step 4.4) within the plan's scope, re-run the affected tests and the step's Verify, and record it as a deviation. Then dispatch the verifier once more. Don't start a third run; anything still blocking goes in the report as open.
- **Blocking item that needs new scope or a different approach** → a change of course: stop and ask.
- **Non-blocking items** → apply them only when they are about this diff (a leftover, a missing test for a planned change) and trivial. Anything else goes under follow-ups, also when it is trivial.
- The verifier is unavailable → the report says "Verifier: not run". Never claim it passed.

## 5a. Review passes

The verifier checks the diff against the plan; the review passes look at it with fresh eyes, the way a reviewer will after the PR opens. Dispatch the `review-pass` subagent three times in one message, one per lens (`correctness`, `tests`, `fit`), during step 4.3, and wait for all three. Give each the target `worktree`, the repository root, the issue text (or the plan file path), the numbered requirements from the plan, and `AGENTS.md` plus the docs it points to. Don't give them your own assessment or an earlier round's findings.

Triage each finding in the fix round (step 4.4):
- **In the diff and valid, critical or high** → fix within the plan's scope, record it as a deviation.
- **In the diff, medium** → weigh the risk of leaving it against the size and risk of the change; fix when that favours it, otherwise name it in the report with the reasoning.
- **Outside the diff, outside the plan, low or not valid** → drop it. A critical one outside the diff → follow-up.
- **Needs new scope or a different approach** → a change of course: stop and ask.
- A pass's **Questions** that the plan or the code can't answer → ask, batched.

A round whose findings led to a fix → run the three passes again over the tree as it now is. The loop ends on a round that leads to no fix, or after three rounds; what the third round still finds goes in the report as open. Skip the passes only when the diff holds no code (docs or config only), and say so in the report.

## Report

Write the report only after the checks have run. Show it, and save it next to the plan file as `<plan name>.implement.md` (overwrite on a re-run). The saved copy starts with a frontmatter block of counts, taken from **Deviations from the plan**:

```
---
kind: implement
key: <the plan's key>
date: <YYYY-MM-DD>
corrections: <n>
gaps: <n>
changes_of_course: <n>
verifier: not-run | pass | fail
review_rounds: <n>
---
```

The report contains, in this order:

```
## Result
<1-2 sentences: what now works. Or: which step is blocked and why>
Worktree: <path> on branch <branch>
Worktrees swept: <the sweep line from `.agents/shared/worktree.md`>
Issue: <the issue-status line, or "none">

<the three evidence blocks, as `.agents/shared/evidence.md` says: open changes of course, medium findings left with a reason, verifier items still open → Needs your judgement>

## Steps
- Step N — <what changed, file:line> — Test: <test case>, red before the fix: yes/no (bug), mutation: <defect> → red (must not change behaviour), or n/a — Verify: `<command>` → <actual result>

## Deviations from the plan
- <correction/gap>: <what the plan said> → <what was done, why>
- change of course: <what the plan said> → <the question asked> → <the user's answer>
(or "None")

## Verification
- `<command>` → <actual result, with counts; known pre-existing failures named separately>

## Security
- <security review (step 4.3) → findings and what was done> (or "Not applicable — <reason>")

## Verifier
- <PASS | FAIL (<n> open) | not run — reason>; <items fixed after the verifier, and items still open>

## Review passes
- <rounds run>, last round <clean | n open>; <findings fixed, findings weighed and left with the reason> (or "skipped — no code in the diff")

## Follow-ups
- <out-of-plan findings, not done>
```

Every result is something you saw in tool output this session. A check that did not run is written as **not run**, with the reason.

Then offer the next step in one line: a review of the uncommitted diff (findings outside this change become follow-ups, not edits), then `land` to commit, push and land it (`ship` when the issue still needs the analysis and plan).
