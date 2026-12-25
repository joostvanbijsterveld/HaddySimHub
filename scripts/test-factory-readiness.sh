#!/usr/bin/env bash
# Mock GitHub and verify daily low/medium readiness behavior.

set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

python3 - "$ROOT/scripts/sync-factory-readiness.sh" "$TMP" <<'PY'
import json, os, pathlib, subprocess, sys

helper, tmp = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
bindir, state_file, edits_file = tmp / "bin", tmp / "state.json", tmp / "edits.json"
bindir.mkdir()

gh = bindir / "gh"
gh.write_text(r"""#!/usr/bin/env python3
import json, os, re, sys
from pathlib import Path
sp, ep = Path(os.environ["MOCK_STATE"]), Path(os.environ["MOCK_EDITS"])
s, a = json.loads(sp.read_text()), sys.argv[1:]
m = os.environ.get("MOCK_MODE", "normal")
def save(): sp.write_text(json.dumps(s))
def pages(items, flag, mode):
    return [[], items] if mode == flag and "--paginate" in a else [items]
if a[:2] == ["repo", "view"]:
    if m == "repo-fail": sys.exit(1)
    print("owner/repo")
elif a[0] == "api":
    url = next(x for x in a if x.startswith("repos/"))
    if url.endswith("/issues?state=open&per_page=100"):
        if m == "issue-list-fail": sys.exit(1)
        if m == "parse-fail": print("not-json"); sys.exit()
        if m == "large-issue-list":
            large = [{"number":n,"title":"x"*64,"labels":[{"name":"risk:high"}]} for n in range(3000)]
            print(json.dumps([large, s["issues"]]))
        else:
            print(json.dumps(pages(s["issues"], "issue-page2", m)))
    elif url.endswith("/pulls?state=open&per_page=100"):
        s["pr_calls"] = s.get("pr_calls", 0) + 1
        save()
        if m == "pr-list-fail" or (m == "pr-recheck-fail" and s["pr_calls"] == 2): sys.exit(1)
        if m == "pr-parse-fail" or (m == "pr-recheck-parse-fail" and s["pr_calls"] == 2):
            print("not-json"); sys.exit()
        pulls = s["pulls"]
        if m == "pr-race" and not s.get("race_added"):
            s["pulls"] = [{"title": "Concurrent", "body": "Fixes #40"}]
            s["race_added"] = True
            save()
        print(json.dumps(pages(pulls, "pr-page2", m)))
    elif (match := re.search(r"/issues/(\d+)/dependencies/blocked_by$", url)):
        n = int(match[1])
        calls = s.setdefault("blocker_calls", {})
        calls[str(n)] = calls.get(str(n), 0) + 1
        save()
        if n == 30 or (n == 32 and calls[str(n)] > 1): sys.exit(1)
        if n == 52 and m == "blocker-page2" and "--paginate" in a: print("open ")
        elif n == 9 and calls[str(n)] > 1: print("open ")
        else:
            for b in next(i for i in s["issues"] if i["number"] == n).get("blockers", []):
                print(b["state"], b.get("state_reason", ""))
    else:
        n = int(re.search(r"/issues/(\d+)$", url)[1])
        calls = s.setdefault("issue_calls", {})
        calls[str(n)] = calls.get(str(n), 0) + 1
        save()
        if (n == 21 and calls[str(n)] == 1) or (n == 31 and calls[str(n)] > 1): sys.exit(1)
        i = next((x for x in s["issues"] if x["number"] == n), {"number":n,"state":"open","labels":[]})
        i = dict(i)
        if n == 33 and calls[str(n)] > 1: i["state"] = "closed"
        if n == 34 and calls[str(n)] > 1: i["labels"] = i["labels"] + [{"name":"needs-human"}]
        print(json.dumps(i))
elif a[:2] == ["issue", "edit"]:
    n = int(a[2])
    writes = s.setdefault("writes", {})
    writes[str(n)] = writes.get(str(n), 0) + 1
    save()
    if n == 20 and writes[str(n)] == 1: sys.exit(1)
    i = next(x for x in s["issues"] if x["number"] == n)
    names = [x["name"] for x in i["labels"]]
    if a[-1] not in names: names.append(a[-1])
    i["labels"] = [{"name": x} for x in names]
    save()
    edits = json.loads(ep.read_text())
    edits.append(n)
    ep.write_text(json.dumps(edits))
else: sys.exit(2)
""")
gh.chmod(0o755)
env = os.environ | {"PATH": f"{bindir}:{os.environ['PATH']}",
                    "MOCK_STATE": str(state_file), "MOCK_EDITS": str(edits_file)}

