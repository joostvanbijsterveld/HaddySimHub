# The dark factory: issue in, merged change out

HaddySimHub is worked as a small, issue-driven factory. A GitHub issue is the
unit of work; the agent carries it from intake to `main` without a human in the
loop when the risk is low or medium. A pull request is a technical step on that
route — the place where the required check runs and the change is linked to its
issue — not a review artefact. It exists for minutes.

## The issue is the unit

- Every change starts from an issue in this repository. An issue the factory may
  pick up carries `ready`; `risk:low`, `risk:medium` or `risk:high` says who
  lands it.
- The issue says what changes and how you know it worked. Comments carry the
  decisions; the issue is the whole record.
- The change closes it: `Fixes #<n>` in the PR body closes the issue when the PR
  merges; the squash commit on `main` says what changed.
- No issue yet? Create one first (`gh issue create`), then ship it. A one-line
  typo fix still gets one.

## Small by rule

One issue is one behaviour in one place. A plan that needs more than one crate,
more than roughly 400 changed lines, a new dependency or an opportunistic
refactor is split into issues before implementation starts. `plan` states the
size, and `ship` stops when it exceeds the budget. A change that cannot be
described in one sentence is usually two issues.

## The issue shape

Four templates in `.github/ISSUE_TEMPLATE/` produce the shape the skills read;
blank issues are off. Choose the app or factory form to match the issue's primary
goal, then choose bug or change for its issue shape:

- **App bug** — Trigger (game and version, dashboard, what was done), Observed
  (the exact message, log line or value), Expected and according to whom, When it
  started, Reproduction.
- **Factory bug** — Trigger (which skill, workflow, script or issue form ran),
  Observed, Expected and according to which workflow rule, When it started,
  Reproduction.
- **App change** and **Factory change** — Goal (one sentence, one observable
  outcome), Why now, In scope and Out of scope (with every sibling named),
  Acceptance criteria (3-7 in Given / When / Then), and the size budget.

Every issue carries exactly one area label:

- `area:app` — end-user HaddySimHub application work, including games, telemetry,
  dashboards and coaching.
- `area:factory` — factory automation and workflow work, including scripts,
  agents, skills, issue forms and factory documentation.

Choose the area from the issue's primary goal, not from whether it is a bug or a
change. The area label is independent of `bug`, `enhancement`, `risk:*` and
`ready`. Bug forms add `bug`; every form adds its matching area label, and forms
do not set `ready` or `risk:*`.

`gh issue create` bypasses the forms, so the `create-issue` skill chooses exactly
one area label and uses the same headings. `analyze-bug` reads Trigger / Observed
/ Expected, and `refine` takes Goal, scope and acceptance criteria as its input.

The forms set no `ready` or `risk:*` label. Before the first normal queue
selection in each daily run, the factory adds `ready` to open low- and
medium-risk issues with exactly one recognized risk label, completed blockers
(or no blockers), and neither `needs-human` nor an open PR carrying
case-insensitive `Fixes #<n>`. The scan only adds labels; it does not remove
existing `ready` labels, and it does not run for `--dry-run` or `--issue`. The
risk follows the diff.

## Risk decides who lands it

The diff wins over the label: a `risk:low` issue that ends up touching the
updater is high. `ship` classifies the risk at intake and `land` checks it
against the final diff.

| Risk | Examples | Who merges |
| --- | --- | --- |
| low | documentation, `AGENTS.md`, `.opencode/` and `.agents/` text, tests only, dashboard label or format text, one decoder field with its unit test, patch dependency updates | the agent, when the required check is green |
| medium | a new game reader, feed or converter, a new dashboard **value** crossing crates with a converter test, a dashboard **layout** or window change whose issue fixes the UI in a mockup and whose PR matches it, a new dependency (minor), a small refactor inside one crate | the agent, when the required check is green and the internal review left nothing blocking |
| high | the self-updater, release and CD workflows, branch protection and CI, security-sensitive code (network listeners, install-dir writes), the saved window-config shape, SimConnect interop, a dashboard **layout** or window change without a mockup fixed in the issue or whose PR deviates from it, a cross-crate feature or refactor | you, after reading the PR |

