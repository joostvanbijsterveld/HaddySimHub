#!/usr/bin/env bash
# Daily factory run: ship one ready issue per day, unattended.
#
# Installed on the Linux host "storthoop" as a user cron job at 07:00
# Europe/Amsterdam (see docs/factory.md, "The daily run"). Flow:
#
#   1. Refuse to run on a dirty tree, a non-main checkout, or when another
#      run holds the lock; fast-forward main first.
#   2. Pick the oldest open `ready` issue labelled `risk:low` or
#      `risk:medium` (never `risk:high`, never `needs-human`, never one with
#      an open PR already carrying `Fixes #<n>`). No candidate -> done.
#   3. Run `opencode run --auto` headless with the ship skill for exactly
#      that issue, under unattended overrides (see the prompt below).
#   4. If the issue is still open afterwards (gate reached, PR left open,
#      failure, timeout), this script -- not the agent -- comments on the
#      issue, removes `ready` and adds the `needs-human` label, so the next
#      day moves on to the next issue. Re-queue an issue by removing
#      `needs-human` and re-adding `ready`. A merged issue is closed by the
#      PR (`Fixes #<n>`) and needs nothing.
#
# Usage:
#   scripts/daily-factory.sh [--dry-run] [--issue <n>]
#
#   --dry-run    Report the pick and the prompt that would run; change
#                nothing (no fetch/ff, no opencode, no label edits).
#   --issue <n>  Run that specific open issue instead of picking one.
#
# Environment:
#   FACTORY_REPO              Repository checkout to run in
#                             (default: the parent of this script).
#   FACTORY_TIMEOUT_SECONDS   Hard cap for the opencode run (default 10800).
#
# Logs: log/factory-daily.log (summary), log/factory-run-<ts>.log (full
# agent output for the run). Exit status: 0 = merged / nothing to do /
# clean stop at a gate; 1 = precondition failed, agent failed or timed out.

set -uo pipefail

export TZ="${TZ:-Europe/Amsterdam}"
export HOME="${HOME:-/home/joost}"
export PATH="$HOME/.opencode/bin:$HOME/.local/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin"

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO="${FACTORY_REPO:-$(cd -- "$SCRIPT_DIR/.." && pwd)}"
TIMEOUT="${FACTORY_TIMEOUT_SECONDS:-10800}"
DRY_RUN=0
ISSUE_OVERRIDE=""

usage() {
    sed -n '2,35p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --dry-run) DRY_RUN=1; shift ;;
        --issue) ISSUE_OVERRIDE="${2:?--issue needs a number}"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
    esac
done

mkdir -p "$REPO/log" || { echo "cannot create $REPO/log" >&2; exit 1; }
LOG="$REPO/log/factory-daily.log"

log() {
    printf '[%s] %s\n' "$(date '+%F %T %Z')" "$*" | tee -a "$LOG"
}

# One run at a time on this host.
exec 9>"$REPO/log/.factory-daily.lock"
if ! flock -n 9; then
    log "Another factory run is active; skipping."
    exit 0
fi

abort() {
    log "ERROR: $*"
    exit 1
}

cd "$REPO" || abort "cannot cd to $REPO"
git rev-parse --is-inside-work-tree >/dev/null 2>&1 || abort "$REPO is not a git checkout"

for tool in git gh opencode python3 flock timeout; do
    command -v "$tool" >/dev/null 2>&1 || abort "required tool not on PATH: $tool"
done

[ "$(git branch --show-current)" = "main" ] ||
    abort "checkout is not on main ($(git branch --show-current)); a human needs to sort the checkout first"
[ -z "$(git status --porcelain)" ] ||
    abort "working tree is dirty; refusing to run next to uncommitted work"
gh auth status >/dev/null 2>&1 || abort "gh is not logged in"

if [ "$DRY_RUN" -eq 0 ]; then
    git fetch origin main >/dev/null 2>&1 || abort "git fetch origin main failed"
    git merge --ff-only origin/main >/dev/null 2>&1 ||
        abort "main cannot be fast-forwarded to origin/main; a human needs to look"
    log "main is up to date with origin/main ($(git rev-parse --short HEAD))"
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# --- Pick the issue ---------------------------------------------------------

gh issue list --state open --label ready --limit 100 \
    --json number,title,url,createdAt,labels >"$WORK/issues.json" ||
    abort "gh issue list failed"
gh pr list --state open --limit 100 \
    --json number,title,url,body >"$WORK/prs.json" ||
    abort "gh pr list failed"

if [ -n "$ISSUE_OVERRIDE" ]; then
    gh issue view "$ISSUE_OVERRIDE" --json number,title,url,state \
        >"$WORK/override.json" 2>/dev/null ||
        abort "issue #$ISSUE_OVERRIDE not found"
    [ "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["state"])' "$WORK/override.json")" = "OPEN" ] ||
        abort "issue #$ISSUE_OVERRIDE is not open"
    PICK="$(python3 - "$WORK/override.json" "$WORK/prs.json" <<'PY'
import json, re, sys

