---
name: ship
description: Use when an issue should go from intake to a merged change in one run - the issue-driven factory - chains analyze-bug (for a bug with an unknown cause), plan, implement, the internal review passes and land. Low and medium risk merge themselves once the required check is green; high risk stops at an open PR for the user. Use when the user says "ship", "pak dit op", "werk dit issue af", "van issue tot main", "maak het af", "doe het hele traject". For a single step, use that step's skill.
---

# Ship

Goal: one issue carried from intake to `main` in one run, or to an open PR when the risk is high, without the user typing each next step. The phase skills do the work by their own rules; this skill only decides whether to go on or to stop for the user.

Everything in English, as in the phase skills.

## 0. Intake

Read and follow `.agents/shared/intake.md` and `docs/factory.md`. Categories: **Issue** (required), **Bug analysis** (an analysis from this session or `.agents/plans/<key>.analysis.md`), **Plan file** (an existing `.agents/plans/<key>.md`: start at phase 3), **Description** (no issue yet → create one first, `gh issue create`). One issue per run; several → one run each.

For a UI change, also follow `.agents/shared/ui-mockup.md`; a missing image mockup stops before `plan` and is handed to `refine`.

Say the issue, the risk and the size budget at the start, so the user can see how far the run will go.

Then run the worktree sweep from `.agents/shared/worktree.md` once, before phase 1: merges between sessions are cleaned here instead of being carried along. Its one-line result goes in the report. The phases run their own sweeps too; this one is what catches a run that stops before `implement`.

## Phases

Run each phase by reading and following that skill's `SKILL.md` in `.opencode/skills/`, with one exception: the skill's closing "offer the next step" or "do not start it" line is replaced by the gate after it. A phase skill's own questions (plan's one round, implement's change of course, land's scope split) are real decisions: ask them as that skill says.

1. **Analyse** — only for a bug whose cause is not known yet (no analysis, and the cause is not obvious from the issue). Run `analyze-bug`.
   Gate: verdict **bug** → go on, with the analysis as the plan's input. Any other verdict (works as designed, data/configuration, external, unclear) → stop with its report.
2. **Plan** - run `plan`.
   Gate: stop when the plan stops for refinement (offer `refine`), when the verifier still has blocking items after its second run, when **Decisions** holds `assumed` items, or when its **Size** says `split`. In the last two cases, list them and ask once: **Go on with these assumptions** (Recommended) or **Change** (the user names which); a `split` needs a new issue per part, not an override. A high-risk plan also stops here: show the plan path and its 2-3 output lines and ask once **Implement this plan** (Recommended) or **Change** - unless this is an unattended factory run and the issue is already `ready` (pre-approved PR lane), in which case continue to implement; the change still stops at an open PR and is never auto-merged. Otherwise go on without asking, and show the plan path and its 2-3 output lines in passing.
3. **Implement** — run `implement` on the plan file.
   Gate: stop when its report has new failures, verifier items still blocking, or review-pass findings still open at critical or high.
4. **Dashboard check** — only for a high-risk change that alters the window or the layout, or when the user asked to see a medium-risk dashboard change.
   - Capture before/after screenshots of the affected dashboard (`race`, `rally`, `truck` or `flight`) on the same demo data with `scripts/capture-dashboard.sh --demo <kind> --output <png> --dir <worktree>` (own Xvfb, 1680×1050; `--bin` skips the build). Name the outputs `<kind>-before.png` and `<kind>-after.png` and name both paths in the report — `land` embeds exactly those files. After = the worktree; before = a detached worktree at `<base>` = the merge-base of the worktree branch with `origin/main` (`git worktree add --detach <tmp> <base>`), removed again after the capture. View both PNGs with the read tool and compare labels, values, units and layout; say when a difference is intended. One pair per affected dashboard: a shared component (header, metric cards) changes every dashboard, so capture each kind it can change — or name in the report the kind(s) judged representative and why.
   - If the capture script fails, the report's Dashboard check line says `not captured: <reason>` and `land` writes the same in the PR; a live fallback (next bullet) is only for a host with a real display. Never present a PR as captured when it is not.
   - Where bash/Xvfb is unavailable (a Windows interactive host), start the app live instead: `cargo run -p simhub-app -- --no-update --demo <kind>`. Check the window at 1680×1050.
   - Compare the after capture with the image mockup named in the issue per `.agents/shared/ui-mockup.md`; a deviation is a gate, not a styling opinion.
   - Interactive: show the user both captures (or the live window) and ask once: **Looks right** (Recommended) or **Change** (the user says what). A change within the plan's goal → make it with the rules of `implement` step 2, re-run the affected tests, capture again, and ask again. A change outside the goal → a follow-up, not this PR.
   - Unattended (a scheduled or background run — nobody to ask): do not stop here. Capture, continue to phase 5, and stop at `land`'s open PR; the eye gate happens there, with the screenshots embedded.
   - Stop the app when the check is done.
   - A dashboard value that the converter tests cover needs no eye gate; a layout change does.
5. **Land** - run `land`. Low and medium risk arm auto-merge and merge themselves once the required check is green; high risk stops at the open PR (never auto-merged). In an interactive run it hands over to `watch-pr`; in an unattended run it reports and stops without starting `watch-pr`.

Never merge a high-risk change, a red required check or a pending one. Never approve, never force-push, never bypass branch protection.

## At every gate

A gate is where the run waits for the user, so ask it in chat: the issue and title, the phase, the question in one sentence and your recommendation. When this turn was not started by a user message (a scheduled or background run), say in one line that the run stopped at a gate; do not send anything anywhere else.

## Report

After phase 5, or at the gate where the run ended:

```
## Ship <key> — <merged on main | PR <url> | stopped at <phase>>
- Issue: #<n> <title> — risk <low|medium|high> (<why>)
- Analysis: <path | skipped — cause known>
- Plan: <path> — <n steps>; size: <files, crates, lines>; assumptions: <list | none>
- Implement: <worktree, branch>; checks: <result>; verifier: <result>; review passes: <result>
- Dashboard check: <looks right | changed: what | same as the base demo | captured before/after (<paths>) | not captured: <reason> | live eyeball: why | skipped — no layout change>
- Landing: <auto-merge armed | merged | PR waiting: why | skipped: why>
- Worktrees: <the sweep line from `.agents/shared/worktree.md`>
- Stopped for: <the open question | none>
```

## Not this skill

- Reviewing a colleague's PR → `pr-review`.
- Only one step, or the user wants to look at the plan before implementing → that step's skill.
