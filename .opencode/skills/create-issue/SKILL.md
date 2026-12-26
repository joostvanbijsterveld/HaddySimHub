---
name: create-issue
description: Use whenever the user wants to create, file, open or log a new GitHub issue - interrogates critically over several rounds before anything is filed, so the issue states an observed problem, a testable expectation, a decided scope and a size/risk classification; then drafts the issue in the repository template shape and creates it only after a yes. Use when the user says "create-issue", "maak een issue", "issue aanmaken", "ik wil een issue", "nieuw issue", "open een issue", "log dit als issue", "zet dit in een issue", "no issue yet, create one", "file this", or "open an issue for ...". Not for an existing issue that needs sharpening (refine), finding a cause (analyze-bug) or building the change (plan).
---

# Create issue

Goal: an issue that is worth filing and ready to work — an observed problem or one observable outcome, a testable expectation, decided scope, size and risk — created only after the user has answered critical questions. The interrogation comes first; nothing is filed until the dimensions are covered and the user says yes.

Everything that lands in the issue is in English. Ask the user in the language they write in.

## 0. Intake

Read and follow `.agents/shared/intake.md`. Categories: **Description**, **Refinement** / **Bug analysis** / **Plan file** (read it: answers there are input and are not asked again), **Current branch** (the issue covers work already started there), **Issue** (already filed → never create a second one; show it and offer `refine` or the next step).

Classify the issue's **area** and its **shape** independently:
- Every issue gets exactly one area label:
  - Choose `area:app` when the primary outcome changes the end-user app, such as game support, telemetry, dashboards or coaching behavior.
  - Choose `area:factory` when the primary outcome changes issue intake or factory tooling, such as issue forms, skills, agents, scripts or workflow docs.
  - Choose by the primary goal, not by every supporting file a change touches.
- Its shape is **bug** or **change**. The four forms in `.github/ISSUE_TEMPLATE/` combine each area with each shape; blank issues are off. Docs, tech debt and refactors are a **change**; wrong behaviour someone can point at is a **bug**. Challenge the first framing: a named solution is questioned for the problem behind it, and a "bug" whose expectation nobody can source may be a change or works as designed. Unclear → ask it in round 1.

Before questioning, check that it is not already filed:

```powershell
gh issue list --state all --search "<key words>" --json number,title,state,labels
```

A match for the same work → stop, show it, and ask whether to refine that issue. Never create a duplicate.

## 1. Read before asking

A critical question is an informed one. Never ask what the repo, the code, `gh` or the docs already answer.
- Find the area the issue is about: entry points, feed threads, decoders, converters, dashboards, config. For a broad area use the `explore` subagent.
- Write down what the code does **today** for the case the issue describes, with `file:line`. That baseline is what every claim and answer is checked against.
- Grep the siblings: the same field, trigger, rule or pattern in another decoder, converter, feed or dashboard. Each one becomes a scope question later.
- Read `AGENTS.md`, `docs/factory.md`, the ADRs and `docs/live-verification.md` for the size budget, the risk ladder and known pitfalls.
- Read the `.agents/plans/<key>.refinement.md`, `<key>.analysis.md` or `<key>.md` file for this work when it exists.
- Write down your own assumptions and every claim that looks unverified. Those become questions, never issue text.

## 2. Dimensions: interrogate every one