A UI change fixes the intended UI in its issue before planning: a mockup or
wireframe with the layout, visual tokens and controls, preferably as an image
(see `.agents/shared/ui-mockup.md`).
At intake a change with that mockup is `risk:medium` and eligible for `ready`;
`land` compares the delivered UI with the mockup. A close match stays medium and
the agent arms auto-merge. A deviation makes the final diff high and stops for
your review; without a fixed mockup the change is high from the start and
follows the high-risk PR lane below.

Two landing lanes:

- **Low/medium (auto-merge lane):** the agent may arm auto-merge; GitHub squash-merges when `Rust tests` is green.
- **High (human-merge lane):** the agent never auto-merges. It opens/updates the PR and stops there for human review and merge.

The unattended factory may pick a `ready` high-risk issue only in the PR lane, and only when the issue is eligible: a dashboard layout/window change, or a cross-crate feature/addition (not a refactor). These classes must not be marked `ready` for unattended pickup: the self-updater, release/CD workflows, CI/branch protection, security-sensitive code (network listeners, install-dir writes), the saved window-config shape, SimConnect interop, or a cross-crate refactor. `ready` on an eligible high-risk issue is pre-approval for unattended PR creation (not merge); the diff still wins over the label. Dependency-unblock automation does not auto-add `ready` to `risk:high` issues; a human marks them ready.

A high-risk change also stops for your plan review before implementation starts,
unless the user already approved that plan in this session or the unattended factory run is handling a `ready` high-risk issue in the PR lane.

## The fast lane

`ship <issue>`:

1. read the issue, classify the risk and the size;
2. analyse (a bug whose cause is unknown), plan, implement, and run the internal
   review passes;
3. run the checks locally: `cargo fmt --all -- --check`,
   `cargo test --workspace --locked`, `cargo build -p simhub-app --locked`, and
   `cargo machete`, `cargo deny check`, `cargo audit` when the dependency files
   change;
4. open the PR with `Fixes #<n>`, in the shape of
   `.github/pull_request_template.md` (Issue, Risk, What and why, Verified,
   Screenshots, Notes);
5. arm auto-merge with `gh pr merge --squash --auto`; GitHub squash-merges when
   `Rust tests` is green. The session reports and ends; the next run verifies the
   merge and the issue close.

Steps 4 and 5 are the `land` skill. `Rust quality` and `Coverage` run alongside;
they do not block the merge. The agent does not wait for CI inside the session.

## The daily run

After the helper is merged and deployed, the Linux host's local
`~/.local/bin/haddysimhub-factory-daily` shim starts the tracked
`scripts/factory-cron-wrapper.sh`, which runs `scripts/daily-factory.sh`.
The shim and its checkout are host-local; merging repository changes does
not update them automatically.
The daily script drains the queue - it carries issues through `ship` one at
a time (each agent invocation still ships exactly one issue)
until no eligible issue remains, a token/usage limit stops it, or a failure
looks systemic. There is no per-day count: the token budget is the limit,
not the calendar. `FACTORY_MAX_ISSUES` caps a run when needed (default: no
cap). It picks deterministically - the oldest open `ready` issue with
`risk:low`, `risk:medium` or `risk:high` (PR lane only), never `needs-human`,
never one with an open PR already carrying `Fixes #<n>` - and does nothing
when the queue is empty. A lockfile allows one run at a time, and each agent
run is capped at three hours. The agent never runs from the checkout the
script was started in: before every issue the script moves a dedicated
factory worktree - `hsh-factory` next to the main checkout, detached at
`origin/main` (`FACTORY_WORKTREE` overrides the path) - to `origin/main`
and runs the agent there, so the branch or uncommitted work an interactive
session left in the main checkout cannot block a scheduled run. Do not work
in the factory worktree by hand; uncommitted changes to tracked files
there abort the run. Untracked files anywhere only warn.
Scheduled runs that process no issue (including a lock-contention skip) stay
silent to cron; routine details remain in `log/factory-daily.log`. A run that
processes work emits one final summary, and fatal errors remain on stderr.
Manual `--dry-run` output remains visible. The daily script writes fatal errors
to stderr; the wrapper captures both streams and replays its captured output to
cron stdout.

