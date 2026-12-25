#!/usr/bin/env bash
# Daily factory run: drain the ready queue, unattended.
#
# Installed on the Linux host "storthoop" as a user cron job (the schedule
# is host-local crontab config; see docs/factory.md, "The daily run"). Flow:
#
#   1. Prepare the dedicated factory worktree (detached at
#      origin/main, next to the main checkout; see
#      prepare_factory_worktree below), or refuse when another run
#      holds the lock. The checkout this script runs from is never
#      required to be clean or on main: whatever yesterday's
#      interactive session left there must not block an unattended
#      scheduled run.
#   2. Loop, oldest first, until the queue is empty:
#      a. Move the factory worktree to origin/main, then pick the
#         oldest open `ready` issue labelled `risk:low`,
#         `risk:medium` or `risk:high` (PR lane only, never
#         `needs-human`, never one with an open PR already carrying
#         `Fixes #<n>`). No candidate -> the queue is drained, done.
#      b. Run `opencode run --auto` headless with the ship skill for
#         exactly that issue, under unattended overrides (see the
#         prompt below). Each agent invocation ships one issue; this
#         script is the loop around it.
#      c. Merged (issue closed) -> promote its dependents (below),
#         then next issue. Still open (gate reached, PR left open)
#         -> this script -- not the agent -- comments on the issue,
#         removes `ready` and adds `needs-human`, then moves to the
#         next issue. Agent failure, a timeout, or a token/usage
#         limit in the agent output -> hand that issue back the same
#         way, then stop the loop without touching the rest of the
#         queue: a systemic stop must not burn every queued issue
#         into `needs-human`, and a hit token limit means further
#         issues would only fail too. Tomorrow's scheduled run
#         resumes with whatever is queued.
#
#      Dependents: an issue blocked by the one just merged becomes
#      pickable in this same run. The unblock-dependents workflow
#      would promote it asynchronously on the close event, which
#      races the next pick, so on every confirmed close this script
#      promotes synchronously instead (same rule as the workflow:
#      every blocker closed as completed, exactly one `risk:*`
#      label). Chains work: shipping the promoted dependent can
#      unblock the next one. When the queue looks drained but an
#      auto-merge armed in the last ship may still close its issue,
#      the loop waits FACTORY_UNBLOCK_GRACE_SECONDS once and
#      re-checks before declaring the queue drained.
#
# Re-queue a handed-over issue by removing `needs-human` and
# re-adding `ready`. A merged issue is closed by the PR (`Fixes #<n>`)
# and needs nothing.
#
# Usage:
#   scripts/daily-factory.sh [--dry-run] [--issue <n>]
#
#   --dry-run    Report the queue in pick order and the prompt that
#                would run for the first issue; change nothing (no
#                fetch, no worktree creation, no opencode, no label
#                edits). Works whatever state the checkout is in --
#                it is the tool for diagnosing exactly that.
#   --issue <n>  Run that specific open issue instead of picking;
#                exactly that one issue, no loop.
#
# Environment:
#   FACTORY_REPO              Repository checkout to run in
#                             (default: the parent of this script).
#   FACTORY_WORKTREE          Dedicated factory worktree to run the
#                             agent from (default: hsh-factory next
#                             to the main checkout). Detached at
#                             origin/main; do not work in it by hand.
#   FACTORY_TIMEOUT_SECONDS   Hard cap per opencode run (default 10800).
#   FACTORY_MAX_ISSUES        Stop after this many processed issues in
#                             one run (default 0 = no cap: drain the
#                             queue until empty, a token limit, or a
#                             systemic failure).
#   FACTORY_RUN_LOG_FILE      Optional per-invocation copy of daily log
#                             lines, used by the cron wrapper.
#   FACTORY_UNBLOCK_GRACE_SECONDS
#                             One wait of this many seconds before
#                             declaring the queue drained while an
#                             armed auto-merge may still unblock a
#                             dependent (default 120; 0 disables).
#
# Logs: log/factory-daily.log (summary), log/factory-run-<ts>.log (full
# agent output per issue). Exit status: 0 = queue drained / nothing to
# do / clean stops (gate, token limit); 1 = precondition failed, agent
# failed or timed out (loop stopped).

set -uo pipefail

