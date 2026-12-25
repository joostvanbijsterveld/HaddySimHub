#!/usr/bin/env bash
# Regression tests for the tracked daily-factory cron wrapper.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WRAPPER="$ROOT/scripts/factory-cron-wrapper.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
FAILURES=0

pass() { printf 'PASS: %s\n' "$1"; }
fail() { printf 'FAIL: %s\n' "$1" >&2; FAILURES=$((FAILURES + 1)); }

setup_case() {
    local name="$1" scenario="$2"
    CASE_DIR="$TMP/$name"
    HOME="$CASE_DIR/home"
    FACTORY_SCRIPT="$CASE_DIR/factory.sh"
    FACTORY_LOG_FILE="$CASE_DIR/factory.log"
    FACTORY_SCENARIO="$scenario"
    CURL_REQUESTS_FILE="$CASE_DIR/curl-requests"
    CURL_TITLES_FILE="$CASE_DIR/curl-titles"
    CURL_PRIORITIES_FILE="$CASE_DIR/curl-priorities"
    CURL_BODY_FILE="$CASE_DIR/curl-body"
    OUT="$CASE_DIR/stdout"
    ERR="$CASE_DIR/stderr"
    mkdir -p "$HOME/.local/bin" "$CASE_DIR"

    cat >"$FACTORY_SCRIPT" <<'SH'
#!/usr/bin/env bash
write_log() {
    local line
    line="[2026-12-23 12:00:00 UTC] $*"
    printf '%s\n' "$line" >>"$FACTORY_LOG_FILE"
    printf '%s\n' "$line" >>"$FACTORY_RUN_LOG_FILE"
}
write_shared_log() {
    printf '[2026-12-23 12:00:00 UTC] %s\n' "$*" >>"$FACTORY_LOG_FILE"
}
case "$FACTORY_SCENARIO" in
    empty)
        write_log "No eligible ready issue left; queue drained."
        write_log "Daily factory run finished: processed=0 merged=0 handed_over=0 (queue drained)." ;;
    filtered-empty)
        write_log "skip #9 (ready)"
        write_log "No eligible ready issue left; queue drained."
        write_log "Daily factory run finished: processed=0 merged=0 handed_over=0 (queue drained)." ;;
    locked)
        write_log "Another factory run is active; skipping." ;;
    lock-with-merged-history)
        write_shared_log "Picked issue #41: Previous issue (https://example.test/41)"
        write_shared_log "Issue #41 is closed (merged)."
        write_log "Another factory run is active; skipping." ;;
    issue-noop)
        write_log "Nothing to do: issue #42 already has an open PR." ;;
    merged)
        write_log "Picked issue #42: Example issue (https://example.test/42)"
        write_log "Issue #42 is closed (merged)."
        write_log "Outcome: merged — test run"
        printf 'Daily factory run finished: processed=1 merged=1 handed_over=0 (queue drained).\n' ;;
    merged-with-concurrent-lock)
        write_log "Picked issue #42: Example issue (https://example.test/42)"
        write_log "Issue #42 is closed (merged)."
        write_shared_log "Another factory run is active; skipping."
        printf 'Daily factory run finished: processed=1 merged=1 handed_over=0 (queue drained).\n' ;;
    completed)
        write_log "Picked issue #42: Example issue (https://example.test/42)"
        write_log "Outcome: completed — test run"
        printf 'Daily factory run finished: processed=1 merged=0 handed_over=0 (queue drained).\n' ;;
    unclassified)
        write_log "Picked issue #42: Example issue (https://example.test/42)"
        printf 'Daily factory run finished: processed=1 merged=0 handed_over=0 (queue drained).\n' ;;
    handover)
        write_log "Picked issue #42: Example issue (https://example.test/42)"
        write_log "handing over to a human"
        printf 'Daily factory run finished: processed=1 merged=0 handed_over=1 (queue drained).\n' ;;
    setup-failure)
        write_log "ERROR: gh is not logged in"
        printf 'ERROR: gh is not logged in\n' >&2
        exit 1 ;;
    agent-failure)
        write_log "Picked issue #42: Example issue (https://example.test/42)"
        write_log "Issue #42 is still open; handing over to a human."
        write_log "ERROR: Daily factory run stopped after issue #42: agent failure."
        write_log "Daily factory run finished: processed=1 merged=0 handed_over=1 (agent failure)."
        printf 'ERROR: Daily factory run stopped after issue #42: agent failure.\n' >&2
        printf 'Daily factory run finished: processed=1 merged=0 handed_over=1 (agent failure).\n'
        exit 1 ;;
    dry-run)
        printf 'Dry run: queue in pick order\n' ;;
    *)
        printf 'unknown test scenario: %s\n' "$FACTORY_SCENARIO" >&2
        exit 2 ;;
