---
name: plan
description: Write an implementation plan to a plan file, ready for the implement skill. Use when the user says "plan", "maak een plan", "plan dit", "werk het plan uit", "hoe gaan we dit aanpakken", asks to scope or break down a fix or feature before building it, or when implement stops because there is no plan file.
---

# Plan

Goal: one plan file that `implement` can execute without making a design decision. Planning only: no production code changes, no branch, no commit.

Everything in English: the explanation to the user and the plan file.

## 0. What to plan

Read and follow `.agents/shared/intake.md`. Categories: **Issue**, **Bug analysis** (offer this when `analyze-bug` ran in this session, or when `.agents/plans/<key>.analysis.md` exists for the key; read that file), **Refinement** (offer this when `.agents/plans/<key>.refinement.md` exists; its acceptance criteria and answered questions are input, and its open questions block the plan), **Description**, **Current branch** (continue work already started there).

## 1. Read before planning

A plan built on unread code is fiction. For a UI change, follow `.agents/shared/ui-mockup.md`: the image fixed in the issue is the visual contract; without it, stop and offer `refine`.
- Read every file the change will touch, plus its tests. Note the conventions there: that is how the change should look.
- Grep every caller and every sibling of the code you'll change. Same pattern elsewhere → in scope or explicitly out of scope, never unmentioned. Every decoder, converter, feed and dashboard that follows the same shape is a sibling. Mentioned is not included: a sibling is in scope only when the goal is not met without it (it shares the root cause, or the issue's scenario runs through it). A sibling with its own, separate defect is a follow-up.
- Check `AGENTS.md`, `docs/` and the ADRs for pitfalls, test commands and known failures.
- Check the available skills for every kind of file or change the plan touches (`.opencode/skills` and `~/.config/opencode/skills`; match on each `SKILL.md` description). Read every matching skill, follow its rules in the steps, and name it in the step it applies to (`Skill: <name>`).

## 2. Decide