def issue(n, labels, blockers=()):
    return {"number": n, "state": "open", "labels": [{"name": x} for x in labels],
            "blockers": list(blockers)}

def reset(items, pulls=(), mode="normal"):
    state_file.write_text(json.dumps({"issues": items, "pulls": list(pulls)}))
    edits_file.write_text("[]")
    env["MOCK_MODE"] = mode

def run():
    return subprocess.run([str(helper)], env=env, text=True, capture_output=True)

items = [issue(1, ["risk:low"]), issue(2, ["risk:medium"], [{"state":"closed","state_reason":"completed"}]),
         issue(3, ["risk:low"], [{"state":"open"}]), issue(4, ["risk:low"], [{"state":"closed","state_reason":"not_planned"}]),
         issue(5, ["risk:low","needs-human"]), issue(6, ["risk:low"]), issue(7, ["risk:low","risk:medium"]),
          issue(8, ["risk:high"]), issue(9, ["risk:low"], [{"state":"closed","state_reason":"completed"}]),
          issue(10, ["risk:low","ready"]), issue(11, ["ready"]), issue(12, ["risk:unknown"]),
          issue(13, ["risk:low","risk:unknown"]),
         *[issue(n, ["risk:low"]) for n in (20,21,30,31,32,33,34)]]
reset(items, [{"title":"Work","body":"fIxEs #6"}])
r = run()
state, edits = json.loads(state_file.read_text()), json.loads(edits_file.read_text())
labels = {i["number"]:[x["name"] for x in i["labels"]] for i in state["issues"]}
checks = {
    "eligible low/medium issues are promoted": {1,2} <= set(edits),
    "risk, blocker, needs-human and PR gates exclude candidates": not ({3,4,5,6,7,8,11,12,13} & set(edits)),
    "existing ready labels remain untouched": labels[10].count("ready") == 1,
    "reopened blockers and changed issue state prevent promotion": not ({9,33,34} & set(edits)),
    "read, blocker and write failures are logged": r.returncode != 0 and all(x in r.stdout for x in (
        "could not promote issue #20", "could not read issue #21", "could not read blockers for issue #30",
        "could not re-read issue #31", "could not re-read blockers for issue #32")),
}
for mode, message in (("repo-fail","repository slug"), ("issue-list-fail","list open issues"),
                      ("pr-list-fail","list open pull requests"), ("parse-fail","parse the open issue list"),
                      ("pr-parse-fail","parse the open pull request list")):
    reset([issue(1,["risk:low"])], mode=mode)
    failed = run()
    checks[f"{mode} is reported"] = failed.returncode != 0 and message in failed.stdout

reset(items, [{"title":"Work","body":"fIxEs #6"}])
run()
env["MOCK_MODE"] = "normal"
retry = run()
checks["a later scan retries transient issue and label writes"] = {20,21} <= set(json.loads(edits_file.read_text()))

reset([issue(9000,["risk:low"])], mode="large-issue-list")
large = run()
checks["a large paginated issue response is parsed without argv overflow"] = (
    large.returncode == 0 and json.loads(edits_file.read_text()) == [9000]
)

for mode, n, pulls in (("issue-page2",50,[]), ("pr-page2",51,[{"title":"Work","body":"Fixes #51"}]),
                       ("blocker-page2",52,[])):
    reset([issue(n,["risk:low"])], pulls, mode)
    page = run()
    promoted = n in json.loads(edits_file.read_text())
    checks[f"{mode} uses later-page data"] = page.returncode == 0 and promoted == (mode == "issue-page2")

for mode in ("pr-recheck-fail","pr-recheck-parse-fail"):
    reset([issue(45,["risk:low"]),issue(46,["risk:low"])], mode=mode)
    result = run()
    text = "could not re-read open pull requests" if mode == "pr-recheck-fail" else "could not parse open pull requests"
    checks[f"{mode} skips one candidate and continues"] = result.returncode != 0 and text in result.stdout and json.loads(edits_file.read_text()) == [46]

reset([issue(40,["risk:low"])], mode="pr-race")
race = run()
checks["a PR opened before the label write prevents promotion"] = race.returncode == 0 and not json.loads(edits_file.read_text())

for name, passed in checks.items():
    print(f"{'PASS' if passed else 'FAIL'}: {name}")
if not all(checks.values()):
    print(r.stdout, file=sys.stderr)
    print(r.stderr, file=sys.stderr)
    sys.exit(1)
print("test-factory-readiness: all checks passed")
PY
