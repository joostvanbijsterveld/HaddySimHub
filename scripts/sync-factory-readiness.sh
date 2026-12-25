#!/usr/bin/env bash
# Add `ready` to eligible low- and medium-risk issues before queue selection.

set -uo pipefail

warn() {
    printf 'WARNING: %s\n' "$*"
    HAD_FAILURE=1
}

labels_from_issue() {
    python3 -c 'import json,sys; print("\n".join(x["name"] for x in json.load(sys.stdin).get("labels", [])))'
}

is_eligible() {
    local issue="$1" labels risk_labels risk_count risk
    labels="$(printf '%s' "$issue" | labels_from_issue)" || return 1
    risk_labels="$(grep '^risk:' <<<"$labels" || true)"
    risk_count="$(grep -c . <<<"$risk_labels" || true)"
    risk="$(printf '%s\n' "$risk_labels" | head -n 1)"
    [ "$(printf '%s' "$issue" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("state", ""))')" = "open" ] &&
        [ "$risk_count" -eq 1 ] &&
        { [ "$risk" = "risk:low" ] || [ "$risk" = "risk:medium" ]; } &&
        ! grep -Fxq ready <<<"$labels" &&
        ! grep -Fxq needs-human <<<"$labels"
}

blockers_are_complete() {
    local blockers="$1" state reason
    while IFS=' ' read -r state reason; do
        [ -n "${state:-}" ] || continue
        [ "$state" = "closed" ] && [ "${reason:-}" = "completed" ] || return 1
    done <<<"$blockers"
}

open_fixes() {
    python3 -c '
import json, re, sys
for page in json.load(sys.stdin):
    for pull in page:
        text = (pull.get("body") or "") + " " + (pull.get("title") or "")
        for match in re.finditer(r"fixes\s+#(\d+)\b", text, re.I):
            print(match.group(1))
'
}

REPO_SLUG="$(gh repo view --json nameWithOwner -q .nameWithOwner 2>/dev/null)" || {
    printf 'ERROR: could not determine the repository slug\n'
    exit 1
}
ISSUES_JSON="$(gh api --paginate --slurp "repos/${REPO_SLUG}/issues?state=open&per_page=100" 2>/dev/null)" || {
    printf 'ERROR: could not list open issues\n'
    exit 1
}
PULL_REQUESTS_JSON="$(gh api --paginate --slurp "repos/${REPO_SLUG}/pulls?state=open&per_page=100" 2>/dev/null)" || {
    printf 'ERROR: could not list open pull requests\n'
    exit 1
}
ISSUE_NUMBERS="$(printf "%s" "$ISSUES_JSON" | python3 -c '
import json, sys
for page in json.load(sys.stdin):
    for issue in page:
        if "pull_request" in issue:
            continue
        names = [label["name"] for label in issue.get("labels", [])]
        if "risk:low" in names or "risk:medium" in names:
            print(issue["number"])
')" || {
    printf 'ERROR: could not parse the open issue list\n'
    exit 1
}
OPEN_FIXES="$(printf '%s' "$PULL_REQUESTS_JSON" | open_fixes)" || {
    printf 'ERROR: could not parse the open pull request list\n'
    exit 1
}

HAD_FAILURE=0
while IFS= read -r issue_number; do
    [ -n "$issue_number" ] || continue
    issue="$(gh api "repos/${REPO_SLUG}/issues/$issue_number" 2>/dev/null)" || {
        warn "could not read issue #$issue_number; skipping it"
        continue
    }
    is_eligible "$issue" || continue
    grep -Fxq "$issue_number" <<<"$OPEN_FIXES" && continue

    blockers="$(gh api --paginate "repos/${REPO_SLUG}/issues/$issue_number/dependencies/blocked_by" \
        --jq '.[] | "\(.state) \(.state_reason // "")"' 2>/dev/null)" || {
        warn "could not read blockers for issue #$issue_number; skipping it"
        continue
    }
    blockers_are_complete "$blockers" || continue

    # Recheck mutable issue, blocker, and PR state immediately before writing.
    # GitHub has no conditional label edit, so a last-moment state change remains a race.
    current_issue="$(gh api "repos/${REPO_SLUG}/issues/$issue_number" 2>/dev/null)" || {
        warn "could not re-read issue #$issue_number before promotion"
        continue
    }
    is_eligible "$current_issue" || continue
    current_blockers="$(gh api --paginate "repos/${REPO_SLUG}/issues/$issue_number/dependencies/blocked_by" \
        --jq '.[] | "\(.state) \(.state_reason // "")"' 2>/dev/null)" || {
        warn "could not re-read blockers for issue #$issue_number before promotion"
        continue
    }
    blockers_are_complete "$current_blockers" || continue

    current_prs="$(gh api --paginate --slurp "repos/${REPO_SLUG}/pulls?state=open&per_page=100" 2>/dev/null)" || {
        warn "could not re-read open pull requests before promoting issue #$issue_number"
        continue
    }
    current_open_fixes="$(printf '%s' "$current_prs" | open_fixes)" || {
        warn "could not parse open pull requests before promoting issue #$issue_number"
        continue
    }
    grep -Fxq "$issue_number" <<<"$current_open_fixes" && continue

    if gh issue edit "$issue_number" --add-label ready >/dev/null 2>&1; then
        printf 'Issue #%s is eligible and promoted to ready.\n' "$issue_number"
    else
        warn "could not promote issue #$issue_number to ready"
    fi
done <<<"$ISSUE_NUMBERS"

exit "$HAD_FAILURE"