export TZ="${TZ:-Europe/Amsterdam}"
export HOME="${HOME:-/home/joost}"
export PATH="$HOME/.opencode/bin:$HOME/.local/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin"

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO="${FACTORY_REPO:-$(cd -- "$SCRIPT_DIR/.." && pwd)}"
FACTORY_WORKTREE="${FACTORY_WORKTREE:-}"
FACTORY_WT=""
FACTORY_WT_MAIN=""
TIMEOUT="${FACTORY_TIMEOUT_SECONDS:-10800}"
MAX_ISSUES="${FACTORY_MAX_ISSUES:-0}"
UNBLOCK_GRACE_SECONDS="${FACTORY_UNBLOCK_GRACE_SECONDS:-120}"
DRY_RUN=0
ISSUE_OVERRIDE=""

usage() {
    awk 'NR == 1 { next } /^#/{ sub(/^# ?/, ""); print; next } { exit }' "${BASH_SOURCE[0]}"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --dry-run) DRY_RUN=1; shift ;;
        --issue) ISSUE_OVERRIDE="${2:?--issue needs a number}"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
    esac
done

case "$MAX_ISSUES" in
    ''|*[!0-9]*)
        echo "FACTORY_MAX_ISSUES must be a non-negative integer (got '$MAX_ISSUES')" >&2
        exit 2 ;;
esac
case "$UNBLOCK_GRACE_SECONDS" in
    ''|*[!0-9]*)
        echo "FACTORY_UNBLOCK_GRACE_SECONDS must be a non-negative integer (got '$UNBLOCK_GRACE_SECONDS')" >&2
        exit 2 ;;
esac

mkdir -p "$REPO/log" || { echo "cannot create $REPO/log" >&2; exit 1; }
LOG="$REPO/log/factory-daily.log"
INVOCATION_LOG="${FACTORY_RUN_LOG_FILE:-}"

log() {
    local line
    line="[$(date '+%F %T %Z')] $*"
    printf '%s\n' "$line" >>"$LOG"
    if [ -n "$INVOCATION_LOG" ] && [ "$INVOCATION_LOG" != "$LOG" ]; then
        printf '%s\n' "$line" >>"$INVOCATION_LOG"
    fi
}

# Reports are reserved for manual dry runs and a completed run that
# processed work. Routine scheduled-run details stay in the daily log.
report() {
    log "$@"
    printf '[%s] %s\n' "$(date '+%F %T %Z')" "$*"
}

# One run at a time on this host.
exec 9>"$REPO/log/.factory-daily.lock"
if ! flock -n 9; then
    log "Another factory run is active; skipping."
    exit 0
fi

abort() {
    log "ERROR: $*"
    printf 'ERROR: %s\n' "$*" >&2
    exit 1
}

cd "$REPO" || abort "cannot cd to $REPO"
git rev-parse --is-inside-work-tree >/dev/null 2>&1 || abort "$REPO is not a git checkout"

for tool in git gh opencode python3 flock timeout sleep; do
    command -v "$tool" >/dev/null 2>&1 || abort "required tool not on PATH: $tool"
done

# The agent runs from a dedicated factory worktree, detached at
# origin/main and re-moved there before every issue -- never from
# the checkout this script was started in. That checkout doubles as
# the interactive one, so its branch and uncommitted work are
# whatever the last human session left behind; requiring it clean
# and on main made whole cron runs abort on a leftover feature
# branch or untracked downloads (2026-12-14/15). The per-issue
# worktrees the agent creates branch from origin/main either way.
#
# The factory worktree itself is factory-owned: uncommitted changes
# to tracked files there still abort (something went wrong, and
# moving HEAD would destroy them). Untracked files only warn: they
# cannot be lost by moving HEAD, and a collision with a file in the
# incoming commit makes the checkout fail loudly, naming the file.
prepare_factory_worktree() {
    local common_dir main_repo tracked untracked out
    if [ -z "$FACTORY_WT" ]; then
        common_dir="$(git rev-parse --path-format=absolute --git-common-dir)" ||
            abort "cannot locate the main checkout from $REPO"
        main_repo="$(dirname -- "$common_dir")"
        FACTORY_WT_MAIN="$main_repo"
        FACTORY_WT="${FACTORY_WORKTREE:-$(dirname -- "$main_repo")/hsh-factory}"
    fi

    git -C "$FACTORY_WT_MAIN" fetch origin main >/dev/null 2>&1 ||
        abort "git fetch origin main failed"
    git -C "$FACTORY_WT_MAIN" worktree prune

    if ! git -C "$FACTORY_WT_MAIN" worktree list --porcelain |
        grep -qxF "worktree $FACTORY_WT"; then
        [ ! -e "$FACTORY_WT" ] ||
            abort "$FACTORY_WT exists but is not a worktree of $FACTORY_WT_MAIN; move it aside or set FACTORY_WORKTREE"
        out="$(git -C "$FACTORY_WT_MAIN" worktree add --detach "$FACTORY_WT" origin/main 2>&1)" ||
            abort "cannot create the factory worktree at $FACTORY_WT: $out"
        log "Created factory worktree at $FACTORY_WT (detached at origin/main)."
    fi

    tracked="$(git -C "$FACTORY_WT" status --porcelain --untracked-files=no)" ||
        abort "cannot read the status of the factory worktree at $FACTORY_WT"
    [ -z "$tracked" ] ||
        abort "factory worktree $FACTORY_WT has uncommitted changes to tracked files; inspect it there:
$tracked"
    out="$(git -C "$FACTORY_WT" checkout --detach origin/main 2>&1)" ||
        abort "cannot move the factory worktree to origin/main: $out"
    untracked="$(git -C "$FACTORY_WT" status --porcelain --untracked-files=normal |
        grep '^??' || true)"
    if [ -n "$untracked" ]; then
        log "WARNING: untracked files in the factory worktree (ignored by the run):
