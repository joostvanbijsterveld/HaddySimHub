#!/usr/bin/env bash
# Self-test for capture-dashboard.sh. Run after changing the capture script
# (the land skill's screenshots procedure says so):
#   scripts/test-capture-dashboard.sh
# Covers argument/tool failures, the stub-driven failure paths (app dies,
# frame never drawn, TERM during the poll), a forced ffprobe mismatch, and
# prose pins for the ship/land/daily texts — each asserting exit code,
# message, no-PNG and no-leftover-process outcomes. The happy path uses
# CAPTURE_TEST_BIN or an already-built target/debug/HaddySimHub in this
# tree (building one here would take minutes; land/ship runs already
# build it) and is reported as skipped when neither exists. Cases needing
# Xvfb/xwd/ffmpeg are skipped when those tools are not installed.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CAPTURE="$ROOT/scripts/capture-dashboard.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
FAILURES=0
SKIPPED=""

pass() { echo "PASS: $1"; }
fail() { echo "FAIL: $1" >&2; FAILURES=$((FAILURES + 1)); }
skip() { echo "SKIP: $1"; SKIPPED="$SKIPPED $1"; }

expect_rc() { # <name> <want-rc> <got-rc>
    if [ "$2" = "$3" ]; then pass "$1 (rc=$3)"; else fail "$1 (want rc=$2, got rc=$3)"; fi
}

no_png() { # <name> <file...>
    local name="$1"; shift
    local f
    for f in "$@"; do
        [ ! -e "$f" ] || { fail "$name left a file at $f"; return; }
    done
    pass "$name left no output file"
}

xvfb_snapshot() {
    if command -v pgrep >/dev/null 2>&1; then
        pgrep -x Xvfb | sort | tr '\n' ' '
    else
        echo "nopgrep"
    fi
}

# 1. Syntax of both shell entry points.
if bash -n "$CAPTURE" && bash -n "$ROOT/scripts/daily-factory.sh"; then
    pass "bash -n on capture-dashboard.sh and daily-factory.sh"
else
    fail "bash -n on capture-dashboard.sh and daily-factory.sh"
fi

# 2. --help.
OUT="$($CAPTURE --help 2>&1)"; RC=$?
expect_rc "--help exits 0" 0 "$RC"
case "$OUT" in *Usage:*) pass "--help prints usage" ;; *) fail "--help prints usage" ;; esac

# 3. Usage errors exit 2 and write nothing.
usage_case() { # <args...>
    # Prime a sentinel at the --output target (when the args name one):
    # once --output is parsed the script must clear it, so no failure
    # leaves a stale shot behind.
    local prime="" prev=""
    for a in "$@"; do
        [ "$prev" = "--output" ] && prime="$a"
        prev="$a"
    done
    if [ -n "$prime" ]; then printf 'sentinel\n' >"$prime"; fi
    $CAPTURE "$@" >/dev/null 2>"$TMP/stderr"; RC=$?
    expect_rc "usage error: $*" 2 "$RC"
    if [ -n "$prime" ]; then no_png "usage error (primed): $*" "$prime"; fi
}
usage_case
usage_case --demo
usage_case --demo bogus --output "$TMP/x.png"
usage_case --demo race
usage_case --demo race --output "$TMP/x.jpg"
usage_case --demo race --output "$TMP/x.png" --wait 0
usage_case --demo race --output "$TMP/x.png" --wait 9999
usage_case --demo race --output "$TMP/x.png" --wait abc
usage_case --bogus

# 4. Missing tools: every tool in the check loop, via dummy-presence shims.
#    Each shim holds bash plus presence-only dummies for the other tools,
#    so the named missing tool is the only absence. Also pins that every
#    valid demo kind reaches the tool check (an invalid kind would fail
#    earlier naming --demo instead).
make_shim() { # <dir> <present-tools...>
    local dir="$1"; shift
    mkdir -p "$dir"
    # bash for the shebang, rm for the script's parse-time output clearing
    # (which runs before the tool check) — the rest are presence dummies.
    ln -s "$(command -v bash)" "$dir/bash"
    ln -s "$(command -v rm)" "$dir/rm"
    local t
    for t in "$@"; do
        printf '#!/bin/bash\nexit 0\n' >"$dir/$t"
        chmod +x "$dir/$t"
    done
}
ALL_TOOLS="Xvfb xwd ffmpeg ffprobe"
for missing in $ALL_TOOLS; do
    present=""
    for t in $ALL_TOOLS; do [ "$t" = "$missing" ] || present="$present $t"; done
    make_shim "$TMP/shim-no-$missing" $present
    printf 'sentinel\n' >"$TMP/x.png"
    OUT="$(env -i PATH="$TMP/shim-no-$missing" HOME="$TMP" bash "$CAPTURE" --demo race --output "$TMP/x.png" 2>&1)"; RC=$?
    expect_rc "missing $missing exits 2" 2 "$RC"
    case "$OUT" in
        *"missing tool '$missing'"*"apt-get install"*) pass "missing $missing message names tool and install command" ;;
        *) fail "missing $missing message (got: $OUT)" ;;
    esac
    no_png "missing $missing" "$TMP/x.png"