The wrapper sends no startup push and no push for an empty queue, an issue
override with nothing to do, or a lock-contention skip. It keeps the existing
final push for merged work, handovers and failures. Dry runs remain visible
but do not send pushes. The private ntfy topic stays in the host-local shim,
not in the repository. The wrapper makes these notification decisions
independently of script stdout, so silencing the daily script alone does not
silence the pushes. It gives each run a temporary log file for its own
daily log lines, while the daily script keeps the shared operational log. This
prevents concurrent lock skips from being mistaken for another run's outcome.

An issue blocked by the one just merged joins the same run: the script
promotes dependents synchronously on every confirmed close — every blocker
closed as completed and exactly one `risk:*` label, the same rule as the
`unblock-dependents` workflow, which would otherwise promote them
asynchronously and race the next pick. Chains drain too: shipping the
promoted dependent can unblock the next one. When the queue looks drained
but an auto-merge armed by the last ship has not closed its issue yet (so
GitHub's workflow promotion is the only path), the run waits once
(`FACTORY_UNBLOCK_GRACE_SECONDS`, default 120) and re-checks before exiting.

The prompt carries the unattended overrides, because a cron job cannot
answer a gate: no questions are asked — a gate stops the run instead;
`learn` applications and `watch-pr` loops do not run unattended. The host
has the pinned Rust toolchain plus a system C toolchain and `pkg-config`
(see `AGENTS.md`, Environment & Setup), and the workspace builds and tests
on Linux (game acquisition is stubbed off Windows; the runtime target is
still Windows), so the run executes the usual local checks — and the required
Windows CI check `Rust tests` on the PR still gates the merge, as the only
place the Windows code paths compile. A dashboard-layout change that reaches
the dashboard check (which classifies from the implemented diff - a label
says `risk:medium`, the diff makes it high - or via `land`'s standalone
fallback) also gets before/after demo screenshots, captured unattended by
`scripts/capture-dashboard.sh` on its own Xvfb display (1680x1050, Linux
fonts) and attached to the PR with `gh --attach`; they
inform the human eye gate at the open PR, they do not replace it. For a
`risk:high` PR-lane run the factory runs local checks, captures the
evidence, opens/updates the PR, and stops there for human review and merge;
it does not wait for required CI and it does not arm auto-merge.

When a ship ends with the issue still open — a gate, an open PR at high
risk, a failure, a timeout — the script, not the agent, comments on the
issue and takes it out of the queue: `ready` removed, `needs-human` added
(the script creates that label on first use). After a gate the run moves
to the next issue; after a failure, a timeout or a detected token/usage
limit it stops instead, leaving the rest of the queue untouched for the
next scheduled run — one bad or unaffordable day must not burn every
queued issue into `needs-human`. To retry a handed-over issue: remove
`needs-human`, re-add `ready`. An issue the run merged is closed by
`Fixes #<n>` and needs nothing.

Manual runs: `scripts/daily-factory.sh --dry-run` reports the queue in pick
order and the prompt for the first issue without changing anything — no
fetch, no worktree creation, and it works whatever state the checkout is
in, which makes it the tool for diagnosing a checkout the run refuses;
`--issue <n>` runs a specific open issue once, without looping.
Logs land in `log/factory-daily.log` and `log/factory-run-<timestamp>.log`
on the host. The installed entry (the shell opens the redirect before the
shim runs, so `log/` must exist on the host) is — the schedule fields are
host-local crontab config and are not tracked here:

```
TZ=Europe/Amsterdam HOME=/home/joost PATH=/home/joost/.opencode/bin:/home/joost/.local/bin:/usr/local/bin:/usr/bin:/bin /home/joost/.local/bin/haddysimhub-factory-daily 2>>/home/joost/HaddySimHub/log/factory-cron.err # haddysimhub-factory
```

## Always stops for you

- a high-risk change, at the plan and at the PR;
- a red check that is not a known transient — one re-run is allowed, then it is
  yours;
- a plan that exceeds the size budget or splits into several issues;
- a dashboard layout only an eye can judge;
- a product decision, an accepted risk or a change of course;
- anything else a skill would otherwise ask.

Everything else runs to `main` unattended. If the agent has to ask, the change
was not small or not low risk enough: split it instead of waiting.

## Rules that do not bend

- Never force-push `main`, never bypass branch protection, never disable or skip
  a check, never merge with `--admin`.
- Never merge with a red or pending required check.
- Never merge a high-risk change without an explicit yes.
- One issue, one PR, one squash commit on `main`.