$untracked"
    fi
    log "Factory worktree at origin/main ($(git -C "$FACTORY_WT" rev-parse --short HEAD))."
}

# A dry run changes nothing, so it must also work on a dirty or
# non-main checkout -- it is the tool for diagnosing exactly that.
if [ "$DRY_RUN" -eq 0 ]; then
    prepare_factory_worktree
fi
gh auth status >/dev/null 2>&1 || abort "gh is not logged in"
REPO_SLUG="$(gh repo view --json nameWithOwner -q .nameWithOwner 2>/dev/null || true)"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# --- Pick the next issue ----------------------------------------------------

refresh_lists() {
    gh issue list --state open --label ready --limit 100 \
        --json number,title,url,createdAt,labels >"$WORK/issues.json" ||
        abort "gh issue list failed"
    gh pr list --state open --limit 100 \
        --json number,title,url,body >"$WORK/prs.json" ||
        abort "gh pr list failed"
}

# Sets PICK to "<number>\t<title>\t<url>" for the next issue, or empty
# when nothing is eligible (or, with --issue, that issue already has
# an open PR carrying `Fixes #<n>`).
pick_issue() {
    refresh_lists
    local PICK_DIAGNOSTICS="$WORK/pick-diagnostics.txt"
    : >"$PICK_DIAGNOSTICS"
    if [ -n "$ISSUE_OVERRIDE" ]; then
        gh issue view "$ISSUE_OVERRIDE" --json number,title,url,state \
            >"$WORK/override.json" 2>/dev/null ||
            abort "issue #$ISSUE_OVERRIDE not found"
        [ "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["state"])' "$WORK/override.json")" = "OPEN" ] ||
            abort "issue #$ISSUE_OVERRIDE is not open"
        PICK="$(python3 - "$WORK/override.json" "$WORK/prs.json" "$PICK_DIAGNOSTICS" <<'PY'
import json, re, sys

issue = json.load(open(sys.argv[1]))
prs = json.load(open(sys.argv[2]))
diagnostics = open(sys.argv[3], "w")
n = issue["number"]
for pr in prs:
    if re.search(rf"fixes\s+#{n}\b", (pr.get("body") or "") + " " + (pr.get("title") or ""), re.I):
        print(f"issue #{n} already has open PR #{pr['number']}", file=diagnostics)
        sys.exit(0)
print(f"{n}\t{issue['title']}\t{issue['url']}")
PY
)"
    else
        PICK="$(python3 - "$WORK/issues.json" "$WORK/prs.json" "$PICK_DIAGNOSTICS" <<'PY'
import json, re, sys

issues = json.load(open(sys.argv[1]))
prs = json.load(open(sys.argv[2]))
diagnostics = open(sys.argv[3], "w")
open_fixes = set()
for pr in prs:
    for m in re.finditer(r"fixes\s+#(\d+)\b", (pr.get("body") or "") + " " + (pr.get("title") or ""), re.I):
        open_fixes.add(int(m.group(1)))

def eligible(issue):
    labels = {label["name"] for label in issue["labels"]}
    if not ({"risk:low", "risk:medium", "risk:high"} & labels):
        return None  # the daily run only takes classified risk:* issues
    if "needs-human" in labels:
        return None  # stopped here before; a human re-queues explicitly
    if issue["number"] in open_fixes:
        return None  # work already in flight on a PR
    return labels

candidates = [i for i in issues if eligible(i)]
for i in issues:
    if i not in candidates:
        print(f"skip #{i['number']} ({', '.join(sorted(l['name'] for l in i['labels'])) or 'no labels'})", file=diagnostics)
