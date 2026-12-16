#!/usr/bin/env bash
# Capture a demo dashboard screenshot on a virtual display.
#
# Builds the app (unless --bin is given), starts its own Xvfb (1680x1050),
# runs the app with --demo <kind>, polls root captures until a drawn frame
# exists, converts that validated frame to PNG with ffmpeg, and stops the
# app and Xvfb on every exit path, including signals. An ambient DISPLAY
# is ignored: the captured frame is the dashboard window exactly, on
# every host. Self-test: scripts/test-capture-dashboard.sh.
#
# Usage: scripts/capture-dashboard.sh --demo <kind> --output <png>
#        [--dir <worktree>] [--bin <path>] [--wait <seconds>]
#
# --dir    repo/worktree to build and run from (default: current directory)
# --bin    run this built HaddySimHub binary instead of building in --dir
# --wait   frame budget in seconds while polling for the first drawn frame
#          (1-600, default: 60)
# --output PNG path; the parent directory is created if needed
#
# Requires Xvfb, xwd, ffmpeg and ffprobe:
#   sudo apt-get install -y xvfb x11-apps ffmpeg libxkbcommon-x11-0
# (libxkbcommon-x11-0 is what the X11 backend dlopens for keyboard handling;
# without it the app panics at startup under Xvfb.)
# Exit codes: 0 captured, 1 capture/build failed, 2 usage or missing tool,
# 129 on HUP, 130 on INT, 143 on TERM (cleanup still runs).

set -euo pipefail

# A fresh Xvfb root is blank black (signalstats YMAX 16); a rendered
# dashboard carries light text (YMAX well above 200). 100 separates them
# with margin on every demo kind.
YMAX_MIN=100

usage() {
    cat <<'EOF'
Usage: scripts/capture-dashboard.sh --demo <kind> --output <png> [--dir <worktree>] [--bin <path>] [--wait <seconds>]

  --demo <kind>   race | rally | truck | flight
  --output <png>  PNG file to write (1680x1050)
  --dir <dir>     worktree to build and run from (default: current directory)
  --bin <path>    built HaddySimHub binary to run instead of building
  --wait <sec>    budget in seconds for the first drawn frame (1-600, default: 60)
EOF
}

DEMO="" OUTPUT="" DIR="." BIN="" WAIT=60

while [ $# -gt 0 ]; do
    case "$1" in
        --demo|--output|--dir|--bin|--wait)
            [ $# -ge 2 ] || { echo "capture-dashboard: $1 needs a value" >&2; exit 2; }
            case "$1" in
                --demo)   DEMO="$2" ;;
                --output)
                    OUTPUT="$2"
                    # This path is the run's artifact: clear any previous
                    # capture the moment it is named, so every failure
                    # from here on leaves no stale shot behind.
                    rm -f "$OUTPUT"
                    ;;
                --dir)    DIR="$2" ;;
                --bin)    BIN="$2" ;;
                --wait)   WAIT="$2" ;;
            esac
            shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "capture-dashboard: unknown argument: $1" >&2; usage >&2; exit 2 ;;
    esac
done

case "$DEMO" in
    race|rally|truck|flight) ;;
    *) echo "capture-dashboard: --demo must be race, rally, truck or flight" >&2; exit 2 ;;
esac
[ -n "$OUTPUT" ] || { echo "capture-dashboard: --output is required" >&2; exit 2; }
case "$OUTPUT" in
    *.png) ;;
    *) echo "capture-dashboard: --output must end in .png" >&2; exit 2 ;;
esac
case "$WAIT" in
    ''|*[!0-9]*) echo "capture-dashboard: --wait must be an integer between 1 and 600" >&2; exit 2 ;;
esac
[ "${#WAIT}" -le 3 ] && [ "$WAIT" -ge 1 ] && [ "$WAIT" -le 600 ] \
    || { echo "capture-dashboard: --wait must be an integer between 1 and 600" >&2; exit 2; }

for tool in Xvfb xwd ffmpeg ffprobe; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "capture-dashboard: missing tool '$tool' — install with: sudo apt-get install -y xvfb x11-apps ffmpeg libxkbcommon-x11-0" >&2
        exit 2
    fi
done

OUT_DIR="$(dirname "$OUTPUT")"
[ "$OUT_DIR" = "." ] || mkdir -p "$OUT_DIR"
# The output path is this run's artifact: remove any previous capture up
# front so a failed run can never leave a stale shot looking like this run's.
rm -f "$OUTPUT"

TMP="$(mktemp -d)"
APP_PID="" XVFB_PID="" STAGED=""

stop_pid() {
    local pid="$1"
    [ -n "$pid" ] || return 0
    kill -0 "$pid" 2>/dev/null || return 0
    kill "$pid" 2>/dev/null || true
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.2
    done
    kill -9 "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
}

