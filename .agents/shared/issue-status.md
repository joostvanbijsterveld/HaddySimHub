# Issue status

This repository tracks work as GitHub issues in `joostvanbijsterveld/HaddySimHub` and has
no project board and no status field beyond open and closed. Do not create one,
and do not follow a board that does not exist.

- **Assign:** when the issue exists and has no assignee, run
  `gh issue edit <n> --add-assignee @me`. Already assigned to anyone → leave it.
  One line in the report: `Issue: #<n> assigned to @me` or
  `Issue: #<n> already assigned`.
- **"In progress":** there is nowhere to move it. Skip this step; a label exists
  only if the repository already uses one for the phase, and adding one is a
  decision for the user.
- **After the merge:** nothing to move. GitHub closes the issue only when the PR
  body carries a closing keyword, and this repository's convention does not name
  one, so leave the issue open for the user to close.
- **Failure:** report one line and continue; it never blocks the skill.