done
for kind in race rally truck flight; do
    OUT="$(env -i PATH="$TMP/shim-no-Xvfb" HOME="$TMP" bash "$CAPTURE" --demo "$kind" --output "$TMP/x.png" 2>&1)"; RC=$?
    case "$OUT" in
        *"missing tool 'Xvfb'"*) pass "demo kind $kind accepted (reaches tool check)" ;;
        *) fail "demo kind $kind rejected early (got: $OUT)" ;;
    esac
done

# 5. Prose pins: the texts that route captures must keep saying so, in the
#    right place (the daily bullet inside build_prompt's heredoc).
prose_check() { # <name> <command...>
    local name="$1"; shift
    if "$@" >/dev/null 2>&1; then pass "$name"; else fail "$name"; fi
}
prose_check "daily prompt heredoc carries the capture bullet" \
    bash -c "awk '/^build_prompt/,/^EOF\$/' '$ROOT/scripts/daily-factory.sh' | grep -q capture-dashboard"
prose_check "ship phase 4 names the capture script and failure behaviour" \
    bash -c "sed -n '/Dashboard check/,/Land.*run .land./p' '$ROOT/.opencode/skills/ship/SKILL.md' | grep -q capture-dashboard && sed -n '/Dashboard check/,/Land.*run .land./p' '$ROOT/.opencode/skills/ship/SKILL.md' | grep -q 'not captured'"
prose_check "land names gh --attach and Not captured fallback" \
    bash -c "grep -q -- '--attach' '$ROOT/.opencode/skills/land/SKILL.md' && grep -q '^## Screenshots' '$ROOT/.opencode/skills/land/SKILL.md' && grep -q 'Not captured' '$ROOT/.opencode/skills/land/SKILL.md' && ! grep -q 'pr-<pr>-evidence' '$ROOT/.opencode/skills/land/SKILL.md'"
prose_check "PR template names --attach and the fallback" \
    bash -c "grep -q -- '--attach' '$ROOT/.github/pull_request_template.md' && grep -q '^## Screenshots' '$ROOT/.github/pull_request_template.md' && grep -q 'Not captured' '$ROOT/.github/pull_request_template.md' && ! grep -q 'pr-<pr>-evidence' '$ROOT/.github/pull_request_template.md'"
prose_check "AGENTS.md names the capture prerequisites" \
    bash -c "grep -q 'xvfb x11-apps ffmpeg' '$ROOT/AGENTS.md' && grep -q 'libxkbcommon-x11-0' '$ROOT/AGENTS.md'"
prose_check "daily prompt heredoc carries merge-base and attach wording" \
    bash -c "awk '/^build_prompt/,/^EOF\$/' '$ROOT/scripts/daily-factory.sh' | grep -q 'merge-base' && awk '/^build_prompt/,/^EOF\$/' '$ROOT/scripts/daily-factory.sh' | grep -q -- '--attach'"
prose_check "factory.md names the capture script" \
    bash -c "grep -q capture-dashboard '$ROOT/docs/factory.md'"

# 6. Stub-driven failure paths plus signal/build failures (need real tools).
HAPPY_BIN="${CAPTURE_TEST_BIN:-$ROOT/target/debug/HaddySimHub}"
if command -v Xvfb >/dev/null && command -v xwd >/dev/null && command -v ffmpeg >/dev/null && command -v ffprobe >/dev/null; then
    XVFB_BEFORE="$(xvfb_snapshot)"

    cat >"$TMP/stub-dies" <<'EOF'
#!/usr/bin/env bash
echo "stub: refusing to run" >&2
exit 3
EOF
    chmod +x "$TMP/stub-dies"
    rm -f "$TMP/x.png"
    OUT="$(env -u DISPLAY $CAPTURE --demo race --bin "$TMP/stub-dies" --output "$TMP/x.png" 2>&1)"; RC=$?
    expect_rc "app-dies stub exits 1" 1 "$RC"
    case "$OUT" in *"app exited before drawing"*) pass "app-dies message" ;; *) fail "app-dies message (got: $OUT)" ;; esac
    case "$OUT" in *"stub: refusing to run"*) pass "app-dies failure tails the app log" ;; *) fail "app-dies log tail missing (got: $OUT)" ;; esac
    no_png "app-dies stub" "$TMP/x.png"

    printf 'not a binary\n' >"$TMP/not-exec"
    OUT="$($CAPTURE --demo race --bin "$TMP/not-exec" --output "$TMP/x.png" 2>&1)"; RC=$?
    expect_rc "non-executable --bin exits 1" 1 "$RC"
    no_png "non-executable --bin" "$TMP/x.png"

    OUT="$($CAPTURE --demo race --dir "$TMP/no-such-dir" --output "$TMP/x.png" 2>&1)"; RC=$?
    expect_rc "build in missing --dir exits 1" 1 "$RC"
    case "$OUT" in *"cargo build failed"*) pass "build-failure message" ;; *) fail "build-failure message (got: $OUT)" ;; esac
    no_png "build failure" "$TMP/x.png"

    cat >"$TMP/stub-sleeps" <<'EOF'
