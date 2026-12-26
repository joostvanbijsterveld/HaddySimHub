#!/usr/bin/env bash
# Verify the area labels assigned by the GitHub issue forms.

set -euo pipefail

ROOT="$(cd -- "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TEMPLATES="$ROOT/.github/ISSUE_TEMPLATE"
FAILURES=0

pass() {
    printf 'PASS: %s\n' "$1"
}

fail() {
    printf 'FAIL: %s\n' "$1" >&2
    FAILURES=$((FAILURES + 1))
}

check_form() {
    local file="$1" name="$2" expected_labels="$3" behavior="$4"
    local labels

    if [ ! -f "$TEMPLATES/$file" ]; then
        fail "$behavior (missing $file)"
        return
    fi

    if ! grep -Fxq "name: $name" "$TEMPLATES/$file"; then
        fail "$behavior (unexpected form name)"
        return
    fi

    labels="$(awk '
        /^labels:/ { in_labels = 1; next }
        /^body:/ { in_labels = 0 }
        in_labels && /^  - / { sub(/^  - /, ""); print }
    ' "$TEMPLATES/$file")"
    if [ "$labels" = "$expected_labels" ]; then
        pass "$behavior"
    else
        fail "$behavior (labels were: ${labels//$'\n'/, })"
    fi
}

check_form "app-bug.yml" "App bug report" $'bug\narea:app' \
    "App bug form applies bug and area:app labels"
check_form "factory-bug.yml" "Factory bug report" $'bug\narea:factory' \
    "Factory bug form applies bug and area:factory labels"
check_form "app-change.yml" "App change" "area:app" \
    "App change form applies area:app only"
check_form "factory-change.yml" "Factory change" "area:factory" \
    "Factory change form applies area:factory only"

template_count="$(find "$TEMPLATES" -maxdepth 1 -type f -name '*.yml' ! -name config.yml | wc -l)"
if [ "$template_count" -eq 4 ] &&
    [ ! -e "$TEMPLATES/bug.yml" ] &&
    [ ! -e "$TEMPLATES/change.yml" ]; then
    pass "Exactly four area-specific forms replace the generic forms"
else
    fail "Exactly four area-specific forms replace the generic forms (found $template_count)"
fi

skill="$ROOT/.opencode/skills/create-issue/SKILL.md"
if grep -Fq 'Every issue gets exactly one area label' "$skill" &&
    grep -Fq 'Choose `area:app` when the primary outcome changes the end-user app, such as game support, telemetry, dashboards or coaching behavior.' "$skill" &&
    grep -Fq 'Choose `area:factory` when the primary outcome changes issue intake or factory tooling, such as issue forms, skills, agents, scripts or workflow docs.' "$skill"; then
    pass "Agent workflow maps app and factory outcomes to their area labels"
else
    fail "Agent workflow maps app and factory outcomes to their area labels"
fi

create_command="$(grep -F 'gh issue create --title' "$skill" || true)"
label_arg_count="$(awk '{ count += gsub(/--label/, "") } END { print count }' <<<"$create_command")"
expected_label_args='--label <chosen area label> [--label bug] [--label ready] [--label risk:<level>]'
if [[ "$create_command" == *"$expected_label_args"* ]] &&
    [ "$label_arg_count" -eq 4 ] &&
    grep -Fq -- '- Labels: <area:app | area:factory> [bug] [ready] [risk:*]' "$skill"; then
    pass "Agent issue creation passes one area label alongside optional labels"
else
    fail "Agent issue creation passes one area label alongside optional labels"
fi

if [ "$FAILURES" -gt 0 ]; then
    printf 'test-issue-area-labels: %d failure(s)\n' "$FAILURES" >&2
    exit 1
fi

printf 'test-issue-area-labels: all checks passed\n'