esac
SH

    cat >"$HOME/.local/bin/curl" <<'SH'
#!/usr/bin/env bash
printf 'request\n' >>"$CURL_REQUESTS_FILE"
while [ "$#" -gt 0 ]; do
    case "$1" in
        -H)
            shift
            case "${1:-}" in
                "Title: "*) printf '%s\n' "${1#Title: }" >>"$CURL_TITLES_FILE" ;;
                "Priority: "*) printf '%s\n' "${1#Priority: }" >>"$CURL_PRIORITIES_FILE" ;;
            esac ;;
        --data-binary)
            shift
            printf '%s' "${1:-}" >"$CURL_BODY_FILE" ;;
    esac
    shift
done
[ "${CURL_FAIL:-0}" != "1" ]
SH
    chmod +x "$FACTORY_SCRIPT" "$HOME/.local/bin/curl"
    export HOME FACTORY_SCRIPT FACTORY_LOG_FILE FACTORY_SCENARIO
    export CURL_REQUESTS_FILE CURL_TITLES_FILE CURL_PRIORITIES_FILE CURL_BODY_FILE
    export NTFY_TOPIC="test-topic"
    export NTFY_BASE_URL="https://ntfy.invalid"
}

setup_real_partial_failure_case() {
    setup_case "real-partial-failure" "real-partial-failure"
    FACTORY_SCRIPT="$ROOT/scripts/daily-factory.sh"
    FACTORY_REPO="$CASE_DIR/repo"
    FACTORY_WORKTREE="$CASE_DIR/worktree"
    GH_FIRST_PICKED="$CASE_DIR/first-picked"
    GH_SECOND_PICKED="$CASE_DIR/second-picked"
    GH_FIRST_MERGED="$CASE_DIR/first-merged"
    OPENCODE_CALLS="$CASE_DIR/opencode-calls"
    mkdir -p "$FACTORY_REPO/log" "$FACTORY_WORKTREE"

    cat >"$HOME/.local/bin/git" <<'SH'
#!/usr/bin/env bash
case "$*" in
    *"rev-parse --is-inside-work-tree"*) printf 'true\n' ;;
    *"rev-parse --path-format=absolute --git-common-dir"*) printf '%s/.git\n' "$FACTORY_REPO" ;;
    *"worktree list --porcelain"*) printf 'worktree %s\n' "$FACTORY_WORKTREE" ;;
    *"status --porcelain"*) ;;
    *"rev-parse --short HEAD"*) printf 'abc123\n' ;;
    *) exit 0 ;;
esac
SH
    cat >"$HOME/.local/bin/gh" <<'SH'
#!/usr/bin/env bash
case "$*" in
    "auth status") ;;
    "repo view --json nameWithOwner -q .nameWithOwner")
        printf 'joostvanbijsterveld/HaddySimHub\n' ;;
    "issue list "*)
        if [ ! -e "$GH_FIRST_PICKED" ]; then
            touch "$GH_FIRST_PICKED"
            printf '[{"number":41,"title":"Earlier issue","url":"https://example.test/41","createdAt":"2026-01-01T00:00:00Z","labels":[{"name":"ready"},{"name":"risk:low"}]}]\n'
        elif [ ! -e "$GH_SECOND_PICKED" ]; then
            touch "$GH_SECOND_PICKED"
            printf '[{"number":42,"title":"Example issue","url":"https://example.test/42","createdAt":"2026-01-02T00:00:00Z","labels":[{"name":"ready"},{"name":"risk:low"}]}]\n'
        else
            printf '[]\n'
        fi ;;
    "pr list "*) printf '[]\n' ;;
    "issue view 41 "*)
        if [ -e "$GH_FIRST_MERGED" ]; then printf 'CLOSED\n'; else printf 'OPEN\n'; fi ;;
    "issue view 42 "*) printf 'OPEN\n' ;;
    "api "*) printf '[]\n' ;;
    "label view "*|"label create "*|"issue edit "*|"issue comment "*) ;;
    *) exit 0 ;;
esac
SH
    cat >"$HOME/.local/bin/opencode" <<'SH'
#!/usr/bin/env bash
if [ ! -e "$OPENCODE_CALLS" ]; then
    touch "$OPENCODE_CALLS"
    touch "$GH_FIRST_MERGED"
    printf 'FACTORY-OUTCOME: merged — test run\n'
    exit 0
fi
printf 'FACTORY-OUTCOME: failed — test failure\n'
exit 1
SH
    chmod +x "$HOME/.local/bin/git" "$HOME/.local/bin/gh" "$HOME/.local/bin/opencode"
    export FACTORY_SCRIPT FACTORY_REPO FACTORY_WORKTREE
    export GH_FIRST_PICKED GH_SECOND_PICKED GH_FIRST_MERGED OPENCODE_CALLS
}

