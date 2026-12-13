# Worktree cleanup: remove merged worktrees, keep everything else

Shared by `implement`, `open-pr`, `ship` and `watch-pr`. `implement` creates
one worktree per change (step 0a) and never removes it: it ends uncommitted,
and `open-pr` then pushes the branch. The PR is merged by the user, outside
any skill session, so cleanup cannot be tied to the merge moment alone.
Two triggers cover it: `watch-pr` step 5 when a session sees its PR
merged, and a sweep at the start of `implement`, `open-pr` and `ship`
that catches every merge that happened in between.

## When a worktree may be removed — without asking

All of these must hold; the script checks them:

1. It is not the main checkout.
2. Its branch has a pull request in state **MERGED**. A PR closed without
   merging keeps its worktree: the work may still be wanted, and that is
   the user's call, not the sweep's.
3. The tree is clean (`git -C <path> status --porcelain` is empty).
4. No patch on the branch is missing from the base:
   `git cherry origin/<base> <branch>` prints only `-` lines, or nothing.
   This is the check that survives a squash merge and a deleted remote
   branch — `HEAD` equality with the PR head and "ahead of the remote"
   both fail on real merged branches.

Anything else — open PR, dirty tree, no PR, closed-unmerged, detached
HEAD, locked — is kept, and reported in one line with the reason. Never
`git worktree remove --force`. The local branch is deleted (`-D`, a
squash merge makes `-d` refuse) only after the worktree is gone and the
four checks above passed.

## Procedure

Run the script from a repository checkout:

```
pwsh -NoProfile -File .agents/shared/scripts/Cleanup-Worktrees.ps1 -DryRun
```

It prints one line per worktree: `REMOVE` or `KEEP <path> [<branch>] —
<reason>`, then a summary. Nothing is changed.

- A worktree kept only with reason `current session is in it` is a
  removal candidate blocked by the session's own directory: move the
  session to the main checkout (`session.move`), then run the script
  without `-DryRun` — it removes the worktree, deletes the branch, and
  finishes with `git worktree prune`.
- A worktree created with the session's `worktree_create` tool is a plain
  git worktree; `git worktree remove` handles it the same way.
- Report one line in the skill's output: `Worktrees: removed <n>
  (<paths>), kept <n> (<path> — <reason>)`. Nothing removed and nothing
  kept beyond the main checkout → `Worktrees: none`.

## When not to remove

- At the end of `implement` or `open-pr`: the PR is open, or the work is
  uncommitted by design. `watch-pr` still needs the worktree for fixes.
- A worktree the sweep cannot judge (above): keep it and name it. A stale
  worktree that stays visible costs disk; a wrongly removed one costs work.