#!/usr/bin/env bash
echo $$ >"$STUB_PIDFILE"
exec sleep 60
EOF
    chmod +x "$TMP/stub-sleeps"

    rm -f "$TMP/x.png" "$TMP/stub.pid"
    START=$SECONDS
    OUT="$(STUB_PIDFILE="$TMP/stub.pid" $CAPTURE --demo race --bin "$TMP/stub-sleeps" --output "$TMP/x.png" --wait 2 2>&1)"; RC=$?
    expect_rc "blank-frame stub exits 1" 1 "$RC"
    case "$OUT" in *"no drawn frame within 2s"*) pass "blank-frame message" ;; *) fail "blank-frame message (got: $OUT)" ;; esac
    no_png "blank-frame stub" "$TMP/x.png"
    [ $((SECONDS - START)) -lt 30 ] || fail "blank-frame stub took too long ($((SECONDS - START))s)"
    if [ -s "$TMP/stub.pid" ] && kill -0 "$(cat "$TMP/stub.pid")" 2>/dev/null; then
        fail "blank-frame stub process still running"
    else
        pass "blank-frame stub process cleaned up"
    fi

    # TERM during the poll: exit 143, stub reaped, no PNG.
    rm -f "$TMP/x.png" "$TMP/stub.pid"
    STUB_PIDFILE="$TMP/stub.pid" "$CAPTURE" --demo race --bin "$TMP/stub-sleeps" --output "$TMP/x.png" --wait 30 >"$TMP/term.log" 2>&1 &
    SCRIPT_PID=$!
    for _ in $(seq 1 50); do [ -s "$TMP/stub.pid" ] && break; sleep 0.2; done
    kill -TERM "$SCRIPT_PID" 2>/dev/null
    wait "$SCRIPT_PID"; RC=$?
    expect_rc "TERM during poll exits 143" 143 "$RC"
    no_png "TERM during poll" "$TMP/x.png"
    if [ -s "$TMP/stub.pid" ] && kill -0 "$(cat "$TMP/stub.pid")" 2>/dev/null; then
        fail "TERM left the stub app running"
        kill -9 "$(cat "$TMP/stub.pid")" 2>/dev/null
    else
        pass "TERM cleaned up the stub app"
    fi

    if [ "$(xvfb_snapshot)" = "$XVFB_BEFORE" ]; then
        pass "no Xvfb left behind by failure paths"
    else
        fail "Xvfb processes changed across failure paths (before:[$XVFB_BEFORE] after:[$(xvfb_snapshot)])"
    fi
else
    skip "stub/signal/build failure cases (Xvfb/xwd/ffmpeg not installed)"
fi

# 7. Happy path with a real binary (auto-detected or CAPTURE_TEST_BIN),
#    including a bogus ambient DISPLAY, a nested output path, an occupied
#    :99, the --dir build wiring via a fake cargo, and leftover checks
#    (processes and temp dirs) after success.
TOOLS_OK=1
for t in Xvfb xwd ffmpeg ffprobe; do command -v "$t" >/dev/null 2>&1 || TOOLS_OK=0; done
if [ -x "$HAPPY_BIN" ] && [ "$TOOLS_OK" = 1 ]; then
    XVFB_BEFORE="$(xvfb_snapshot)"
    TMPDIRS_BEFORE="$(ls -d /tmp/tmp.* 2>/dev/null | sort)"
    rm -rf "$TMP/nested"
    OUT="$(DISPLAY=:99999 $CAPTURE --demo race --bin "$HAPPY_BIN" --output "$TMP/nested/deep/happy.png" 2>&1)"; RC=$?
    expect_rc "happy path exits 0" 0 "$RC"
    DIMS="$(ffprobe -v error -select_streams v:0 -show_entries stream=codec_name,width,height -of csv=p=0 "$TMP/nested/deep/happy.png" 2>/dev/null)"
    if [ "$DIMS" = "png,1680,1050" ]; then pass "happy path PNG is png,1680,1050"; else fail "happy path PNG probe (got: $DIMS)"; fi

    # Occupied :99 — the script must move to the next free display.
    if [ ! -e /tmp/.X11-unix/X99 ]; then
        Xvfb :99 -screen 0 800x600x24 -nolisten tcp >"$TMP/dummy99.log" 2>&1 &
        DUMMY_PID=$!
        for _ in $(seq 1 25); do [ -e /tmp/.X11-unix/X99 ] && break; sleep 0.2; done
        OUT="$($CAPTURE --demo race --bin "$HAPPY_BIN" --output "$TMP/occupied.png" 2>&1)"; RC=$?
        expect_rc "occupied :99 still captures" 0 "$RC"
        kill "$DUMMY_PID" 2>/dev/null; wait "$DUMMY_PID" 2>/dev/null
    else
        skip "occupied :99 case (:99 already in use)"
    fi

    # --dir wiring: a fake cargo records its cwd/argv and installs a
    # wrapper app that records its own argv before exec'ing the real one.
    FAKE="$TMP/fakedir"; mkdir -p "$FAKE" "$TMP/fakebin"
    cat >"$TMP/fakebin/cargo" <<'EOF'
