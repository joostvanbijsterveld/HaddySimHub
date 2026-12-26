# Intake: what the work is about

Shared by the skills that start from a task rather than from code (`plan`, `refine`,
`implement`, `land`, `analyze-bug`, `ship`, `pr-review`,
`create-issue`).
Resolve what the work is about before doing anything else, and ask only for what
neither the repository nor `gh` can answer.

## Where issues live

GitHub issues in `joostvanbijsterveld/HaddySimHub`. There is no second tracker and no
project board; the issue number, title, body, labels and comments are the whole
record.

```powershell
gh issue view <n> --json number,title,body,state,labels,comments
```

Read the comments too: acceptance criteria and decisions are often discussed
there rather than in the body.

An issue written from the templates in `.github/ISSUE_TEMPLATE/` carries
`Goal`, `In scope`, `Out of scope` and `Acceptance criteria` (a change) or
`Trigger`, `Observed` and `Expected` (a bug). Treat those sections as the issue's
goal and criteria. `gh issue create` bypasses the templates, so an issue created
from here uses the same headings; the shape is described in `docs/factory.md`.

Issues are created in this repository itself, not in an external tracker. When
the work has no issue and one would help traceability (a plan, a PR or a bug
analysis needs a key), create it here with `gh issue create --title … --body …`
and use the returned number. Ask before creating unless the skill is already
running with the user's go-ahead for this work, reuse an existing issue for the
same work, and never create a second issue for it.

Creating an issue, whether the user asks for one or another skill needs one for
traceability, follows the `create-issue` skill: it interrogates critically over
several rounds before anything is filed, uses the template shape from
`docs/factory.md`, and reads a refinement, analysis or plan file that already
exists so answered questions are not asked again. When the issue is created only
for traceability inside a skill the user already gave the go-ahead for, that
go-ahead is the yes step 5 of `create-issue` asks for.

Every new issue also carries exactly one area label: `area:app` for end-user app
and game-integration work, or `area:factory` for factory automation and workflow
work. This is separate from bug/change, risk and readiness labels; choose by the
issue's primary goal. Definitions and examples are in `docs/factory.md`.

## Ready and risk

An issue the factory may pick up carries `ready`. `risk:low`, `risk:medium` and
`risk:high` say who lands the change; the ladder and the landing rules are in
`docs/factory.md`, and the diff wins over the label when it turns out different.
Low/medium may auto-merge when the required check is green; `risk:high` is a
human-merge PR lane (never auto-merged). Unattended factory pickup of a
`risk:high` issue requires `ready` as explicit pre-approval and is limited to
eligible PR-lane classes (dashboard layout/window change, or cross-crate
feature/addition, not refactor); true-dangerous classes must never be marked
`ready` for unattended pickup and unblock automation does not auto-add `ready`
to `risk:high` issues. `ship` and `land` need an issue: it is what the squash
commit closes with `Fixes #<n>`.

## Recognizing an issue key

- `#<n>`, an issue URL, or a bare number that is clearly an issue.
- A branch name: `feat/coach-acc-feed` carries no number, so the key is the
  branch slug. Do not invent a number.
- A PR or commit subject ending in `(#<n>)`, or a body with `Fixes #<n>`.
- An unambiguous key is used without asking.

## Categories

Pick one and say which at the top of the report: `Issue: #<n> <title>` or
`Issue: none (<why>)`.

- **Issue** — a GitHub issue was named or found. Fetch it as above.
- **Bug analysis** — `.agents/plans/<key>.analysis.md` exists, or `analyze-bug`
  ran in this session: read the analysis as input.
- **Refinement** — `.agents/plans/<key>.refinement.md` exists: its acceptance
  criteria and answered questions are input; open questions block the plan.
- **Description** — the user described the work without a ticket. Use their text
  and ask only for what the work genuinely needs. A skill that lands the change
  creates the issue from it first.
- **Current branch** — continue work already started here: read
  `git log <default-branch>..HEAD` and `git diff <default-branch>...HEAD`.
- **None** — no issue and no description. Only allowed where the skill says so;
  never for `ship` or `land`, which need an issue to close.

## Asking

One round, at most one question per unknown, recommended category first. Never
ask what `gh` can show (issue state, an existing PR, the branch) and never ask
for a key the branch or PR already contains.

## Plan files

Analysis, refinement and plan files live in `.agents/plans/` at the root of the
main repository — the parent of `git rev-parse --path-format=absolute
--git-common-dir`, so the same directory in every worktree. The directory is
git-ignored; nothing there is committed.