candidates.sort(key=lambda i: (i["createdAt"], i["number"]))
if candidates:
    i = candidates[0]
    print(f"{i['number']}\t{i['title']}\t{i['url']}")
PY
)"
    fi
    while IFS= read -r diagnostic; do
        log "$diagnostic"
    done <"$PICK_DIAGNOSTICS"
}

# Dry run only: write every eligible candidate, in pick order, as
# "<number>\t<title>\t<url>" lines to $WORK/queue.tsv.
list_queue() {
    refresh_lists
    python3 - "$WORK/issues.json" "$WORK/prs.json" >"$WORK/queue.tsv" <<'PY'
import json, re, sys

issues = json.load(open(sys.argv[1]))
prs = json.load(open(sys.argv[2]))
open_fixes = set()
for pr in prs:
    for m in re.finditer(r"fixes\s+#(\d+)\b", (pr.get("body") or "") + " " + (pr.get("title") or ""), re.I):
        open_fixes.add(int(m.group(1)))

def eligible(issue):
    labels = {label["name"] for label in issue["labels"]}
    if not ({"risk:low", "risk:medium", "risk:high"} & labels):
        return None  # the daily run only takes classified risk:* issues
    if "needs-human" in labels:
        return None  # stopped here before; a human re-queues explicitly
    if issue["number"] in open_fixes:
        return None  # work already in flight on a PR
    return labels

candidates = [i for i in issues if eligible(i)]
for i in issues:
    if i not in candidates:
        print(f"skip #{i['number']} ({', '.join(sorted(l['name'] for l in i['labels'])) or 'no labels'})", file=sys.stderr)
candidates.sort(key=lambda i: (i["createdAt"], i["number"]))
for i in candidates:
    print(f"{i['number']}\t{i['title']}\t{i['url']}")
PY
}

# --- Prompt -----------------------------------------------------------------