run_wrapper() {
    "$WRAPPER" "$@" >"$OUT" 2>"$ERR"
    RC=$?
}

request_count() {
    if [ -f "$CURL_REQUESTS_FILE" ]; then
        wc -l <"$CURL_REQUESTS_FILE"
    else
        printf '0\n'
    fi
}

assert_no_request() {
    [ "$(request_count)" -eq 0 ]
}

setup_case "empty" "empty"
run_wrapper
if [ "$RC" -eq 0 ] && [ ! -s "$OUT" ] && [ ! -s "$ERR" ] && assert_no_request; then
    pass "empty scheduled run sends no push and remains silent to cron"
else
    fail "empty scheduled run sends no push and remains silent to cron (rc=$RC, stdout=$(cat "$OUT"), requests=$(request_count))"
fi

setup_case "filtered-empty" "filtered-empty"
run_wrapper
if [ "$RC" -eq 0 ] && [ ! -s "$OUT" ] && [ ! -s "$ERR" ] &&
    grep -q "skip #9 (ready)" "$FACTORY_LOG_FILE" && assert_no_request; then
    pass "queue with only ineligible issues stays silent and logs skip details"
else
    fail "queue with only ineligible issues stays silent and logs skip details (rc=$RC, stdout=$(cat "$OUT"), requests=$(request_count))"
fi

setup_case "locked" "lock-with-merged-history"
run_wrapper
if [ "$RC" -eq 0 ] && [ ! -s "$OUT" ] && [ ! -s "$ERR" ] && assert_no_request; then
    pass "lock-contention skip sends no push and remains silent to cron"
else
    fail "lock-contention skip sends no push and remains silent to cron (rc=$RC, stdout=$(cat "$OUT"), requests=$(request_count))"
fi

setup_case "processed-with-lock" "merged-with-concurrent-lock"
run_wrapper
if [ "$RC" -eq 0 ] &&
    [ "$(request_count)" -eq 1 ] &&
    grep -Fxq "HaddySimHub factory: gemerged - #42 - Example issue" "$CURL_TITLES_FILE" &&
    ! grep -Fq "Previous issue" "$CURL_BODY_FILE" &&
    ! grep -Fq "active; skipping" "$CURL_BODY_FILE"; then
    pass "processed outcome ignores concurrent lock-skip log lines"
else
    fail "processed outcome ignores concurrent lock-skip log lines (rc=$RC, titles=$(cat "$CURL_TITLES_FILE" 2>/dev/null || true))"
fi

setup_case "issue-noop" "issue-noop"
run_wrapper --issue 42
if [ "$RC" -eq 0 ] && assert_no_request; then
    pass "issue override with no work sends no push"
else
    fail "issue override with no work sends no push (rc=$RC, requests=$(request_count))"
fi

setup_case "merged" "merged"
run_wrapper
if [ "$RC" -eq 0 ] &&
    [ "$(request_count)" -eq 1 ] &&
    grep -Fxq "HaddySimHub factory: gemerged - #42 - Example issue" "$CURL_TITLES_FILE" &&
    grep -Fxq "default" "$CURL_PRIORITIES_FILE" &&
    grep -q "Issue #42 is closed (merged)." "$CURL_BODY_FILE" &&
    grep -q "Daily factory run finished" "$OUT"; then
    pass "merged outcome keeps its final push title, priority and payload"
else
    fail "merged outcome keeps its final push title, priority and payload (rc=$RC, titles=$(cat "$CURL_TITLES_FILE" 2>/dev/null || true))"
fi

setup_case "completed" "completed"
run_wrapper
if [ "$RC" -eq 0 ] &&
    [ "$(request_count)" -eq 1 ] &&
    grep -Fxq "HaddySimHub factory: run klaar - #42 - Example issue" "$CURL_TITLES_FILE" &&
    grep -Fxq "default" "$CURL_PRIORITIES_FILE" &&
    grep -q "Outcome: completed — test run" "$CURL_BODY_FILE"; then
    pass "completed processed outcome keeps its final push title, priority and payload"
else
    fail "completed processed outcome keeps its final push title, priority and payload (rc=$RC, titles=$(cat "$CURL_TITLES_FILE" 2>/dev/null || true))"
fi

setup_case "unclassified" "unclassified"
run_wrapper
if [ "$RC" -eq 0 ] &&
    [ "$(request_count)" -eq 1 ] &&
    grep -Fxq "HaddySimHub factory: run klaar - #42 - Example issue" "$CURL_TITLES_FILE" &&
    grep -Fxq "default" "$CURL_PRIORITIES_FILE" &&
    grep -q "Run klaar (exit 0)." "$CURL_BODY_FILE" &&
    grep -q "Daily factory run finished" "$OUT" &&
    [ ! -s "$ERR" ]; then
    pass "unclassified successful outcome uses the fallback push"