issue = json.load(open(sys.argv[1]))
prs = json.load(open(sys.argv[2]))
n = issue["number"]
for pr in prs:
    if re.search(rf"fixes\s+#{n}\b", (pr.get("body") or "") + " " + (pr.get("title") or ""), re.I):
        print(f"issue #{n} already has open PR #{pr['number']}", file=sys.stderr)
        sys.exit(0)
print(f"{n}\t{issue['title']}\t{issue['url']}")
PY
)"
else
    PICK="$(python3 - "$WORK/issues.json" "$WORK/prs.json" <<'PY'
import json, re, sys

issues = json.load(open(sys.argv[1]))
prs = json.load(open(sys.argv[2]))
open_fixes = set()
for pr in prs:
    for m in re.finditer(r"fixes\s+#(\d+)\b", (pr.get("body") or "") + " " + (pr.get("title") or ""), re.I):
        open_fixes.add(int(m.group(1)))

def eligible(issue):
    labels = {label["name"] for label in issue["labels"]}
    if "risk:high" in labels:
        return None  # high risk always stops for a human first
    if not ({"risk:low", "risk:medium"} & labels):
        return None  # the daily run only takes classified low/medium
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
if candidates:
    i = candidates[0]
    print(f"{i['number']}\t{i['title']}\t{i['url']}")
PY
)"
fi

if [ -z "${PICK:-}" ]; then
    log "No eligible ready low/medium issue today; nothing to do."
    exit 0
fi

ISSUE_N="$(printf '%s' "$PICK" | cut -f1)"
ISSUE_TITLE="$(printf '%s' "$PICK" | cut -f2)"
ISSUE_URL="$(printf '%s' "$PICK" | cut -f3)"
log "Picked issue #$ISSUE_N: $ISSUE_TITLE ($ISSUE_URL)"

# --- Prompt -----------------------------------------------------------------

PROMPT_FILE="$WORK/prompt.txt"
cat >"$PROMPT_FILE" <<'EOF'
Scheduled unattended factory run for HaddySimHub on a Linux host. The user
is NOT present.

Rules that override the skills where they conflict:
- Never ask questions and never call the question tool. Everywhere a skill
  says "stop and ask", "ask once" or "offer the next step": STOP the run at
  that gate instead. Do not edit the `ready` or `needs-human` labels; the
  wrapper script records a stop on the issue after you exit.
- Work on exactly this one issue: #__ISSUE_N__ — __ISSUE_TITLE__
  (__ISSUE_URL__). Do not pick a different issue and do not start a second.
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
- Land only when the reclassified risk (the diff wins over the label) is
  low or medium AND `gh pr checks <n> --required --watch` is green. High
  risk, a red or still-pending required check, a plan that splits, open
  `assumed` decisions, a dashboard-layout eye gate, or any change of
  course: stop there (open PR left open when one exists) and report.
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

if [ "$DRY_RUN" -eq 1 ]; then
    log "Dry run: would run opencode run --auto for #$ISSUE_N (timeout ${TIMEOUT}s). Prompt:"
    sed 's/^/    /' "$PROMPT_FILE" | tee -a "$LOG"
    exit 0
fi

# --- Run --------------------------------------------------------------------

RUN_LOG="$REPO/log/factory-run-$(date '+%Y%m%d-%H%M%S').log"
log "Starting opencode run for #$ISSUE_N (timeout ${TIMEOUT}s, log: $RUN_LOG)"
timeout -k 60s "$TIMEOUT" opencode run --auto --dir "$REPO" "$(cat "$PROMPT_FILE")" \
    >"$RUN_LOG" 2>&1
RUN_RC=$?
log "opencode run exited with $RUN_RC"

OUTCOME="$(sed 's/\x1b\[[0-9;]*m//g' "$RUN_LOG" | grep -a '^FACTORY-OUTCOME:' | tail -n 1 || true)"
[ -n "$OUTCOME" ] || OUTCOME="FACTORY-OUTCOME: failed — no outcome line in the agent output"
log "Outcome: $OUTCOME"

# --- Post-run ---------------------------------------------------------------

STATE="$(gh issue view "$ISSUE_N" --json state -q .state 2>/dev/null || echo UNKNOWN)"
if [ "$STATE" = "CLOSED" ]; then
    log "Issue #$ISSUE_N is closed (merged); daily queue moves on tomorrow."
    exit 0
fi

# Still open: hand over to the human, deterministically, and dequeue.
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
$( [ -n "$PR_LINE" ] && printf -- '- %s\n' "$PR_LINE" )
- Full agent log on the host: \`log/$(basename "$RUN_LOG")\` in the checkout.

\`ready\` was removed and \`needs-human\` added so tomorrow's run moves to the next issue. To retry this one: remove \`needs-human\`, re-add \`ready\`.
EOF

gh issue edit "$ISSUE_N" --remove-label ready --add-label needs-human >/dev/null 2>&1 ||
    log "WARNING: label edit on #$ISSUE_N failed"
gh issue comment "$ISSUE_N" --body-file "$COMMENT_FILE" >/dev/null 2>&1 ||
    log "WARNING: could not comment on #$ISSUE_N"

case "$OUTCOME" in
    FACTORY-OUTCOME:\ merged*|FACTORY-OUTCOME:\ pr-open*|FACTORY-OUTCOME:\ stopped*)
        exit 0 ;;
    *)
        exit 1 ;;
esac
