---
name: pr-review
description: Review a PR or branch - a colleague's or your own - against the issue it implements - requirements coverage, architecture (seams, implicit concepts), correctness, tests, security, performance, scope, checks, plus three independent review passes (correctness, tests, fit) whose findings are verified and triaged; for structural changes it adds a short reading-order and decisions section so the change can be followed before it is judged. Asks nothing the PR can answer; reports findings and a verdict, changes nothing on its own. Use when the user says "pr-review", "review deze PR", "review PR #123", or asks for a review of a feature/change PR against its issue, including bot dependency-update PRs (versions, majors, advisories, patches).
---

# PR review

Review a PR against **what was asked** (the issue), on every check below. There is no focus selection: every review covers tests, security, performance and architecture, because the risk in a change is rarely where the reviewer expects it.

**Read-only, always.** The review never edits files, commits, pushes, posts PR comments or changes the issue - not even when the user asks for fixes afterwards; that is a separate task outside this skill. It runs no tests or builds: CI does that, and the review reads CI's result. `git status` after the review equals `git status` before. Run `git` and `gh` through the shell.

Bug-fix PR → also check, as part of step 4: the fix sits at the root cause (the shared place all callers route through, not one caller), and a regression test exists that asserts the reported behaviour, meaning it would fail on the old code (judged by reading the test against the old code, not by running it).

Dependency-update PR (bot author, or the diff touches only `Cargo.toml`, `Cargo.lock`, `deny.toml` and small adaptations) → the "issue" is the PR body plus the repo's own update rulebook, if it has one (look in `AGENTS.md`, `docs/`, `.github/`, the skills dirs); skip the issue question in step 0 and run step 4b on top of the generic checks.

For a UI change, also follow `.agents/shared/ui-mockup.md`. Compare the delivered UI (the diff and PR screenshots when present) with the image fixed in the issue; a deviation is a blocking finding unless the issue or plan was updated first.

## 0. Whose PR, then the issue

**Colleague's PR or your own.** First find the target (step 1) and compare the PR author with the logged-in user (`gh api user --jq .login`). Your own PR gets the same full review: a self-review before a colleague looks, never a replacement for their approval. The output then says so in its verdict line, and **Questions for the author** become open points for yourself. The review stays read-only; fixes are a separate task, and `watch-pr <n>` follows the comments afterwards.

**Ask nothing the PR can answer.** The only input that may need a question is the issue behind this PR: follow `.agents/shared/intake.md`, also looking for keys in the PR title and body (`#<n>` or `joostvanbijsterveld/HaddySimHub#<n>`). Categories: **Issue**, **PR description only**, **None**. A detected key is used without asking. "PR description only" and "None" mean the review runs against the PR body and the default checks.

- **Focus points are never asked.** Text in the args after the target (`pr-review 123 check the decoder offsets`) is a focus point: step 3 investigates it first and answers it explicitly. Without one, the review is the same full review.
- **The extra explanation for structural changes is never asked.** Step 2a decides it from the tracer's report.

## 1. Target and issue

Target: PR number, branch or path in the args, else the current branch.

```
gh pr view <n> --json number,title,body,headRefName,baseRefName,url
gh pr diff <n>          # or: git diff <base>...HEAD
```

Issue: read it and its comments as the intake says; comments matter when acceptance criteria are discussed there. Reduce it to a short list of **requirements / acceptance criteria**, numbered. Implicit requirements count (e.g. "works for the other games too", "the installed copy still updates") - mark them as inferred.

## 2. Requirements coverage

**Fan out first.** Right after step 1, dispatch the independent reads together, so they run in parallel while you work through steps 2-4:

- **Trace:** the `change-tracer` subagent with the PR number, the repository root, the numbered requirements and the focus points from the args (if any). Always runs. Its report is the input for the structural decision (step 2a), for step 3b, and for the callers/siblings and reachability checks in step 4.
- **Review passes:** three `review-pass` subagents, per step 4c. Skipped for a dependency-update PR; the 4b checks cover it.
- **CI:** `gh pr checks <n> --watch=false`; any check red → the `ci-failure-triager` subagent with the PR number, the repository root and the known CI noise. Its classification is step 5's result.
- **Dependency-update PR:** one `general` subagent per major bump, and one for all `[patch]`/version pins together (step 4b); at most 8 subagents, batch the majors beyond that. Give each the crate, from → to version, the repository root and the PR number, the matching bullet of step 4b copied verbatim, and the rule "read-only: no edits, no git writes, `gh api` only as a GET". Each returns one line per breaking change or pin: what it is, how the repo uses it (`file:line`), verdict, evidence (changelog or release URL).

