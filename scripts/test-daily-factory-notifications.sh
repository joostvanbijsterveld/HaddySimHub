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
    GH_READY="$CASE_DIR/ready"
    GH_SCAN_CALLED="$CASE_DIR/readiness-calls"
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
        if [ "$FACTORY_SCENARIO" = "readiness-scan" ] &&
            [ -e "$GH_READY" ] && [ ! -e "$GH_STATE" ]; then
            printf '[{"number":11,"title":"Eligible issue","url":"https://example.test/11","createdAt":"2026-01-01T00:00:00Z","labels":[{"name":"ready"},{"name":"risk:low"}]}]\n'
        elif { [ "$FACTORY_SCENARIO" = "readiness-failure" ] ||
            [ "$FACTORY_SCENARIO" = "readiness-candidate-failure" ]; } &&
            [ ! -e "$GH_STATE" ]; then
            touch "$GH_STATE"
            printf '[{"number":14,"title":"Already queued issue","url":"https://example.test/14","createdAt":"2026-01-01T00:00:00Z","labels":[{"name":"ready"},{"name":"risk:low"}]}]\n'
        elif [ "$FACTORY_SCENARIO" = "all-ineligible" ] && [ ! -e "$GH_STATE" ]; then
            touch "$GH_STATE"
            printf '[{"number":9,"title":"Unclassified issue","url":"https://example.test/9","createdAt":"2026-01-01T00:00:00Z","labels":[{"name":"ready"}]}]\n'
        elif { [ "$FACTORY_SCENARIO" = "processed" ] ||
            [ "$FACTORY_SCENARIO" = "agent-failure" ] ||
            [ "$FACTORY_SCENARIO" = "agent-merged-failure" ] ||
            [ "$FACTORY_SCENARIO" = "agent-pr-open-failure" ] ||
            [ "$FACTORY_SCENARIO" = "agent-stopped-failure" ] ||
            [ "$FACTORY_SCENARIO" = "agent-token-limit-failure" ]; } &&
            [ ! -e "$GH_STATE" ]; then
            touch "$GH_STATE"
            printf '[{"number":1,"title":"Test issue","url":"https://example.test/1","createdAt":"2026-01-01T00:00:00Z","labels":[{"name":"ready"},{"name":"risk:low"}]}]\n'
        else
            printf '[]\n'
        fi ;;
    "pr list "*)
        if [ "$FACTORY_SCENARIO" = "issue-pr-noop" ]; then
            printf '[{"number":22,"title":"Fixes #1","url":"https://example.test/22","body":"Fixes #1"}]\n'
        else
            printf '[]\n'
        fi ;;
    "issue view "*)
        if [ "$FACTORY_SCENARIO" = "issue-pr-noop" ]; then
            printf '{"number":1,"title":"Test issue","url":"https://example.test/1","state":"OPEN"}\n'
        elif [ "$FACTORY_SCENARIO" = "agent-failure" ] ||
            [ "$FACTORY_SCENARIO" = "agent-merged-failure" ] ||
            [ "$FACTORY_SCENARIO" = "agent-pr-open-failure" ] ||
            [ "$FACTORY_SCENARIO" = "agent-stopped-failure" ] ||
            [ "$FACTORY_SCENARIO" = "agent-token-limit-failure" ]; then
            printf 'OPEN\n'
        else
            printf 'CLOSED\n'
        fi ;;
    "issue edit 11 --add-label ready")
        touch "$GH_READY" ;;
    "api "*)
        case "$*" in
            *"/issues?state=open&per_page=100"*)
                printf x >>"$GH_SCAN_CALLED"
                if [ "$FACTORY_SCENARIO" = "readiness-scan" ]; then
                    printf '[[{"number":11,"labels":[{"name":"risk:low"}]}]]\n'
                elif [ "$FACTORY_SCENARIO" = "readiness-candidate-failure" ]; then
                    printf '[[{"number":15,"labels":[{"name":"risk:low"}]}]]\n'
                elif [ "$FACTORY_SCENARIO" = "readiness-failure" ]; then
                    exit 1
                else
                    printf '[[]]\n'
                fi ;;
            *"/pulls?state=open&per_page=100"*) printf '[[]]\n' ;;
            *"/issues/11/dependencies/blocked_by"*) ;;
            *"/issues/11")
                LABELS='{"name":"risk:low"}'
                [ ! -e "$GH_READY" ] || LABELS="${LABELS},{\"name\":\"ready\"}"
                printf '{"number":11,"state":"open","labels":[%s]}\n' "$LABELS" ;;
            *"/issues/15")
                exit 1 ;;
            *) printf '[]\n' ;;
        esac ;;
    *)
        exit 0 ;;
