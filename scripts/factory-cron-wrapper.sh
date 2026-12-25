#!/usr/bin/env bash
# Tracked notification wrapper for the host-local factory cron shim.
#
# The shim supplies the private NTFY_TOPIC. Keep notification decisions here
# so they can be tested without exposing host configuration or contacting ntfy.

set -uo pipefail

export TZ="${TZ:-Europe/Amsterdam}"
export HOME="${HOME:-/home/joost}"
export PATH="$HOME/.opencode/bin:$HOME/.local/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin"

NTFY_TOPIC="${NTFY_TOPIC:-}"
NTFY_BASE="${NTFY_BASE_URL:-https://ntfy.sh}"
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
FACTORY_SCRIPT="${FACTORY_SCRIPT:-$SCRIPT_DIR/daily-factory.sh}"

DRY_RUN=0
for arg in "$@"; do
    [ "$arg" = "--dry-run" ] && DRY_RUN=1
done

notify() {
    # $1 title, $2 priority (min|low|default|high|max), $3 body
    [ -n "$NTFY_TOPIC" ] || return 0
    curl -fsS -m 15 \
        -H "Title: $1" \
        -H "Priority: $2" \
        -H "Tags: wrench" \
        --data-binary "$3" \
        "$NTFY_BASE/$NTFY_TOPIC" >/dev/null 2>&1 || true
}

TMP_DIR="$(mktemp -d)"
OUT="$TMP_DIR/output"
RUN_LOG="$TMP_DIR/daily-log"
trap 'rm -rf "$TMP_DIR"' EXIT

FACTORY_RUN_LOG_FILE="$RUN_LOG" "$FACTORY_SCRIPT" "$@" >"$OUT" 2>&1
RC=$?
cat "$OUT"

# The per-invocation file keeps concurrent wrappers from sharing outcome lines.
NEW_LINES=""
if [ -f "$RUN_LOG" ]; then
    NEW_LINES="$(cat "$RUN_LOG" 2>/dev/null || true)"
fi
[ -n "$NEW_LINES" ] || NEW_LINES="$(cat "$OUT")"

# Keep only the lines that tell the story, without their timestamps.
RELEVANT="$(printf '%s\n' "$NEW_LINES" \
    | grep -aE 'Picked issue|Starting opencode|exited with|Outcome:|Daily factory run finished:|No eligible|Nothing to do:|Another factory run is active; skipping|is closed|handing over|ERROR:|Dry run' \
    | tail -n 8 \
    | sed 's/^\[[^]]*\] //' || true)"
[ -n "$RELEVANT" ] || RELEVANT="$(printf '%s\n' "$NEW_LINES" | tail -n 5)"

# Issue number + title from the pick line, so the notification shows both.
# Pick line shape: "Picked issue #495: <title> (https://...)"
ISSUE_N=""
ISSUE_TITLE=""
PICKED_LINE="$(printf '%s\n' "$NEW_LINES" | grep -a 'Picked issue #' | head -n 1 || true)"
if [ -n "$PICKED_LINE" ]; then
    ISSUE_N="$(printf '%s' "$PICKED_LINE" | sed -n 's/.*Picked issue #\([0-9][0-9]*\).*/\1/p')"
    ISSUE_TITLE="$(printf '%s' "$PICKED_LINE" | sed 's/.*Picked issue #[0-9][0-9]*: //; s/ (https\?:\/\/.*$//')"
fi

TITLE_SUFFIX=""
BODY_HEAD=""
if [ -n "$ISSUE_N" ]; then
    TITLE_SUFFIX=" - #$ISSUE_N"
    [ -n "$ISSUE_TITLE" ] && TITLE_SUFFIX="$TITLE_SUFFIX - $ISSUE_TITLE"
    # Notification titles stay readable on a phone: cap the suffix.
    TITLE_SUFFIX="$(printf '%s' "$TITLE_SUFFIX" | cut -c1-70)"
    BODY_HEAD="Issue #$ISSUE_N: $ISSUE_TITLE"$'\n\n'
fi

if [ "$DRY_RUN" -eq 1 ]; then
    exit "$RC"
fi

if [ "$RC" -ne 0 ]; then
    notify "HaddySimHub factory: run mislukt$TITLE_SUFFIX" high \
        "De factory-run is afgebroken (exit $RC)."$'\n\n'"${BODY_HEAD}$RELEVANT"
elif printf '%s' "$NEW_LINES" | grep -aq 'is closed (merged)'; then
    notify "HaddySimHub factory: gemerged$TITLE_SUFFIX" default "$BODY_HEAD$RELEVANT"
elif printf '%s' "$NEW_LINES" | grep -aq 'handing over to a human'; then
    notify "HaddySimHub factory: mens nodig$TITLE_SUFFIX" high \
        "De run is gestopt zonder merge. Het issue heeft needs-human gekregen."$'\n\n'"${BODY_HEAD}$RELEVANT"
elif printf '%s' "$NEW_LINES" |
    grep -aqE 'No eligible|Nothing to do:|Another factory run is active; skipping'; then
    # Empty, explicit no-op, and lock-skip outcomes are routine, not pushes.
    :
elif printf '%s' "$NEW_LINES" | grep -aq 'Outcome:'; then
    notify "HaddySimHub factory: run klaar$TITLE_SUFFIX" default "$BODY_HEAD$RELEVANT"
else
    notify "HaddySimHub factory: run klaar$TITLE_SUFFIX" default \
        "Run klaar (exit $RC)."$'\n\n'"${BODY_HEAD}$RELEVANT"
fi

exit "$RC"