build_prompt() {
    local ISSUE_N="$1" ISSUE_TITLE="$2" ISSUE_URL="$3" PROMPT_FILE="$4"
    cat >"$PROMPT_FILE" <<'EOF'
Scheduled unattended factory run for HaddySimHub on a Linux host. The user
is NOT present.

Rules that override the skills where they conflict:
- Never ask questions and never call the question tool. Everywhere a skill
  says "stop and ask", "ask once" or "offer the next step": STOP the run at
  that gate instead. One narrow exception: when the issue is `risk:high`
  and already `ready`, treat `ready` as pre-approval for the high-risk
  plan gate only (PR lane) and continue; all other gates still stop. Do
  not edit the `ready` or `needs-human` labels; the wrapper script
  records a stop on the issue after you exit.
- Work on exactly this one issue: #__ISSUE_N__ — __ISSUE_TITLE__
  (__ISSUE_URL__). Do not pick a different issue and do not start a second.
  The wrapper script runs further issues in later invocations; this
  invocation is only for this issue.
- Never call web-search or web-fetch tools: headless, they raise an
  input request this run cannot answer and OpenCode cancels the whole
  run (observed on #522, 2026-12-19). Use the code in this checkout,
  the crate sources under ~/.cargo/registry and the repo docs instead.
- Read .opencode/skills/ship/SKILL.md and run `ship` for this issue,
  following the phase skills it chains (analyze-bug when the cause is
  unknown, plan, implement, land), subject to the overrides below.
- Host checks are real: this Linux host has the pinned Rust toolchain, a
  system C toolchain and `pkg-config` (see AGENTS.md, Environment & Setup),
  and the workspace builds and tests on Linux (game acquisition is stubbed
  off Windows; the runtime target is still Windows). Run the local checks the
  skills require: `cargo fmt --all -- --check`, `cargo test --workspace
  --locked`, `cargo build -p simhub-app --locked`, and — when the diff
  touches the dependency files and the tools are installed — cargo-machete,
  cargo deny check and cargo audit. The PR's required Windows CI check
  `Rust tests` still gates the merge: it is the only place the Windows
  code paths compile. Claim only results you actually saw.
- Dashboard-layout eye gate: exception to the stop-at-gate rule above.
  Capture before/after demo screenshots with
  `scripts/capture-dashboard.sh` (after = this worktree, before = the
  merge-base with `origin/main` in a detached worktree, same `--demo`),
  view them, and continue to `land` so the PR exists with the captures
  attached to the PR with `gh --attach`; then stop at that open PR —
  the eye gate happens there. If the host tools are missing, the script
  fails naming them and the PR body says "Not captured: <reason>".
- Land only when the reclassified risk (the diff wins over the label) is
  low or medium AND `gh pr checks <n> --required --watch` is green. (This
  bullet governs the merge/arm step after `land` has created the PR; the
  eye-gate exception above continues to `land` first, then stops at the
  open PR without waiting for CI.)
- High-risk PR lane (eligible `ready` `risk:high` issue): continue through
  plan/implement/local checks, run the dashboard evidence capture when it
  applies, open/update the PR, and STOP at the open PR for human merge.
  Never arm auto-merge, never wait for required CI, never start `watch-pr`,
  and never merge high risk. A red/still-pending required check, a plan
  that splits, open `assumed` decisions, or any change of course: stop
  there (open PR left open when one exists) and report.
- Skip the `learn` skill's applications: no AGENTS.md/skill edits and no
  learn PRs unattended; "nothing to learn" is a sufficient outcome here.
  Do not start `watch-pr` or any interactive loop.
- Never force-push, never merge with `--admin`, never bypass or skip a
  check, never merge a high-risk change or a red/pending required check.

Your final message is the ship report. Its LAST line must be exactly:
FACTORY-OUTCOME: merged|pr-open|stopped|failed — <one-line reason>
EOF
    ISSUE_N="$ISSUE_N" ISSUE_TITLE="$ISSUE_TITLE" ISSUE_URL="$ISSUE_URL" \
        python3 - "$PROMPT_FILE" <<'PY'
import os, sys

path = sys.argv[1]
text = open(path).read()
for token, env in (("__ISSUE_N__", "ISSUE_N"), ("__ISSUE_TITLE__", "ISSUE_TITLE"), ("__ISSUE_URL__", "ISSUE_URL")):
    text = text.replace(token, os.environ[env])
open(path, "w").write(text)
PY
}

# --- Dry run ----------------------------------------------------------------

if [ "$DRY_RUN" -eq 1 ]; then
    PROMPT_FILE="$WORK/prompt.txt"
    if [ -n "$ISSUE_OVERRIDE" ]; then
        pick_issue
        if [ -z "${PICK:-}" ]; then
            report "Dry run: issue #$ISSUE_OVERRIDE already has an open PR; nothing would run."
            exit 0
        fi
        FIRST_N="$(printf '%s' "$PICK" | cut -f1)"
        FIRST_TITLE="$(printf '%s' "$PICK" | cut -f2)"
        FIRST_URL="$(printf '%s' "$PICK" | cut -f3)"
        build_prompt "$FIRST_N" "$FIRST_TITLE" "$FIRST_URL" "$PROMPT_FILE"
        report "Dry run: would run opencode run --auto for #$FIRST_N only (timeout ${TIMEOUT}s per issue). Prompt:"
        sed 's/^/    /' "$PROMPT_FILE" | tee -a "$LOG"
        exit 0
    fi

    list_queue
    if [ ! -s "$WORK/queue.tsv" ]; then
        report "Dry run: no eligible ready low/medium/high issue; nothing would run."
        exit 0
    fi
    report "Dry run: queue in pick order (the run drains it oldest-first until empty, a token limit, a systemic failure, or FACTORY_MAX_ISSUES=${MAX_ISSUES}, timeout ${TIMEOUT}s per issue):"
    awk -F '\t' '{printf "    %d. #%s %s (%s)\n", NR, $1, $2, $3}' "$WORK/queue.tsv" | tee -a "$LOG"
    FIRST_LINE="$(head -n 1 "$WORK/queue.tsv")"
    build_prompt "$(printf '%s' "$FIRST_LINE" | cut -f1)" \
        "$(printf '%s' "$FIRST_LINE" | cut -f2)" \
        "$(printf '%s' "$FIRST_LINE" | cut -f3)" "$PROMPT_FILE"
    report "Dry run: prompt for the first issue:"
    sed 's/^/    /' "$PROMPT_FILE" | tee -a "$LOG"
    exit 0
fi

# --- One issue --------------------------------------------------------------

PROCESSED=0
MERGED=0
HANDED_OVER=0
# Set when the last ship armed an auto-merge whose issue had not
# closed yet: its dependents can only be promoted once GitHub closes
# it, so the drained check waits once (see the loop below).
PENDING_UNBLOCK=0
READINESS_SCAN_ATTEMPTED=0

# Promote the dependents of a just-closed issue, synchronously,
# mirroring .github/workflows/unblock-dependents.yml: a dependent
# becomes `ready` when every blocker is closed as completed and it
# carries exactly one `risk:*` label, and loses `ready` while any
# blocker is still open or not completed. Best effort: failures only
# log a warning -- the workflow promotes on the same close event,
# and tomorrow's run picks up whatever is ready by then.
promote_dependents() {
    local closed_n="$1"
    if [ -z "${REPO_SLUG:-}" ]; then
        log "WARNING: cannot determine the repository slug; skipping dependent promotion for #$closed_n"
        return 0
    fi

    local blocking
    blocking="$(gh api --paginate "repos/${REPO_SLUG}/issues/${closed_n}/dependencies/blocking" \
        --jq '.[].number' 2>/dev/null)" || {
        log "WARNING: could not list dependents of #$closed_n; skipping promotion"
        return 0
    }
    [ -n "$blocking" ] || return 0

    local dep labels risk_count has_ready blockers unblocked state reason
    while IFS= read -r dep; do
        [ -n "$dep" ] || continue
        labels="$(gh api "repos/${REPO_SLUG}/issues/${dep}" \
            --jq '[.labels[].name] | join(" ")' 2>/dev/null)" || {
            log "WARNING: could not read labels of dependent #$dep; skipping promotion"
            continue
        }
        has_ready=false
        case " $labels " in
            *" ready "*) has_ready=true ;;
        esac
        # Word splitting of $labels is intentional, as in the workflow.
        # shellcheck disable=SC2086
        risk_count="$(printf '%s\n' $labels | grep -c '^risk:' || true)"

        blockers="$(gh api --paginate "repos/${REPO_SLUG}/issues/${dep}/dependencies/blocked_by" \
            --jq '.[] | "\(.state) \(.state_reason // "")"' 2>/dev/null)" || {
            log "WARNING: could not read blockers of dependent #$dep; skipping promotion"
            continue
        }
        unblocked=true
        while IFS=' ' read -r state reason; do
            [ -n "${state:-}" ] || continue
            if [ "$state" != "closed" ] || [ "${reason:-}" != "completed" ]; then
                unblocked=false
            fi
        done <<<"$blockers"

        log "Dependent #$dep of #$closed_n: labels=[$labels] risk_count=$risk_count blockers=[$(printf '%s' "$blockers" | tr '\n' ';')] unblocked=$unblocked ready=$has_ready"
        if [ "$unblocked" = "true" ] && [ "$risk_count" -eq 1 ]; then
            if [ "$has_ready" = "false" ]; then
                case " $labels " in
                    *" risk:high "*)
                        log "Dependent #$dep of #$closed_n is unblocked but risk:high; a human must mark it ready when PR-lane eligible (not auto-promoted)."
                        ;;
                    *)
                        if gh issue edit "$dep" --add-label ready >/dev/null 2>&1; then
                            log "Issue #$closed_n closed: dependent #$dep is unblocked and promoted to ready."
                        else
                            log "WARNING: could not promote #$dep to ready"
                        fi
                        ;;
                esac
            fi
        else
            if [ "$has_ready" = "true" ]; then
                if gh issue edit "$dep" --remove-label ready >/dev/null 2>&1; then
                    log "Dependent #$dep of #$closed_n is still blocked; removed ready."
                else
                    log "WARNING: could not remove ready from #$dep"
                fi
            fi
        fi
    done <<<"$blocking"
    return 0
}