**List the decision points.** While reading in step 1, write down every choice the plan has to make. Check each type below:
- **Approach:** where the change lives and how it is built.
- **Scope:** siblings found by the grep, whether they are in or out.
- **Behaviour:** what the user sees, messages, edge cases, defaults. Name the edge cases and failure paths explicitly, per step; each one gets its own test case. Check at least:
  - every state involved: game not running, game running without telemetry yet, telemetry that stops mid-run, a second game starting;
  - non-default data (empty collections, optional telemetry values a game omits, values from a source that may be missing or in another unit);
  - every failure the change can meet (a short datagram, a decoder that rejects the data, a shared-memory page that isn't ready, an update check that fails), and what the user sees then;
  - stateful UI (the waiting screen, a repaint while the next frame arrives, a window position that no longer lies on a monitor, a dashboard switch mid-run);
  - dashboard text and layout: labels that could truncate at 1680×1050, units and decimals consistent with the neighbouring fields, Dutch truck labels unchanged.
- **Seam / external writes:** when the change introduces or widens a seam, writes to an external system, runs as a sync or job, or changes state that two actors can change at once, go through `.agents/shared/design-review.md`. Each check that applies is a decision point: make the concept explicit in this change, or record why not. A "now or never" point is never deferred to a follow-up.
- **Data:** compatibility with existing telemetry offsets, saved window config, the release file the updater expects.
- **Feature flag:** this repository has none. A plan that introduces one needs a decision, never for a bug fix or a change without behaviour (refactor, tests, docs, build).
- **Test level:** unit in the crate that owns the rule, or a whole-run check; say which when it isn't obvious.

**Unclear issue → refinement, not a plan.** If the goal or the expected behaviour itself is unclear (no acceptance criteria and the code can't settle it), don't ask the user to invent it. Stop and offer the `refine` skill for `<key>`, which prepares the refinement and the questions for the user. Plan once the refinement says "Ready to plan".

**Sort each point.**
- **Settled:** the issue, the args, existing code conventions or the docs give the answer. Decide it and record where the answer came from.
- **Open:** anything that is not settled, including ties where two or more options are viable with different trade-offs.

**Ask the open points in one round.** Use one `question` call, with at most 4 questions and 2-4 options each. Put the recommended option first, with "(Recommended)" in its label. Each option's description gives the trade-off in one line. More than 4 open points → ask the 4 with the most impact, decide the rest yourself, and list them under **Decisions** marked `assumed — override if wrong`. No open points → no questions. Never ask a second round; an answer that raises a new question goes into the plan as an assumption.

**Keep the PR small.** One plan is one PR with one goal. In scope is only what the goal needs: the change itself, its tests, and what breaks without it. Refactors, renames, reformatting, cleanups and fixes in neighbouring code are follow-ups, even when they are cheap or sit in the same file. Exception: a refactor without which the change can't be made correctly; it gets its own step that says why. Small is not sloppy: tests, edge cases, error handling and security for the goal itself stay in. The goal needs more than one observable behaviour change (an "and" in the goal) → propose a split into separate plans, as one of the questions in the round above.

**Size budget.** Estimate the diff while deciding: files, crates and roughly changed lines. More than one crate, more than roughly 400 lines, a new dependency or a second observable behaviour → split into issues before implementing, and ask it in the round above. A plan that fits states `Size:` in the file; `ship` stops on `split`.

**Then:**
- Order the steps by risk: the step that could invalidate the approach comes first.
- Keep it proportional: a two-line change gets a ten-line plan and usually no questions.

## 3. Write the file

Path: `.agents/plans/<issue-key-or-branch-slug>.md`, at the root of the main repository: the parent of `git rev-parse --path-format=absolute --git-common-dir`. That makes it the same in a worktree. File already exists → read it first, update it in place, add 1 to `revision`, and say what changed.

The file starts with a frontmatter block of counts; each count is taken from **Decisions**, so they agree:

```markdown
---
kind: plan
key: <issue key or branch slug>
date: <YYYY-MM-DD of the first version>
type: bug | feature
revision: <1 for a new file>
decisions_settled: <n decisions whose source is the issue, a convention or the code>
decisions_asked: <n decided by the user's answer>
decisions_assumed: <n marked assumed>
verifier: not-run | pass | fail
verifier_open: <n blocking items still open after step 5>
---
# Plan: <title> (<issue key>)

## Scope
Type: bug | feature — <bug: tests first, red before the fix; feature: tests present and green when the step is done>
Goal: <one sentence, observable outcome>
Size: <n> files, <n> crates, ~<n> changed lines — ok | split
In scope: <changes>
Out of scope: <tempting but excluded, incl. siblings deliberately left alone — each one a follow-up or not needed>

## Approach
<chosen approach and why; rejected alternatives in one line each>

## Decisions
- <decision point>: <chosen option> — <user | issue | convention `<file>` | assumed — override if wrong>

## Steps
1. **<title>**
   - Files: `<repo-relative path>`
   - Skill: `<name>` — only when a skill covers this step
   - Change: <what and how, concrete enough to act without guessing>
   - Test: `<test file>` — <new or changed test case that asserts this step's behaviour, plus one per edge case and failure path; for a bug it fails before the fix>
     (only when the step changes no behaviour: `none — <reason>`)
   - Verify: `<runnable command>` → <expected result>

## Verification
- [ ] `<command>` → <expected>
- [ ] <acceptance check against the goal>

## Risks
- <risk> — <mitigation or how it is detected>

## Feature flag
no — this repository has none (a decision to add one is needed) | yes — `<flag-key>`, gates: <which behaviour>

## Security
Relevant: yes|no — <which trigger, or why none applies>

## Assumptions
- <believed true, not verified>
```

## 4. Check before handing over

- Every path in **Files** exists (or the step creates it) — checked, not remembered.
- Every **Verify** is a command that runs as written in this repo.
- No "TBD", "decide later" or "update the code".
- Every step and every **In scope** item traces to the **Goal**. A step the goal doesn't need moves to **Out of scope**.
- Every decision point from step 2 has a line under **Decisions** with its source; no step relies on a choice that isn't listed there.
- **Feature flag** is filled in. The default is `no` because the repository has none; a `yes` needs a decision, and then the steps register the flag, gate the new behaviour and test both states.
- **Security** is filled in. It is `yes` when the change touches any of: input from outside the process (UDP, SimConnect, shared memory), file/path handling, secrets or config, dependencies, logged telemetry or personal data.
- **Type** is set: `bug` for a bug report, otherwise `feature`.
- **Size** is within the budget (`ok`), or the plan names the split into issues, one per part.
- Every step has a **Test** line; every behaviour change has a real test case in it, following the test conventions of that file. Every edge case and failure path named under **Behaviour** has its own test case, not only the happy path.

## 5. Independent verification

After your own check, dispatch the `plan-verifier` subagent with the `subagent` tool. Give it the plan file path and the repository root, and nothing else. It must judge the file and the code, not your reasoning. Wait for its report before continuing.
- **FAIL** → fix every blocking item in the plan file, then dispatch it once more. Still blocking after that second run → keep the item, add it to **Risks**, and name it in the output. Don't start a third run.
- **Non-blocking items:** apply them when they are cheap. Otherwise add them to **Risks** or **Assumptions**.
- The verifier is unavailable → say "verifier not run" in the output. Never claim it passed.
- Write the outcome into the frontmatter: `verifier` (`pass`, `fail` or `not-run`) and `verifier_open`. Recount the `decisions_*` fields when the fixes changed **Decisions**.

## Output

The file path, then 2-3 lines: goal, number of steps, size and every decision marked `assumed`, so the user can override it before implementing. Then the verifier result: `Verifier: PASS` or `Verifier: FAIL (<n> open)`, with the open items. Then offer one line: run `implement` with that path. Do not start implementing.