Cover every dimension below for every issue. Each one is **clear** (the user's answer or the code settles it), **assumed** (you filled it in, marked as an assumption) or **open** (nobody answered; it goes into the issue as an open question). Every dimension is mandatory; one the kind makes irrelevant is marked `n/a — <why>` rather than skipped. A missing mandatory dimension stops the draft: keep asking.

| Dimension | Challenge it with | Clear when |
|---|---|---|
| Problem & evidence | What exactly did you see? Which game, version, dashboard, locale and steps? Which exact value or log line? How often? | the observation is concrete enough to find or reproduce |
| Reality check | Bug, change, or works as designed? Has it ever worked, since when does it fail, and according to whom should it behave otherwise? | the user, an analysis or the code says which |
| Value & why now | What does it cost today, who hits it, what does it block, what if never fixed? | someone other than the author can feel the problem |
| Expected behaviour | What must the user see instead, exactly? At zero, empty, a missing source, a disconnected game, an error? | a second person could say pass or fail |
| Acceptance criteria | How do we prove it works, one line per behaviour? Can each be judged without asking? | 3-7 Given/When/Then lines, edge cases included |
| Scope | What is excluded? Which siblings from step 1 are in, out or a follow-up? Is the goal one outcome or an "and"? | every sibling is decided and the tempting extras are named |
| Assumptions | What is taken for granted, and how would we check it? | nothing unverified is presented as a requirement |
| Constraints | Saved config, telemetry offsets, existing games and dashboards, release and update format, performance, permissions? | compatibility is addressed or explicitly not affected |
| Dependencies | Other issues, live-verification entries, an external source, a decision someone else owns? | listed with their owner |
| Size | One behaviour in one crate, no new dependency, no opportunistic refactor, roughly under 400 lines? If not, where is the split along observable behaviour? | the size budget holds, or a split is proposed |
| Risk | Does the scope touch the updater, release/CD, CI, saved window config, SimConnect, a network listener, or dashboard layout? Who lands it — agent or user? | classified low/medium/high per `docs/factory.md`, or deliberately left undecided (no `ready`) |

Critical, in every round:
- Ask **how do you know?** for a claim about current behaviour the code does not confirm. Unverified goes into the issue as `unverified — <what would confirm it>`, never as fact.
- Challenge the framing: what would make this *not* a bug, and is the named thing the problem or someone's favourite solution?
- Challenge scope and size: an "and" in the goal means a split; a sibling nobody decided is an open question or a second issue.
- Challenge testability: a criterion that cannot be judged pass or fail is rewritten, not accepted. "Works correctly" is not a criterion.
- Challenge the risk: what is the smallest diff that would quietly become high risk (updater, saved config, layout)? The diff wins over the label, so classify for the scope as described now.
- Never invent a product decision. Behaviour, priority, scope, size and risk belong to the user: ask. A technical choice the code settles: decide it yourself and mark it `assumed`.

## 3. Ask in rounds

At least two rounds for a new issue — a small issue is not skipped, it just gets short answers. A refinement, analysis or plan file that already answers dimensions (step 0) is not asked again: ask only the gaps, in one round, and say which dimensions the file settled. More rounds while a mandatory dimension is still missing, to a maximum of four. One `question` call per round, at most 4 questions, 2-4 options, the recommended option first with "(Recommended)" and a one-line trade-off per option.

- **Round 1 — problem:** kind (bug or change), problem and evidence, reality check, value and why now.
- **Round 2 — behaviour:** expected behaviour, edge cases and failure paths, acceptance criteria (change), or trigger/observed/expected and reproduction detail (bug).
- **Round 3 — scope & factory:** siblings and exclusions, constraints and compatibility, dependencies, size and split, risk classification and whether it is factory-ready.
- **Round 4 — what is left:** only the dimensions still missing.

After each round, re-score the dimensions. Stop asking when every remaining gap is (a) a product answer the user deliberately leaves open, or (b) something only a measurement or a game session can settle; both go into the issue. An answer the code contradicts → check it and put the mismatch to the user; never file a claim the code denies. An unanswered question is never turned into an assumption. Still missing after round 4 → the gap goes in as an open question, the issue is marked not ready in the draft, and no `ready` label is proposed.

## 4. Draft the issue

Title: one specific sentence in the present tense naming the observable problem or wanted outcome (for example `ETS2 fuel line is red even when the range covers the route`). Not the solution, not "Fix bug".

Body: use the headings of the matching app/factory bug or change form in `.github/ISSUE_TEMPLATE/`; `docs/factory.md` is the shape `analyze-bug` and `refine` read. Only sections that apply, plus **Open questions** after them when any remain.

Bug:

```markdown
### Trigger
<game and version, dashboard, what was done; say when it happens with no game running>

### Observed
<the exact error or log line, the wrong value, or what is missing>

### Expected
<what should happen, and according to whom>

### When it started
<version/release/change where it appeared, or "never worked"; `unverified — ...` when unknown>

### Reproduction
<shortest sequence; a recording or sample datagram when available>
```

Change:

```markdown
### Goal
<one sentence, one observable outcome>

### Why now
<what it costs today or what it blocks>

### In scope
<crate, files or dashboard; every sibling, in scope or explicitly out>

### Out of scope
<tempting but excluded; each is a follow-up or not needed>

### Acceptance criteria
- Given ..., when ..., then ...

### Size budget
- [x] One area — one crate, or documentation and template text only
- [x] No new dependency
- [x] No opportunistic refactor outside the goal
```

For any issue that changes UI, follow `.agents/shared/ui-mockup.md`: ask for
the image before drafting and add `### UI mockup` after **Out of scope**, with
the image embedded from `docs/mockups/`. Without it the issue is not ready.

Show the exact title and body, and the proposed labels, to the user before anything is created.

## 5. Create, only after a yes

Ask once: **Create the issue** (Recommended), **Edit first** (the user says what), **Only show the text**.

On "Create":
1. Write the body to a temporary `.md` file in the OS temp directory.
2. `gh issue create --title "<title>" --body-file <temp file> --label <chosen area label> [--label bug] [--label ready] [--label risk:<level>]`, then delete the temp file. The chosen area label is exactly one of `area:app` and `area:factory`.
3. Show the returned number and URL.

Labels: every issue gets exactly one area label. A bug takes `bug` (as its form sets); existing `bug` and `enhancement` labels, when applicable, remain independent from the area label. Area labels do not replace `ready` or `risk:*`. `ready` and `risk:*` are added only when round 3 settled them — `ready` means the factory may pick it up, so never on an issue with open mandatory questions; a `risk:*` label follows the classification in step 2, and the diff wins over the label when it turns out different. `risk:high` means human-merge PR lane (never auto-merged): eligible PR-lane high-risk classes (dashboard layout/window change, cross-crate feature/addition, not refactor) may be marked `ready` when clear and small enough, but true-dangerous classes (updater, release/CD, CI/branch protection, security-sensitive code/network listeners/install-dir writes, saved window-config shape, SimConnect interop, cross-crate refactor) must not be marked `ready` for unattended pickup. `ready` is not auto-added to `risk:high` dependents by unblock automation; a human re-adds it after re-evaluation. Do not assign or comment, and do not start the work.

Then one line for the next step:
- bug with an unknown cause → `analyze-bug`
- bug with a known cause, or a change → `plan` (through `refine` first when expectations are still unclear)
- ready and small → `ship`

## Output

```
## Issue <#n | draft> — <title>
- Kind: <bug | change>; dimensions: <n clear> / <n assumed> / <n open>
- Evidence: <the observation or outcome the issue rests on, one line>
- Scope: <in / out in one line>
- Size: <fits budget | split proposed>; Risk: <low | medium | high | undecided>
- Labels: <area:app | area:factory> [bug] [ready] [risk:*]
- Open: <n — for whom>
- Created: <url | not created: reason>
```

## Never

- Create an issue without an explicit yes, or create a second issue for work that already has one.
- File a claim about current behaviour that the code contradicts or that nobody observed; mark it `unverified`.
- Fill a product gap with an assumption presented as a requirement. An assumption is marked `assumption — confirm with <who>`.
- Ask a question that `gh`, the code or the docs already answer.
- Add `ready` to an issue with open mandatory questions, or a `risk:*` label nobody classified.
- Create an issue without exactly one area label matching its primary goal.
- Start the work, edit an existing issue, add labels the user did not settle, or write a project file. The only files are the temporary body file and the issue itself.

## Not this skill

- An existing issue that needs sharpening or acceptance criteria → `refine`.
- The cause of a bug → `analyze-bug`.
- The build → `plan`.
- Only thinking out loud, no issue wanted → say so; do not file.