#!/bin/bash
echo "$PWD|$*" >>"$CARGO_ARGV_LOG"
mkdir -p target/debug
{
    printf '#!/bin/bash\n'
    printf 'echo "$@" >>"%s"\n' "$APP_ARGV_LOG"
    printf 'exec "%s" "$@"\n' "$REAL_BIN"
} >target/debug/HaddySimHub
chmod +x target/debug/HaddySimHub
EOF
    chmod +x "$TMP/fakebin/cargo"
    rm -f "$TMP/cargo-argv.log" "$TMP/app-argv.log"
    OUT="$(PATH="$TMP/fakebin:$PATH" CARGO_ARGV_LOG="$TMP/cargo-argv.log" APP_ARGV_LOG="$TMP/app-argv.log" REAL_BIN="$HAPPY_BIN" $CAPTURE --demo truck --dir "$FAKE" --output "$TMP/wiring.png" 2>&1)"; RC=$?
    expect_rc "--dir fake-cargo capture exits 0" 0 "$RC"
    if grep -Fxq "$FAKE|build -p simhub-app --locked" "$TMP/cargo-argv.log" 2>/dev/null; then
        pass "fake cargo ran in --dir with the build argv"
    else
        fail "fake cargo argv/cwd (log: $(cat "$TMP/cargo-argv.log" 2>/dev/null))"
    fi
    if grep -Fxq -- "--no-update --demo truck" "$TMP/app-argv.log" 2>/dev/null; then
        pass "app launched with --no-update --demo truck"
    else
        fail "app argv (log: $(cat "$TMP/app-argv.log" 2>/dev/null))"
    fi

    if [ "$(xvfb_snapshot)" = "$XVFB_BEFORE" ]; then
        pass "no Xvfb left behind by the happy path"
    else
        fail "Xvfb processes changed across the happy path"
    fi
    if [ "$(ls -d /tmp/tmp.* 2>/dev/null | sort)" = "$TMPDIRS_BEFORE" ]; then
        pass "no capture temp dir left behind"
    else
        fail "temp dirs changed across the happy path"
    fi

    # 8. Forced ffprobe mismatch: exit 1 and no published PNG.
    mkdir -p "$TMP/shim-badprobe"
    for t in Xvfb xwd ffmpeg; do ln -sf "$(command -v "$t")" "$TMP/shim-badprobe/$t"; done
    printf '#!/bin/bash\necho "png,800,600"\n' >"$TMP/shim-badprobe/ffprobe"
    chmod +x "$TMP/shim-badprobe/ffprobe"
    ln -sf "$(command -v bash)" "$TMP/shim-badprobe/bash"
    rm -f "$TMP/x.png"
    OUT="$(PATH="$TMP/shim-badprobe:$PATH" $CAPTURE --demo race --bin "$HAPPY_BIN" --output "$TMP/x.png" 2>&1)"; RC=$?
    expect_rc "ffprobe mismatch exits 1" 1 "$RC"
    no_png "ffprobe mismatch" "$TMP/x.png"
else
    skip "happy path (needs CAPTURE_TEST_BIN or a built target/debug/HaddySimHub, plus Xvfb/xwd/ffmpeg/ffprobe)"
    skip "ffprobe mismatch case (needs the happy-path binary)"
fi

if [ "$FAILURES" -gt 0 ]; then
    echo "test-capture-dashboard: $FAILURES failure(s)" >&2
    exit 1
fi
if [ -n "$SKIPPED" ]; then
    echo "test-capture-dashboard: all executed checks passed; skipped:$SKIPPED"
else
    echo "test-capture-dashboard: all checks passed"
fi