# A token/usage limit surfaces in the agent log, not in a structured
# exit code. Match the phrases providers use; a false positive only
# stops today's run early, a miss would burn the queue one by one.
detect_token_limit() {
    sed 's/\x1b\[[0-9;]*m//g' "$1" |
        grep -a -i -E 'usage limit|rate[ _-]?limit|quota (exceeded|reached|exhausted)|insufficient (quota|credits?|balance)|credits? (exhausted|depleted)|too many requests|token.{0,20}(limit|budget|exhaust)' \
            >/dev/null 2>&1
}

# Hand a still-open issue back to the human, deterministically, and
# dequeue it. Uses ISSUE_N, OUTCOME, RUN_RC, RUN_LOG and the optional
# HANDOVER_NOTE. Returns non-zero when the label edit failed: the
# issue would stay `ready` and the next pick would take it again.
handover_issue() {
    log "Issue #$ISSUE_N is still open; handing over to a human."
    gh label view needs-human >/dev/null 2>&1 ||
        gh label create needs-human --color D93F0B \
            --description "Stopped by the daily factory run; needs human action before it can be re-queued" || true

    PR_LINE=""
    PR_URL="$(gh pr list --state open --limit 100 --json number,url,title,body 2>/dev/null |
        ISSUE_N="$ISSUE_N" python3 -c '
import json, re, sys
n = int(__import__("os").environ["ISSUE_N"])
for pr in json.load(sys.stdin):
    if re.search(rf"fixes\s+#{n}\b", (pr.get("body") or "") + " " + (pr.get("title") or ""), re.I):
        print(pr["url"]); break
' 2>/dev/null || true)"
    [ -n "$PR_URL" ] && PR_LINE="An open PR is waiting: $PR_URL"

    COMMENT_FILE="$WORK/comment.md"
    cat >"$COMMENT_FILE" <<EOF
## Daily factory run — needs human

The scheduled factory run ended without merging this issue.

- Outcome: ${OUTCOME#FACTORY-OUTCOME: }
- opencode exit code: $RUN_RC
$( [ -n "${HANDOVER_NOTE:-}" ] && printf -- '- %s\n' "$HANDOVER_NOTE" )
$( [ -n "$PR_LINE" ] && printf -- '- %s\n' "$PR_LINE" )
- Full agent log on the host: \`log/$(basename "$RUN_LOG")\` in the checkout.

\`ready\` was removed and \`needs-human\` added so the run moves to the next issue. To retry this one: remove \`needs-human\`, re-add \`ready\`.
EOF

    gh issue edit "$ISSUE_N" --remove-label ready --add-label needs-human >/dev/null 2>&1 ||
        { log "WARNING: label edit on #$ISSUE_N failed"; return 1; }
    gh issue comment "$ISSUE_N" --body-file "$COMMENT_FILE" >/dev/null 2>&1 ||
        log "WARNING: could not comment on #$ISSUE_N"
    return 0
}

# Ship one issue. Return: 0 = continue with the next issue (merged,
# or handed over at a gate), 1 = stop the loop cleanly (token/usage
# limit), 2 = stop the loop on a failure (agent failed, timed out,
# or the issue could not be dequeued).
run_one_issue() {
    local ISSUE_N="$1" ISSUE_TITLE="$2" ISSUE_URL="$3"
    local PROMPT_FILE="$WORK/prompt.txt"
    build_prompt "$ISSUE_N" "$ISSUE_TITLE" "$ISSUE_URL" "$PROMPT_FILE"

    RUN_LOG="$REPO/log/factory-run-$(date '+%Y%m%d-%H%M%S').log"
    log "Starting opencode run for #$ISSUE_N (timeout ${TIMEOUT}s, log: $RUN_LOG)"
    # OpenCode V2 has no --dir flag on `run`; the working directory
    # selects the project, so cd into the factory worktree instead.
    (cd "$FACTORY_WT" && timeout -k 60s "$TIMEOUT" opencode run --auto "$(cat "$PROMPT_FILE")") \
        >"$RUN_LOG" 2>&1
    RUN_RC=$?
    log "opencode run exited with $RUN_RC"

    TOKEN_HIT=0
    detect_token_limit "$RUN_LOG" && TOKEN_HIT=1

    OUTCOME="$(sed 's/\x1b\[[0-9;]*m//g' "$RUN_LOG" | grep -a '^FACTORY-OUTCOME:' | tail -n 1 || true)"
    [ -n "$OUTCOME" ] || OUTCOME="FACTORY-OUTCOME: failed — no outcome line in the agent output"
    log "Outcome: $OUTCOME"

    STATE="$(gh issue view "$ISSUE_N" --json state -q .state 2>/dev/null || echo UNKNOWN)"
    if [ "$STATE" = "CLOSED" ]; then
        MERGED=$((MERGED + 1))
        log "Issue #$ISSUE_N is closed (merged); moving to the next issue."
        # Issues blocked by this one join the queue in this same run.
        promote_dependents "$ISSUE_N"
        return 0
    fi

    HANDOVER_NOTE=""
    if [ "$TOKEN_HIT" -eq 1 ]; then
        HANDOVER_NOTE="Token/usage limit reached in the agent output; the run stopped without touching the remaining queue. Re-queue this issue when the quota resets."
    fi
    if ! handover_issue; then
        HANDED_OVER=$((HANDED_OVER + 1))
        log "Issue #$ISSUE_N could not be dequeued; stopping the run."
        return 2
    fi
    HANDED_OVER=$((HANDED_OVER + 1))

    if [ "$RUN_RC" -eq 124 ]; then
        log "opencode run for #$ISSUE_N timed out; stopping the run."
        return 2
    fi
    if [ "$RUN_RC" -ne 0 ]; then
        log "Agent failed on #$ISSUE_N with exit $RUN_RC despite outcome: $OUTCOME"
        return 2
    fi
    if [ "$TOKEN_HIT" -eq 1 ]; then
        log "Token/usage limit reached on #$ISSUE_N; stopping the run with the rest of the queue untouched."
        return 1
    fi
    case "$OUTCOME" in
        FACTORY-OUTCOME:\ merged*)
            # Auto-merge is armed but GitHub has not closed the issue
            # yet; its dependents cannot be promoted until it does.
            PENDING_UNBLOCK=1
            return 0 ;;
        FACTORY-OUTCOME:\ pr-open*|FACTORY-OUTCOME:\ stopped*)
            return 0 ;;
        *)
            log "Agent failed on #$ISSUE_N; stopping the run with the rest of the queue untouched."
            return 2 ;;
    esac
}

# --- Drain the queue --------------------------------------------------------

EFFECTIVE_MAX="$MAX_ISSUES"
[ -n "$ISSUE_OVERRIDE" ] && EFFECTIVE_MAX=1

FINAL_RC=0
STOP_REASON="queue drained"
while :; do
    if [ "$EFFECTIVE_MAX" -gt 0 ] && [ "$PROCESSED" -ge "$EFFECTIVE_MAX" ]; then
        STOP_REASON="FACTORY_MAX_ISSUES=$EFFECTIVE_MAX reached"
        log "Reached ${EFFECTIVE_MAX} processed issue(s); stopping ${STOP_REASON}."
        break
    fi

    prepare_factory_worktree

    if [ -z "$ISSUE_OVERRIDE" ] && [ "$READINESS_SCAN_ATTEMPTED" -eq 0 ]; then
        # A failed scan is retried on the next daily run, not before a later pick.
        READINESS_SCAN_ATTEMPTED=1
        "$SCRIPT_DIR/sync-factory-readiness.sh" 2>&1 |
            while IFS= read -r line; do
                [ -n "$line" ] && log "$line"
            done ||
            log "WARNING: readiness scan failed before queue selection"
    fi

    pick_issue
    if [ -z "${PICK:-}" ]; then
        # An auto-merge armed by the last ship may not have closed
        # its issue yet; GitHub then promotes dependents by workflow
        # (this script cannot, the blocker is not closed) moments
        # later. Wait once, then re-check, instead of exiting just
        # before an unblocked issue becomes pickable.
        if [ -z "$ISSUE_OVERRIDE" ] && [ "$PENDING_UNBLOCK" -eq 1 ] && [ "$UNBLOCK_GRACE_SECONDS" -gt 0 ]; then
            PENDING_UNBLOCK=0
            log "Queue looks drained, but an armed auto-merge may still unblock a dependent; waiting ${UNBLOCK_GRACE_SECONDS}s and re-checking."
            sleep "$UNBLOCK_GRACE_SECONDS"
            continue
        fi
        if [ -n "$ISSUE_OVERRIDE" ]; then
            STOP_REASON="issue #$ISSUE_OVERRIDE already has an open PR"
            log "Nothing to do: ${STOP_REASON}."
        else
            log "No eligible ready issue left; queue drained."
        fi
        break
    fi

    ISSUE_N="$(printf '%s' "$PICK" | cut -f1)"
    ISSUE_TITLE="$(printf '%s' "$PICK" | cut -f2)"
    ISSUE_URL="$(printf '%s' "$PICK" | cut -f3)"
    log "Picked issue #$ISSUE_N: $ISSUE_TITLE ($ISSUE_URL)"

    run_one_issue "$ISSUE_N" "$ISSUE_TITLE" "$ISSUE_URL"
    RUN_ONE_RC=$?
    PROCESSED=$((PROCESSED + 1))

    case "$RUN_ONE_RC" in
        0) continue ;;
        1) STOP_REASON="token/usage limit"; break ;;
        2)
            STOP_REASON="agent failure or timeout"
            FINAL_RC=1
            printf 'ERROR: Daily factory run stopped after issue #%s: %s.\n' "$ISSUE_N" "$STOP_REASON" >&2
            break ;;
        *)
            STOP_REASON="unexpected run result $RUN_ONE_RC"
            FINAL_RC=1
            printf 'ERROR: Daily factory run stopped after issue #%s: %s.\n' "$ISSUE_N" "$STOP_REASON" >&2
            break ;;
    esac
done

SUMMARY="Daily factory run finished: processed=$PROCESSED merged=$MERGED handed_over=$HANDED_OVER (${STOP_REASON})."
if [ "$PROCESSED" -gt 0 ]; then
    report "$SUMMARY"
else
    log "$SUMMARY"
fi
exit "$FINAL_RC"