else
    fail "unclassified successful outcome uses the fallback push (rc=$RC, titles=$(cat "$CURL_TITLES_FILE" 2>/dev/null || true))"
fi

setup_case "handover" "handover"
run_wrapper
if [ "$RC" -eq 0 ] &&
    [ "$(request_count)" -eq 1 ] &&
    grep -Fxq "HaddySimHub factory: mens nodig - #42 - Example issue" "$CURL_TITLES_FILE" &&
    grep -Fxq "high" "$CURL_PRIORITIES_FILE" &&
    grep -q "De run is gestopt zonder merge" "$CURL_BODY_FILE" &&
    grep -q "handing over to a human" "$CURL_BODY_FILE"; then
    pass "hand-over outcome keeps its final push title, priority and payload"
else
    fail "hand-over outcome keeps its final push title, priority and payload (rc=$RC, titles=$(cat "$CURL_TITLES_FILE" 2>/dev/null || true))"
fi

setup_case "setup-failure" "setup-failure"
run_wrapper
if [ "$RC" -eq 1 ] &&
    [ "$(request_count)" -eq 1 ] &&
    grep -Fxq "HaddySimHub factory: run mislukt" "$CURL_TITLES_FILE" &&
    grep -Fxq "high" "$CURL_PRIORITIES_FILE" &&
    grep -q "gh is not logged in" "$CURL_BODY_FILE" &&
    grep -q "ERROR: gh is not logged in" "$OUT" &&
    [ ! -s "$ERR" ]; then
    pass "setup failure keeps its failure push title, priority and payload"
else
    fail "setup failure keeps its failure push title, priority and payload (rc=$RC, titles=$(cat "$CURL_TITLES_FILE" 2>/dev/null || true))"
fi

setup_case "agent-failure" "agent-failure"
run_wrapper
if [ "$RC" -eq 1 ] &&
    [ "$(request_count)" -eq 1 ] &&
    grep -Fxq "HaddySimHub factory: run mislukt - #42 - Example issue" "$CURL_TITLES_FILE" &&
    ! grep -Fxq "HaddySimHub factory: mens nodig - #42 - Example issue" "$CURL_TITLES_FILE" &&
    grep -Fxq "high" "$CURL_PRIORITIES_FILE" &&
    grep -q "agent failure" "$CURL_BODY_FILE" &&
    grep -q "Daily factory run finished: processed=1 merged=0 handed_over=1 (agent failure)." "$CURL_BODY_FILE" &&
    grep -q "ERROR: Daily factory run stopped after issue #42" "$OUT" &&
    [ ! -s "$ERR" ]; then
    pass "agent failure keeps its failure push ahead of the handover marker"
else
    fail "agent failure keeps its failure push ahead of the handover marker (rc=$RC, titles=$(cat "$CURL_TITLES_FILE" 2>/dev/null || true))"
fi

setup_real_partial_failure_case
run_wrapper
if [ "$RC" -eq 1 ] &&
    [ "$(request_count)" -eq 1 ] &&
    grep -Fxq "Daily factory run finished: processed=2 merged=1 handed_over=1 (agent failure or timeout)." "$CURL_BODY_FILE"; then
    pass "real two-issue run reports accurate partial progress in the failure push"
else
    fail "real two-issue run reports accurate partial progress in the failure push (rc=$RC, body=$(cat "$CURL_BODY_FILE" 2>/dev/null || true))"
fi

setup_case "dry-run" "dry-run"
run_wrapper --dry-run
if [ "$RC" -eq 0 ] &&
    grep -q "Dry run: queue in pick order" "$OUT" &&
    assert_no_request; then
    pass "dry-run output remains visible without a push"
else
    fail "dry-run output remains visible without a push (rc=$RC, stdout=$(cat "$OUT"), requests=$(request_count))"
fi

setup_case "missing-topic" "merged"
unset NTFY_TOPIC
run_wrapper
if [ "$RC" -eq 0 ] && [ "$(request_count)" -eq 0 ]; then
    pass "missing local topic does not create a default ntfy destination"
else
    fail "missing local topic does not create a default ntfy destination (rc=$RC, requests=$(request_count))"
fi

setup_case "curl-failure" "merged"
CURL_FAIL=1
export CURL_FAIL
run_wrapper
if [ "$RC" -eq 0 ] && [ "$(request_count)" -eq 1 ]; then
    pass "ntfy transport failure does not change the factory result"
else
    fail "ntfy transport failure does not change the factory result (rc=$RC, requests=$(request_count))"
fi

if [ "$FAILURES" -gt 0 ]; then
    printf 'test-factory-cron-wrapper: %d failure(s)\n' "$FAILURES" >&2
    exit 1
fi
printf 'test-factory-cron-wrapper: all checks passed\n'