cleanup() {
    stop_pid "$APP_PID"
    stop_pid "$XVFB_PID"
    [ -n "$STAGED" ] && rm -f "$STAGED"
    rm -rf "$TMP"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

fail_with_log() {
    echo "capture-dashboard: $1" >&2
    [ -s "$2" ] && tail -n 20 "$2" >&2
    exit 1
}

# Build first, before any display server exists: a multi-minute cold build
# must not hold a live Xvfb that a signal-deferred cleanup cannot reach.
if [ -n "$BIN" ]; then
    APP_BIN="$BIN"
else
    (cd "$DIR" && env -u CARGO_TARGET_DIR cargo build -p simhub-app --locked) >"$TMP/build.log" 2>&1 \
        || fail_with_log "cargo build failed in $DIR" "$TMP/build.log"
    APP_BIN="$DIR/target/debug/HaddySimHub"
fi
[ -x "$APP_BIN" ] || fail_with_log "app binary not executable: $APP_BIN" "$TMP/app.log"

# Start Xvfb on the first free display number. Another process can win the
# race for the number between the scan and our start; then our Xvfb exits
# while the winner's socket exists — so require our own PID to be alive
# after the socket appears, and retry on the next number.
DISPLAY_NUM=99
XVFB_READY=""
for _ in 1 2 3 4 5; do
    while [ -e "/tmp/.X11-unix/X$DISPLAY_NUM" ] || [ -e "/tmp/.X${DISPLAY_NUM}-lock" ]; do
        DISPLAY_NUM=$((DISPLAY_NUM + 1))
        [ "$DISPLAY_NUM" -lt 199 ] || { echo "capture-dashboard: no free display number" >&2; exit 1; }
    done
    Xvfb ":$DISPLAY_NUM" -screen 0 1680x1050x24 -nolisten tcp >"$TMP/xvfb.log" 2>&1 &
    XVFB_PID=$!
    for _ in $(seq 1 50); do
        if ! kill -0 "$XVFB_PID" 2>/dev/null; then
            break
        fi
        if [ -e "/tmp/.X11-unix/X$DISPLAY_NUM" ]; then
            # Settle recheck: a rival server that won this display number
            # between our scan and our start also creates this socket, and
            # our Xvfb may still be exiting. Ownership is proven only when
            # the display lock file names our PID (a slow-starting loser
            # is still alive, but its lock never lands).
            sleep 0.3
            LOCK_PID="$(tr -d ' \n' <"/tmp/.X${DISPLAY_NUM}-lock" 2>/dev/null || true)"
            if kill -0 "$XVFB_PID" 2>/dev/null && [ "$LOCK_PID" = "$XVFB_PID" ]; then
                XVFB_READY=1
            fi
            break
        fi
        sleep 0.2
    done
    [ -n "$XVFB_READY" ] && break
    stop_pid "$XVFB_PID"
    XVFB_PID=""
    DISPLAY_NUM=$((DISPLAY_NUM + 1))
done
[ -n "$XVFB_READY" ] || fail_with_log "Xvfb never came up on a free display" "$TMP/xvfb.log"

# Children only: the virtual display, and an isolated config dir so a saved
# window placement from the real desktop cannot move the captured window.
export DISPLAY=":$DISPLAY_NUM"
export XDG_CONFIG_HOME="$TMP/config"

"$APP_BIN" --no-update --demo "$DEMO" >"$TMP/app.log" 2>&1 &
APP_PID=$!

# Poll until a drawn frame exists, then deliver exactly that validated
# frame (probe.xwd) — not a second capture that could race the app dying.
START=$SECONDS
READY=""
while :; do
    kill -0 "$APP_PID" 2>/dev/null || fail_with_log "app exited before drawing a frame" "$TMP/app.log"
    kill -0 "$XVFB_PID" 2>/dev/null || fail_with_log "Xvfb exited during capture" "$TMP/xvfb.log"
    if xwd -root -silent -out "$TMP/probe.xwd" 2>/dev/null; then
        YMAX="$(ffmpeg -v info -i "$TMP/probe.xwd" -vf "signalstats,metadata=print:key=lavfi.signalstats.YMAX" -frames:v 1 -f null - 2>&1 \
            | sed -n 's/.*YMAX=\([0-9]*\).*/\1/p' | head -n 1)" || YMAX=""
        if [ -n "$YMAX" ] && [ "$YMAX" -gt "$YMAX_MIN" ]; then
            READY=1
            break
        fi
    fi
    [ $((SECONDS - START)) -ge "$WAIT" ] && break
    sleep 1
done
[ -n "$READY" ] || fail_with_log "no drawn frame within ${WAIT}s" "$TMP/app.log"

# Convert to a staged file in the output directory and publish only after
# every check passes, so --output never holds a partial conversion from
# this run, and the publish rename stays on one filesystem.
STAGED="$OUT_DIR/.capture-dashboard-$$.png"
ffmpeg -v error -y -i "$TMP/probe.xwd" -frames:v 1 "$STAGED" \
    || fail_with_log "ffmpeg conversion failed" "$TMP/app.log"

# Verify the staged file itself, not just the probe: PNG codec, exact
# dashboard size, and a non-blank frame.
PROBE_OUT="$(ffprobe -v error -select_streams v:0 -show_entries stream=codec_name,width,height -of csv=p=0 "$STAGED")" \
    || fail_with_log "ffprobe failed on the capture" "$TMP/app.log"
case "$PROBE_OUT" in
    png,1680,1050) ;;
    *) fail_with_log "unexpected capture (codec/size: $PROBE_OUT, want png,1680,1050)" "$TMP/app.log" ;;
esac
FINAL_YMAX="$(ffmpeg -v info -i "$STAGED" -vf "signalstats,metadata=print:key=lavfi.signalstats.YMAX" -frames:v 1 -f null - 2>&1 \
    | sed -n 's/.*YMAX=\([0-9]*\).*/\1/p' | head -n 1)" || FINAL_YMAX=""
if [ -z "$FINAL_YMAX" ] || ! [ "$FINAL_YMAX" -gt "$YMAX_MIN" ] 2>/dev/null; then
    fail_with_log "captured PNG is blank (YMAX=${FINAL_YMAX:-none})" "$TMP/app.log"
fi

mv "$STAGED" "$OUTPUT"
STAGED=""

echo "capture-dashboard: wrote $OUTPUT (${DEMO}, 1680x1050)"