esac
SH
cat >"$HOME/.local/bin/opencode" <<'SH'
#!/usr/bin/env bash
case "$FACTORY_SCENARIO" in
    readiness-scan)
        touch "$GH_STATE"
        printf 'FACTORY-OUTCOME: merged — test run\n' ;;
    agent-failure)
        printf 'FACTORY-OUTCOME: failed — test failure\n'
        exit 1 ;;
    agent-merged-failure)
        printf 'FACTORY-OUTCOME: merged — test failure\n'
        exit 1 ;;
    agent-pr-open-failure)
        printf 'FACTORY-OUTCOME: pr-open — test failure\n'
        exit 1 ;;
    agent-stopped-failure)
        printf 'FACTORY-OUTCOME: stopped — test failure\n'
        exit 1 ;;
    agent-token-limit-failure)
        printf 'Usage limit reached\nFACTORY-OUTCOME: stopped — test failure\n'
        exit 1 ;;
    *)
        printf 'FACTORY-OUTCOME: merged — test run\n' ;;
esac
SH
    chmod +x "$HOME/.local/bin/git" "$HOME/.local/bin/gh" "$HOME/.local/bin/opencode"
    export HOME FACTORY_REPO FACTORY_WORKTREE FACTORY_SCENARIO GH_STATE GH_READY GH_SCAN_CALLED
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

setup_case "all-ineligible" "all-ineligible"
run_script
RC=$?
if [ "$RC" -eq 0 ] && [ ! -s "$OUT" ] && [ ! -s "$ERR" ]; then
    pass "queue with only ineligible issues stays silent"
else
    fail "queue with only ineligible issues stays silent (rc=$RC, stdout=$(cat "$OUT"), stderr=$(cat "$ERR"))"
fi
if grep -q "skip #9 (ready)" "$FACTORY_REPO/log/factory-daily.log" &&
    grep -q "No eligible ready issue left" "$FACTORY_REPO/log/factory-daily.log"; then
    pass "ineligible issue details remain in the daily log"
else
    fail "ineligible issue details remain in the daily log"
fi

setup_case "issue-pr-noop" "issue-pr-noop"
run_script --issue 1
RC=$?
if [ "$RC" -eq 0 ] && [ ! -s "$OUT" ] && [ ! -s "$ERR" ] && [ ! -e "$GH_SCAN_CALLED" ]; then
    pass "issue override with an existing PR stays silent and skips readiness scanning"
else
    fail "issue override with an existing PR stays silent and skips readiness scanning (rc=$RC, stdout=$(cat "$OUT"), stderr=$(cat "$ERR"))"
fi
if grep -q "issue #1 already has open PR #22" "$FACTORY_REPO/log/factory-daily.log"; then
    pass "issue override PR detail remains in the daily log"
else
    fail "issue override PR detail remains in the daily log"
fi
setup_case "readiness-scan" "readiness-scan"
run_script
RC=$?
if [ "$RC" -eq 0 ] && [ -e "$GH_READY" ] && [ -e "$GH_STATE" ] &&
    [ "$(wc -c <"$GH_SCAN_CALLED")" -eq 1 ] &&
    grep -q "Picked issue #11: Eligible issue" "$FACTORY_REPO/log/factory-daily.log"; then
    pass "first-pick scan promotes same-run work and does not repeat before the next pick"
