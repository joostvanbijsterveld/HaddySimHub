---
name: analyze-bug
description: Use when a bug, error or unexpected behaviour must be understood before deciding on a fix - explains what is wrong and why, with evidence; no fix, no branch, no commit. Use when the user says "analyze-bug", "analyseer deze bug", "analyseer dit probleem", "zoek uit wat hier misgaat", "waarom gebeurt dit", "wat is hier aan de hand", pastes a bug ticket, error, log or customer report, or asks whether something is a bug or works as designed. Not for new features or change requests - those go straight to `plan`.
---

# Analyze bug

Goal: one clear explanation of **what the bug is and why it happens**, backed by evidence. Analysis only — no production code changes, no branch, no commit. The fix is a separate decision (`plan`, then `implement`).

Bugs and unexpected behaviour only. The input turns out to be a new feature or a change request → say so in one line and offer `plan` instead.

Everything in English: the explanation to the user, code, identifiers and any drafted issue text.

## 0. Which problem

Read and follow `.agents/shared/intake.md`. Categories: **Issue**, **Error, log or description** (ask them to include where it occurs), **Current branch** (a regression introduced there).

Got one → do not ask more up front. Missing details (game and version, dashboard, whether the source was connected, data) are gathered in step 2 or listed as open questions at the end.

Reduce the problem to three lines before reading code:

```
Trigger:   what the user did / what ran (game, dashboard, feed, input)
Observed:  what happened (exact error or log line, wrong value, missing output)
Expected:  what should have happened, and according to whom (spec, issue, earlier behaviour)
```

Expected unclear → that is itself a finding; the answer may be "works as designed".

## Delegate the investigation

Steps 1-4 below are the method. Hand them to the `bug-analyst` subagent (the `subagent` tool), so the searching stays out of this thread. Give it:
- the three lines, plus the raw source: ticket text and comments as fetched by the intake, or the error, log or description
- the repository root and the issue key or slug
- known pitfalls and environment details from `AGENTS.md` or `docs/`, when you have them

When it returns:
- **`## Questions` that block the analysis** → ask the user in one round. Then continue the same subagent with the answers (a follow-up on its session id), so it keeps what it already found.
- **`## Pitfalls not yet documented`** → offer to save each one to `AGENTS.md` or `docs/live-verification.md`. Don't save without a yes.
- **Then** present its report as the output below, together with the path of the saved analysis file.

The subagent is unavailable → carry out steps 1-4 yourself.

## 1. Classify

Pick the one that fits, it steers where to look:

| Type | Look first at |
|---|---|
| Regression — worked before | `git log` / `git log -S` on the area, recent merged PRs, a recent change to the feed or display selection |
| Latent defect — never worked for this input | the input's edge: a short datagram, an offset a game version moved, a missing or optional field, a unit, locale or number format |
| Integration — our side vs an external source | the contract at the boundary: UDP datagram, shared-memory layout, SimConnect mapping, config |
| Data / configuration — code fine, state wrong | how the state got there: the saved window config, the release version, a stale file |
| Works as designed — expectation is wrong | the spec, the issue that introduced the behaviour, the code comment or ADR |

## 2. Evidence

Collect, don't guess. Quote exact messages, not paraphrases.

- Error text / stack trace → find the panicking line or the log line, then read the whole flow from the trigger to that line. The cause is usually upstream of the symptom.
- Behaviour problem → trace the flow end to end, from the entry point (`main`, the runner tick, a feed thread, a Slint callback) through every hop to the value on screen. Name each hop with `file:line`.
- **Grep every caller and every sibling** of the suspect code. Same logic in another decoder, converter or feed → same problem there; name them.
- Regression → narrow the window with git history; `git bisect` only when cheap to run.
- Known pitfalls and designs: `AGENTS.md`, `docs/`, the ADRs, `docs/live-verification.md`. Check them before concluding.
- Environment differences: game version, locale, config, saved window state, a source that connects only under some conditions. A passing test does not rule out a bug that only exists with a real game attached.
- Reproduce when cheap: an existing test, a local run that only reads. `git status` must be unchanged at the end. The `bug-analyst` subagent never changes code. When a reproduction needs temporary diagnostic code or a throwaway test, it proposes one under **Suggested next check**. This thread may then do it with the user's okay, and reverts it afterwards.

## 3. Hypothesis → proof

Write the hypothesis down before testing it, specific enough to predict what you will see:
*"`crates/simhub-convert/src/acc.rs:47` treats a missing field as zero, so the speed gauge in `simhub-core` shows 0 at standstill"* — not *"something wrong with conversion"*.

Confirm with an observation (test, log, run, data), or reject it and write down what you ruled out. Three rejected hypotheses in the same direction → stop, list what is certain, pick a different direction.

Cannot reproduce → say so and continue from the evidence, with lower confidence. Never present an unconfirmed cause as the cause.

## 4. Impact

- Who/what is affected: every game, one game or dashboard, one source, one environment?
- Since when (regression commit/release, if found)?
- Data damage: is a wrong value shown only, or is wrong state written (the window config, the updater), and does it persist?
- Siblings: other decoders, converters or feeds with the same defect (from the grep in step 2).

## Output

Conclusion first, this shape:

```
## Problem
<2-3 sentences: what goes wrong, for whom, when>

## Cause
<the mechanism, with file:line of where it originates — not where it becomes visible>

## Evidence
- <observation → what it proves>
- Ruled out: <hypothesis> — <why>

## Impact
<scope, since when, data damage yes/no, other places with the same defect>

## Direction for a fix
<where the fix belongs (the shared place, not every caller) and the smallest change that removes the cause — 1-3 bullets, no code; other places with their own defect are follow-ups>
```

Verdict in the first line of **Problem**: **bug**, **works as designed**, **data/configuration**, **external**, or **unclear** (then: what information would settle it). Close with a confidence level and the claims that are still unverified.

Then stop and offer the next step in one line — do not start it:
- fix it → `plan` (writes the plan file), then `implement` on a new branch off the main branch
- an issue → deliver the title and description text; offer to create it in this repository (ask first), following `.agents/shared/intake.md`
- more information needed → the concrete question for the user; if the expected behaviour itself is unclear, offer `refine` for `<key>`

## Not this skill

- Cause and fix both obvious within a minute → say so and offer `plan` directly (a short plan), then `implement`.
- User already wants the fix and the cause is known → `plan`, then `implement`.
- Reviewing an existing fix → `pr-review`.
