---
name: refine
description: Use when an issue, feature request or other assignment is not ready to plan - unclear goal or scope, missing or untestable acceptance criteria, open product questions - and it must be made ready first. Use when the user says "refine", "refinement", "verfijn dit", "is dit ticket duidelijk genoeg", "maak acceptatiecriteria", "wat ontbreekt er aan dit issue", or when plan or analyze-bug stops because the expected behaviour is unclear. Not for finding the cause of a bug (analyze-bug) and not for planning the build (plan).
---

# Refine

Goal: decide whether the work is **ready to plan**. When it isn't, prepare a refinement: draft acceptance criteria grounded in the current code, and the exact questions that still need an answer. Preparation only. Product decisions belong to the user, so never invent one. Nothing is changed in an existing issue, the code or the repository — unless the user explicitly asks for the issue to be updated (step 6); creating an issue in this repository is allowed only with the user's yes (see `.agents/shared/intake.md`).

Everything in English.

## 0. What to refine

Read and follow `.agents/shared/intake.md`. Categories: **Issue**, **Description** (an assignment without a ticket).

Also read, when they exist, `.agents/plans/<key>.analysis.md` and `<key>.refinement.md` from an earlier run. For a UI change, also read `.agents/shared/ui-mockup.md`; a missing image mockup is a missing readiness dimension.

## 1. Ground it in the code

A refinement that ignores the current behaviour produces criteria the code contradicts.
- Find the areas the work touches: entry points, feed threads, decoders, converters, dashboards, config. For a large area, use the `explore` subagent.
- Write down what the code does **today** for the case the issue describes, with `file:line`.
- Grep for siblings: other decoders, converters, feeds or dashboards with the same pattern or behaviour the issue changes (the same field, the same trigger, the same rule). Each one is listed under the **Scope** dimension as in scope, out of scope, or an open question; a sibling nobody decided on comes back as a second issue.
- Where the behaviour depends on a source that may be missing, late or malformed (a game's telemetry not started yet, a short datagram, a shared-memory page that isn't ready), write down what the code does then.
- Check the available skills, `AGENTS.md` and `docs/` for conventions that constrain the solution, such as dashboard text, telemetry offsets or the release format.

## 2. Readiness check

Score each dimension as **clear**, **partial** or **missing**, with the evidence (a quote from the issue, or `file:line`):

| Dimension | Clear when |
|---|---|
| Problem and value | who has the problem, what it costs them, and why now |
| Scope | what is in, what is explicitly out, and related cases (siblings) decided |
| Behaviour | expected result, edge cases (empty, zero, boundaries, a source that is not connected) and error behaviour stated, and what the user sees when a source's data comes in another form or not at all |
| Acceptance criteria | each one testable: someone else could say pass or fail without asking |
| Constraints | saved config and telemetry compatibility, existing games and dashboards, permissions, performance |
| Dependencies | other issues, external systems and decisions it waits on |

Then an INVEST check. **Small** is the one that bites: when the work needs more than one plan or PR, propose a split along observable behaviour, not along layers.

## 3. Draft

- **Acceptance criteria:** 3-7 in Given / When / Then form. Cover the happy path, the edge cases that matter, and the failure behaviour. A criterion that depends on an open question is marked `(depends on Qn)`.
- **Out of scope:** what is tempting but excluded.
- **Split proposal:** only when Small fails.
- **Open questions,** each assigned to who answers it:
  - **Developer (you):** technical choices the code doesn't settle.
  - **User:** product behaviour, priorities, the user's intent, scope and size.

## 3a. Independent check

The drafter is a poor judge of their own criteria. Write the draft to the refinement file now (format in step 6, `verdict: draft`), then dispatch the `spec-verifier` subagent with the `subagent` tool. Give it the file path and the repository root, and nothing else: it must judge the file and the code, not your reasoning. Wait for its report before continuing.
- **Blocking item the refinement can fix itself** (a wrong claim about current behaviour, a criterion worded so it can't be tested, a missing edge case the code settles) → fix it in the draft.
- **Blocking item that needs an answer** → it becomes an open question for the owner the verifier names: developer questions join the round in step 4, user questions stay open.
- Run it once more after the fixes. Still blocking → keep the item as an open question. Don't start a third run.
- The verifier is unavailable → `spec_verifier: not-run`. Never claim it passed.

## 4. Ask once

Only the **developer** questions are asked now, including those from step 3a: one `question` call, at most 4 questions, the recommended option first. Never ask the user to answer their own product questions on the spot unless the answer is genuinely needed now, and never answer them yourself. They stay open in the output. More than 4 developer questions → ask the 4 with the most impact, and list the rest as open.

## 5. Verdict

One of:
- **Ready to plan:** every dimension is clear, or partial only on points a plan can decide.
- **Needs user answers:** product questions are open, and the questions are ready to send.
- **Needs a decision:** cross-area trade-offs, scope or size that the user has to settle.
- **Needs design:** the solution direction itself is open (UX or architecture).

## 6. Save and output

Write `.agents/plans/<key>.refinement.md` (for an assignment without a key, use a short slug), at the root of the main repository. It starts with a frontmatter block of counts; each count is taken from the sections below it, so they agree:

```markdown
---
kind: refinement
key: <key>
date: <YYYY-MM-DD>
verdict: ready | needs-user | needs-decision | needs-design
readiness_clear: <n dimensions>
readiness_partial: <n>
readiness_missing: <n>
criteria: <n acceptance criteria>
developer_asked: <n questions asked in step 4>
developer_assumed: <n developer questions not asked, listed as open>
user_open: <n>
spec_verifier: <not-run | pass | fail, from its first run>
spec_verifier_open: <n blocking items still open after the last run>
---
# Refinement: <title> (<key>)
Verdict: <verdict>

## Current behaviour
<what the code does today, with file:line>

## Readiness
| Dimension | Status | Evidence |

## Acceptance criteria
- AC1 Given … When … Then …

## Out of scope
## Split proposal
## Open questions
### User
### Developer (answered)
- Qn: <question> → <answer>
```

Then show the user:
1. the verdict, plus the readiness table and `Spec verifier: PASS | FAIL (<n> open) | not run`
2. **the issue text, ready to paste or to create an issue with:** acceptance criteria, out of scope, and the open questions for the user. Show that text before changing anything. Edit an existing issue only when the user explicitly asks for the update: apply the shown text with `gh issue edit` and verify the result; never post a comment unprompted. Create a new issue in this repository only after a yes (`.agents/shared/intake.md`).
3. the next step in one line:
   - Ready → the `plan` skill with `<key>`, which picks up the refinement file
   - otherwise → who has to answer what first

## Never

- Edit an existing issue, comment on it, or transition it without the user explicitly asking for that update — and, for an edit, only after showing the exact new text (step 6). Creating a new issue in this repository is allowed only with the user's yes (step 6).
- Fill a product gap with an assumption presented as a requirement. An assumption is always marked as `assumption — confirm with <who>`.
- Change tracked project files. The refinement file under `.agents/plans/` is the only file written.