else
    fail "first-pick scan promotes same-run work and does not repeat before the next pick"
fi

setup_case "readiness-failure" "readiness-failure"
run_script
RC=$?
if [ "$RC" -eq 0 ] && [ "$(wc -c <"$GH_SCAN_CALLED")" -eq 1 ] &&
    grep -q "WARNING: readiness scan failed before queue selection" "$FACTORY_REPO/log/factory-daily.log" &&
    grep -q "Picked issue #14: Already queued issue" "$FACTORY_REPO/log/factory-daily.log"; then
    pass "a failed scan still leaves existing ready work selectable"
else
    fail "a failed scan still leaves existing ready work selectable"
fi

setup_case "readiness-candidate-failure" "readiness-candidate-failure"
run_script
RC=$?
if [ "$RC" -eq 0 ] && [ "$(wc -c <"$GH_SCAN_CALLED")" -eq 1 ] &&
    grep -q "could not read issue #15; skipping it" "$FACTORY_REPO/log/factory-daily.log" &&
    grep -q "WARNING: readiness scan failed before queue selection" "$FACTORY_REPO/log/factory-daily.log" &&
    grep -q "Picked issue #14: Already queued issue" "$FACTORY_REPO/log/factory-daily.log"; then
    pass "an issue-level scan failure still leaves existing ready work selectable"
else
    fail "an issue-level scan failure still leaves existing ready work selectable"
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
if [ "$RC" -eq 0 ] && grep -q "Dry run: no eligible ready low/medium/high issue" "$OUT" &&
    [ ! -e "$GH_SCAN_CALLED" ]; then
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

for scenario in agent-merged-failure agent-pr-open-failure agent-stopped-failure agent-token-limit-failure; do
    setup_case "$scenario" "$scenario"
    run_script
    RC=$?
    if [ "$RC" -eq 1 ] &&
        grep -q "ERROR: Daily factory run stopped after issue #1" "$ERR" &&
        grep -q "Daily factory run finished: processed=1 merged=0 handed_over=1 (agent failure or timeout)." "$OUT"; then
        pass "nonzero $scenario outcome remains a fatal agent failure"
    else
        fail "nonzero $scenario outcome remains a fatal agent failure (rc=$RC, stderr=$(cat "$ERR"))"
    fi
    if grep -q "Agent failed on #1 with exit 1 despite outcome: FACTORY-OUTCOME:" "$FACTORY_REPO/log/factory-daily.log"; then
        pass "nonzero $scenario outcome is logged as an agent failure"
    else
        fail "nonzero $scenario outcome is logged as an agent failure"
    fi
done

setup_case "per-run-log" "empty"
FACTORY_RUN_LOG_FILE="$CASE_DIR/per-run.log"
export FACTORY_RUN_LOG_FILE
printf '[prior run] should stay out of this invocation\n' >>"$FACTORY_REPO/log/factory-daily.log"
run_script
RC=$?
if [ "$RC" -eq 0 ] &&
    grep -q "No eligible ready issue left" "$FACTORY_RUN_LOG_FILE" &&
    grep -q "processed=0" "$FACTORY_RUN_LOG_FILE" &&
    grep -q "No eligible ready issue left" "$FACTORY_REPO/log/factory-daily.log" &&
    ! grep -q "prior run" "$FACTORY_RUN_LOG_FILE"; then
    pass "optional per-run log receives this run without prior shared-log lines"
else
    fail "optional per-run log receives this run without prior shared-log lines (rc=$RC)"
fi

if [ "$FAILURES" -gt 0 ]; then
    printf 'test-daily-factory-notifications: %d failure(s)\n' "$FAILURES" >&2
    exit 1
fi
printf 'test-daily-factory-notifications: all checks passed\n'
