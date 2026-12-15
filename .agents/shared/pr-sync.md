# PR sync: stay current with the base branch and the PR body

Shared by `land` and `watch-pr`. Every push of a PR branch — first push,
fix commit, bot-PR fix, base merge — goes through both halves below, in
order, and lands as one push of the finished head. Never push first and
sync afterwards: an intermediate head costs a CI run on a state that is
already superseded, and leaves a window where the PR body describes a
head that is no longer current. Merging the base *into* the branch is
not merging the PR; landing the PR stays with `land` step 5, and only
there.

## Before the push: merge the base branch when behind

1. **Fetch the base:** `git fetch origin <default-branch>`.
2. **Behind?** `git rev-list --count HEAD..origin/<default-branch>` > 0
   means behind. (`gh`'s `mergeStateStatus: BEHIND` is the same fact seen
   from GitHub; the local fetch decides when you push locally.)
3. **Not behind → push as planned.** No merge, no empty merge commit.
4. **Behind → merge locally, before pushing:**
   - Commit the change you are about to push first, so the tree is clean.
     Never `git stash` across worktrees.
   - `git merge --no-edit origin/<default-branch>` — merge, never rebase:
     a rebase rewrites pushed commits and needs a force-push, which both
     skills forbid.
   - **Conflicts → stop, push nothing** (neither your commit nor a partial
     merge), show the conflicts and ask. In `watch-pr` this is the
     merge-conflict item of step 3; in `land` it stops the skill before
     the push, with the local commit kept.
   - **Clean merge → re-run the checks for the pushed head.** Results from
     before the merge describe a tree that no longer exists; they do not
     count, and they do not go in the PR body. What runs is what the
     pushing skill requires (`land` step 1).
5. On a bot PR, `watch-pr` step 0's remote-head check (the bot may have
   moved the branch) runs before this merge.

## After the push: the PR body matches the pushed head

Always — after every push above, and after any other head change you
caused (`gh pr update-branch`, below):

1. **Read the current body:** `gh pr view <n> --json body,title`. That is
   the starting point, including edits made on GitHub since you last saw
   it. Never overwrite it from a local draft you have not reconciled
   against it.
2. **Read the whole body against the pushed head:** the diff against the
   base (`git diff <default-branch>...HEAD`), the commits just pushed,
   and the checks run on this head.
3. **Rewrite stale parts in place — never append the new state next to
   the old.** Stale means: a claim the diff no longer supports (scope
   removed or changed by a later fix or by the base merge), a "Verified"
   result from an earlier head, or one not run on this head, a decision
   or open question a later commit settled. Embedded before/after
   screenshots go stale the same way when the fix, the base merge, or an
   `update-branch` touched dashboard/window files after they were
   captured: recapture them per the `land` skill's screenshots procedure
   (or replace the section with "Not captured: <reason>").
4. **Apply with `gh pr edit <n> --body-file …`, without asking** — the
   pre-agreed exception (`land` step 4, `watch-pr` goal). Nothing stale
   → leave the body untouched. Either way, report which: "PR body
   updated: <what>" or "PR body already matches head".

No PR yet (`land`'s first push) → the same re-read decides the body you
create: create it only once steps 2–3 pass on the pushed head.

## No local push planned: update the branch on GitHub

When nothing is about to be pushed from this checkout and the PR is
`BEHIND` with no conflicts, `gh pr update-branch <n>` without asking,
once per new base commit, and report it (`watch-pr` step 2; `land`
step 5 does the same when arming the merge). That is this same sync
done from GitHub's side, so the after-half above applies to the new
head afterwards. Do not combine it with a local push for the same base
commit — that push's before-half merges locally instead. `DIRTY` (real
conflicts) is never updated this way: it goes to the user.