The subagents collect; the review judges. Before a finding rests on a subagent's claim, read the cited lines yourself; a pass or tracer can be confidently wrong. A subagent unavailable → do the same reads yourself, in the step they belong to.

Per requirement: implemented / partially / missing / not verifiable from the diff, with `file:line` as evidence. Also list what the PR does that the issue does not ask for - scope creep is a finding ("review separately"), unless the PR body declares it.

## 2a. Structural changes: reading order and decisions

Every review explains the change: the summary block in the output (Goal, Approach, Deviation from the issue) is always there. For a **structural** change the output adds two short sections - **Reading order** and **Decisions** - built from the tracer's report and the issue already read; no separate file, no second trace. Decide it from the tracer's report as soon as it returns; never ask.

Structural when any of these holds:

- it introduces or widens a seam (tracer **Seam**);
- it adds or changes an external write, job or other background work (tracer **External writes**);
- it changes a contract: a `DisplayUpdate` variant, a telemetry struct or byte offset, a `GAMES` entry and process name, a `DashboardSnapshot` field, a public type another crate consumes, a config or release-file format (tracer **Contracts**);
- it adds an abstraction (trait, generic layer, shared pipeline) or a dependency between crates;
- it adds a third-party crate or replaces one with another;
- it changes the state model: caching, statics, concurrency, the feed-to-UI channel.

Not structural: dependency-update PRs that only bump versions (step 4b covers them), text, styling and Slint layout without logic, config values, test-only changes, renames without behaviour change, and a fix local to one function that changes no contract.

In doubt → structural. Extra sections too many cost tokens; too few cost understanding.

- **Structural** → add both sections to the output (template below):
  - **Reading order** - numbered steps from entry point to rendering: `file:line`, what happens there, why it changed (tracer **Reading order**). More than 3 hops or more than one layer → a Mermaid flow diagram instead of prose steps.
  - **Decisions** - the 2-4 choices that shape the change: what was chosen, the alternative rejected, why (plan, PR body or comments; otherwise mark `inferred`), and the trade-off it costs. A seam introduced or widened is one of the decisions: name what it makes explicit and what it leaves implicit, with what each implicit point costs later (`.agents/shared/design-review.md`).
  - The tracer's intent-vs-code items become findings or requirement updates as usual (steps 2 and 6); hidden impact is already covered by its **Callers and siblings** and **Hidden dependencies**.
- **Not structural** → no extra sections. The output says so in one line, naming why no criterion holds.

## 3. Focus points from the args

Only when the args hold focus points. Each gets its own explicit answer in the output - even when the answer is "fine, because …". Investigate them before the generic checks. They add depth; they never narrow the review.

## 3b. Architecture

Always, also without a focus point: follow `.agents/shared/design-review.md`. Name the seam the PR introduces or widens, then answer each check against the diff and the code around it. External writes, jobs or concurrent state changes → also checks 10-15, tracing the flow from the feed or the update check to the last external write and asking at each write what a crash or retry right after it does. Read the whole seam, not only the hunks: the abstraction, every implementation, the shared pipeline and its entry points. The tracer's **Seam** and **External writes** sections list them with `file:line`; apply the checks to those. Findings it weighs as "now or never" are blocking - the PR description calling them follow-ups does not change that.

## 4. Generic checks

Only on the paths the diff touches:

