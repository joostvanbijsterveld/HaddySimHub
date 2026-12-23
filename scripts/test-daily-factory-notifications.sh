#!/usr/bin/env bash
# Regression tests for cron-facing output from daily-factory.sh.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$ROOT/scripts/daily-factory.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
FAILURES=0

pass() { printf 'PASS: %s\n' "$1"; }
fail() { printf 'FAIL: %s\n' "$1" >&2; FAILURES=$((FAILURES + 1)); }

setup_case() {
    local name="$1" scenario="$2"
    CASE_DIR="$TMP/$name"
    HOME="$CASE_DIR/home"
    FACTORY_REPO="$CASE_DIR/repo"
    FACTORY_WORKTREE="$CASE_DIR/worktree"
    FACTORY_SCENARIO="$scenario"
    GH_STATE="$CASE_DIR/gh-state"
    OUT="$CASE_DIR/stdout"
    ERR="$CASE_DIR/stderr"
    mkdir -p "$HOME/.local/bin" "$FACTORY_REPO/log" "$FACTORY_WORKTREE"

    cat >"$HOME/.local/bin/git" <<'SH'
#!/usr/bin/env bash
case "$*" in
    *"rev-parse --is-inside-work-tree"*) printf 'true\n' ;;
    *"rev-parse --path-format=absolute --git-common-dir"*) printf '%s/.git\n' "$FACTORY_REPO" ;;
    *"worktree list --porcelain"*) printf 'worktree %s\n' "$FACTORY_WORKTREE" ;;
    *"rev-parse --short HEAD"*) printf 'abc123\n' ;;
    *) exit 0 ;;
esac
SH
    cat >"$HOME/.local/bin/gh" <<'SH'
#!/usr/bin/env bash
case "$*" in
    "auth status")
        [ "$FACTORY_SCENARIO" != "auth-failure" ] ;;
    "repo view --json nameWithOwner -q .nameWithOwner")
        printf 'joostvanbijsterveld/HaddySimHub\n' ;;
    "issue list "*)
        if { [ "$FACTORY_SCENARIO" = "processed" ] || [ "$FACTORY_SCENARIO" = "agent-failure" ]; } &&
            [ ! -e "$GH_STATE" ]; then
            touch "$GH_STATE"
            printf '[{"number":1,"title":"Test issue","url":"https://example.test/1","createdAt":"2026-01-01T00:00:00Z","labels":[{"name":"ready"},{"name":"risk:low"}]}]\n'
        else
            printf '[]\n'
        fi ;;
    "pr list "*)
        printf '[]\n' ;;
    "issue view "*)
        if [ "$FACTORY_SCENARIO" = "agent-failure" ]; then
            printf 'OPEN\n'
        else
            printf 'CLOSED\n'
        fi ;;
    "api "*)
        printf '[]\n' ;;
    *)
        exit 0 ;;
esac
SH
cat >"$HOME/.local/bin/opencode" <<'SH'
#!/usr/bin/env bash
if [ "$FACTORY_SCENARIO" = "agent-failure" ]; then
    printf 'FACTORY-OUTCOME: failed — test failure\n'
    exit 1
fi
printf 'FACTORY-OUTCOME: merged — test run\n'
SH
    chmod +x "$HOME/.local/bin/git" "$HOME/.local/bin/gh" "$HOME/.local/bin/opencode"
    export HOME FACTORY_REPO FACTORY_WORKTREE FACTORY_SCENARIO GH_STATE
}

run_script() {
    "$SCRIPT" "$@" >"$OUT" 2>"$ERR"
}

setup_case "empty" "empty"
run_script
RC=$?
if [ "$RC" -eq 0 ] && [ ! -s "$OUT" ] && [ ! -s "$ERR" ]; then
    pass "empty scheduled run is silent"
else
    fail "empty scheduled run is silent (rc=$RC, stdout=$(cat "$OUT"), stderr=$(cat "$ERR"))"
fi
if grep -q "No eligible ready issue left" "$FACTORY_REPO/log/factory-daily.log" &&
    grep -q "processed=0" "$FACTORY_REPO/log/factory-daily.log"; then
    pass "empty scheduled run keeps details in the daily log"
else
    fail "empty scheduled run keeps details in the daily log"
fi

setup_case "locked" "empty"
flock -n "$FACTORY_REPO/log/.factory-daily.lock" "$SCRIPT" >"$OUT" 2>"$ERR"
RC=$?
if [ "$RC" -eq 0 ] && [ ! -s "$OUT" ] && [ ! -s "$ERR" ]; then
    pass "lock-contention skip is silent"
else
    fail "lock-contention skip is silent (rc=$RC, stdout=$(cat "$OUT"), stderr=$(cat "$ERR"))"
fi
if grep -q "Another factory run is active; skipping" "$FACTORY_REPO/log/factory-daily.log"; then
    pass "lock-contention skip remains in the daily log"
else
    fail "lock-contention skip remains in the daily log"
fi

setup_case "processed" "processed"
run_script
RC=$?
if [ "$RC" -eq 0 ] &&
    [ "$(wc -l <"$OUT")" -eq 1 ] &&
    grep -Eq '^\[[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2} [[:upper:]]+\] Daily factory run finished: processed=1 merged=1 handed_over=0 \(queue drained\)\.$' "$OUT"; then
    pass "processed run reports its final summary"
else
    fail "processed run reports only its final summary (rc=$RC, stdout=$(cat "$OUT"))"
fi
if grep -q "Starting opencode run for #1" "$FACTORY_REPO/log/factory-daily.log"; then
    pass "processed run keeps operational detail in the daily log"
else
    fail "processed run keeps operational detail in the daily log"
fi

setup_case "dry-run" "empty"
run_script --dry-run
RC=$?
if [ "$RC" -eq 0 ] && grep -q "Dry run: no eligible ready low/medium/high issue" "$OUT"; then
    pass "manual dry run remains visible"
else
    fail "manual dry run remains visible (rc=$RC, stdout=$(cat "$OUT"))"
fi

setup_case "auth-failure" "auth-failure"
run_script
RC=$?
if [ "$RC" -eq 1 ] && grep -q "ERROR: gh is not logged in" "$ERR"; then
    pass "fatal setup error remains visible on stderr"
else
    fail "fatal setup error remains visible on stderr (rc=$RC, stderr=$(cat "$ERR"))"
fi
if grep -q "ERROR: gh is not logged in" "$FACTORY_REPO/log/factory-daily.log"; then
    pass "fatal setup error remains in the daily log"
else
    fail "fatal setup error remains in the daily log"
fi

setup_case "agent-failure" "agent-failure"
run_script
RC=$?
if [ "$RC" -eq 1 ] && grep -q "ERROR: Daily factory run stopped after issue #1" "$ERR"; then
    pass "fatal agent failure remains visible on stderr"
else
    fail "fatal agent failure remains visible on stderr (rc=$RC, stderr=$(cat "$ERR"))"
fi
if grep -q "Agent failed on #1" "$FACTORY_REPO/log/factory-daily.log"; then
    pass "fatal agent failure remains in the daily log"
else
    fail "fatal agent failure remains in the daily log"
fi

if [ "$FAILURES" -gt 0 ]; then
    printf 'test-daily-factory-notifications: %d failure(s)\n' "$FAILURES" >&2
    exit 1
fi
printf 'test-daily-factory-notifications: all checks passed\n'