- Correctness: edge cases (empty, zero, boundaries, a short datagram, a page that isn't ready), all callers/siblings of changed functions (`grep`), a value that is missing or in another unit.
- Offsets and units: a decoder reads the offsets the game publishes; a struct field, a scaling factor or a sentinel changed → say which offsets and which game version, and whether the test pins them.
- Locale and formatting: number and date formatting that depends on the OS culture while the dashboards show a fixed format; the truck dashboard is Dutch and must stay Dutch.
- Shared state: the feed thread and the UI thread, channels and locks, a decoder that blocks the tick, `Arc`/`Mutex` held across a sleep, a watcher that restarts the app.
- Reachability: a new branch, parameter, struct field or `GAMES` entry - `grep` the callers that can actually set its input. Unreachable → delete it; reachable only in a scope that lacks the context it needs (a dashboard that never gets that telemetry) → a finding.
- Deliberate non-obvious choices (a sentinel treated as zero, a per-game workaround, a deliberately different idiom next to the house pattern) carry a one-line comment saying why, and a test pinning the behaviour. An inaccurate comment is a finding.
- Security at trust boundaries: input from outside the process (a UDP datagram, SimConnect, a shared-memory page), file and path handling, the update download and its unpacking, secrets or config. Validate the length and the fields before indexing; a panic on a short datagram is a finding.
- Performance: per-frame allocation or locking in the decoder or converter hot loop, a full re-read of a game's memory where a field would do, unbounded channels or log growth, work on the UI thread that belongs on the feed thread. A performance claim in the PR body or a comment needs evidence: a measurement with a real game or a realistic frame rate, and a baseline from before the change; a mock-only measurement is not evidence.
- Suppressed lint rules are a code smell. This covers every new `#[allow(...)]`, `#![allow(...)]`, a rule lowered or turned off in `clippy.toml` or the workflow, and `#[expect]` where a fix is possible. For each one, fix the underlying issue. It is acceptable only with a comment explaining why the rule does not apply there, scoped to the smallest possible range (one item, not a file or crate); without that, it is a finding.
- Tests: new behaviour covered at the right level (a decoder rule → a unit test in the crate that owns it; a whole run → the app's demo path). Tests assert the requirement, not the implementation; a value that crosses hops (decoded here, shown there) is asserted at the end of the hand-off, not only where it is set. Named as a sentence describing the behaviour.
- Claims in the PR body and in replies to review threads ("added a test", "covered by …") are checked against the code at the named commit.
- Slint window and dashboard: labels that could truncate at 1680×1050, units and decimals consistent with the neighbouring fields, Dutch truck labels unchanged, a layout that still fits the smallest supported size.
- Project pitfalls and conventions: `AGENTS.md` and `docs/` (architecture, ADRs, `docs/live-verification.md`). Check each pitfall listed there against the diff; read the conventions before flagging style. Also rules stated in a comment in the touched file ("keep sorted by …"), and how sibling files do the same thing (inline literals vs named constants).

## 4b. Dependency-update checks

Requirements are the rulebook's rules plus the claims in the PR body; each claim is verified, not trusted. Read manifests and lockfiles from the PR head through the GitHub API (`gh api`) or a temporary local ref (`git fetch origin pull/<n>/head:<tmp>`, `git show <tmp>:<path>`, delete `<tmp>` afterwards); the temporary ref is this review's only git write, the branch and the worktree are never changed. Parse `Cargo.lock` with `cargo tree`/`cargo metadata`, never by eye.

- **Version specs:** a new `>=` or a loosened range in a `Cargo.toml` dependency is a finding where the repo pins versions. A crate the body calls "deferred" or "unchanged" must be byte-identical to the base in `Cargo.toml` and `Cargo.lock`.
- **Majors:** list every major bump, labelled or not. Read the upstream changelog for the exact from→to range and check each breaking change against how the repo uses the crate (`grep` imports, feature flags, build options). `simetry`'s features matter: the defaults run bindgen and need libclang, so a feature change that enables them is a finding.
- **Patches and pins:** per `[patch]` entry or exact pin, record the crates it patches, the release it holds back and that release's age today, and whether a lockfile update would suffice. Classify: still needed / retire-able now / not needed at all (every parent range already admits the newer version).
- **Code adaptations:** claims like "the option is ignored now" or "the API was renamed" are checked against the upstream source at the exact released tag (`gh api repos/<owner>/<repo>/contents/<path>?ref=<tag>`), not the default branch.
- **New suppressions of deprecation warnings:** check whether the crate now offers the replacement; a "tracked separately" comment needs an actual issue. Report when the deprecated API disappears (next major) since that blocks the next upgrade.
- **Security claims:** the advisory (`cargo audit`, RUSTSEC id) is resolved in `Cargo.lock` at the installed version, and the remaining `cargo audit` findings match the body. Say whether our code actually calls the patched API or the crate only arrives transitively, and whether `deny.toml`/`cargo deny check` still passes.

Output: requirements become the rulebook rules and body claims; add a **Patches/pins** table (crate, pin, held back, age now, parent range, verdict) after Requirements (after Focus points when the args gave them).

## 4c. Independent review passes

Your own review is anchored on the tracer's map and on what you read first. Three passes with fresh eyes catch what that anchor hides. Each is a `review-pass` subagent with one lens, dispatched in the fan-out so they run while you work through steps 2-4:

1. **correctness** - edge cases, callers and siblings, error handling, concurrency, trust boundaries, byte offsets.
2. **tests** - would each new test fail on the base code; which requirement has no test that pins it.
3. **fit** - the right change for the issue (root cause for a bug), fit with neighbouring games, feeds, converters and dashboards, repo conventions and review checklist, scope.

Brief each with the target (PR number, or the branch when there is no PR), the repository root, the issue text copied verbatim (title, description, acceptance-criteria comments; the pass does not read the issue itself), the numbered requirements, its lens, the focus points from the args (if any) and, when already known, the paths of `AGENTS.md`, `docs/` and the ADRs. Never your own findings, the tracer report or the step 2a sections: a pass that is handed your conclusions returns them confirmed. A subagent unavailable → run the three lenses yourself as separate, explicit sweeps after step 4, each re-reading the diff from the top.

## 5. Checks

```
gh pr checks <n> --watch=false
```

Red → the `ci-failure-triager` report from the fan-out: per failure the job, the error line and its classification; don't read raw CI logs in this thread. No subagent → job + failing step's error line. Pending → say so; the verdict is then conditional on CI. No tests or builds run locally; CI is the source for test results. The required check is `Rust tests`; `Rust quality` and `Coverage` run alongside. A known flaky or pre-existing failure (`AGENTS.md`, `docs/`) is named as such, not reported as a finding.

## 6. Triage

Merge the findings of your own review (steps 2-5) with those of the three passes (when they ran), then triage each one, reading the cited lines yourself (step 2's rule). Duplicates merge into one line; a finding raised independently by two or more sources is noted as such.

- **A requirement not or partly met** → updates that requirement's line under Requirements, not Findings.
- **Seam, contract or external-write findings** → weighed with `.agents/shared/design-review.md`'s weighing, as in step 3b, not with the pass's severity.
- **In scope and valid** → keep. critical/high → ❌, blocking. medium → ⚠️. low (passes only report lows that break a written convention) → ⚠️.
- **Outside the PR** (code it neither changes nor makes reachable) → kept only when critical (security hole, data loss, a crash on a real game), as ⚠️ `pre-existing — separate issue`, never blocking. Otherwise dropped.
- **Not valid** (the cited lines don't show it, a caller the pass missed handles it, a repo convention allows it) → dropped.

Every dropped finding of severity medium or higher gets one line under **Dropped** with the reason, so the user can see what was weighed. A pass's question you can answer from the code is answered and gone; the rest go to **Questions for the author**.

## Output

A 3-5 line summary block, then the explanation line, the verdict, requirements, focus points (only when the args gave them), architecture, (structural only: reading order and decisions), findings worst first. The summary states intent and design - **Goal** (which problem from the issue), **Approach** (the core design, key files), **Deviation from the issue** (where the approach differs from what the issue proposed, or "none"). One finding per line: `file:line — what is wrong → what it should be`. No restating the diff file by file.

```
Goal: <the problem from the issue this PR solves>
Approach: <core design in one or two sentences, key files>
Deviation from the issue: <where and why, or "none">
Explanation: structural: <criterion> — Reading order + Decisions below | skipped — not structural: <why no criterion holds>

PR #<n> "<title>" (<issue key>)[ — own PR, self-review] → Verdict: fix first

<the three evidence blocks, as `.agents/shared/evidence.md` says: blocking items whose fix is a choice, Questions for the author, medium findings → Needs your judgement; CI result → Verified; requirement and finding verdicts read from code → Spot-check>

Requirements
✅ 1. <requirement> — <file>:<line>
⚠️ 2. <requirement> — partially: <what is missing>, <file>:<line>
❌ 3. <requirement> — not implemented

Focus points (only when given in the args)
✅ <focus point> — <why it is fine>, <file>:<line>
⚠️ <focus point> — <gap>

Architecture — seam: <what the PR introduces or widens, or "no seam touched">
❌ <check> — <what is implicit/coupled>, <file>:<line> → <fix>; later: <what waiting costs>
⚠️ <check> — <cheap-later point> → <fix>

Reading order (structural only)
1. <file:line> — <what happens> — <why it changed>
<or a Mermaid flow diagram when >3 hops or >1 layer>

Decisions (structural only)
- <choice>: <chosen> over <alternative> because <why, or inferred>; cost: <trade-off>

Findings
❌ <file>:<line> — <what is wrong> → <what it should be>  (also raised by: <pass>)
⚠️ <unrelated change> — review separately
⚠️ <file>:<line> — pre-existing — <critical issue> → separate issue
✅ CI checks green (<n> passed).

Questions for the author
? <what the code cannot settle> — <file>:<line>

Dropped
- <finding> (<pass>) — <not valid: why | out of scope>

Worth saying out loud
👍 <what was done well> — <why it matters / what it is easy to get wrong>, <file>:<line>

Blocking: <which items>.
```

**Worth saying out loud:** 2-4 things the PR does well, each specific and backed by a `file:line` or a check you ran: a rename with zero stale references, a test that pins the subtle case, a design that turns scattered edits into one row, a deliberate choice that is easy to get wrong. No generic praise ("clean code", "nice work"); nothing that only restates the diff. Also present when the verdict is **fix first** - then it is the part to keep while fixing the rest.

Verdicts: **ship** / **fix first** / **does not implement the issue** (say which requirement is missed or misread).

No essay after the list. End the review there - no edits, no commits.
