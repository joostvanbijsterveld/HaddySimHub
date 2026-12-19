# UI mockup: the visual contract

Shared by the skills that intake, plan, build or judge a UI change
(`create-issue`, `refine`, `plan`, `implement`, `pr-review`, `land`, `ship`).

## Applies when

Any change to a window, dialog, dashboard, card, table, chart or text placement
that changes the visual layout. A label or format-text-only change with a stable
layout stays low risk, but still uses this rule when the layout moves.

## The rule

Before planning, the issue fixes the intended UI as an **image mockup or
wireframe** with the layout, visual tokens, controls and the empty/error state.
Keep an ASCII wireframe only when an image is not feasible; prefer an image.
Store the file under `docs/mockups/` and reference it from the issue with an
embedded image, not only a path. Never invent the layout while coding.

- `create-issue` asks for the image before drafting and adds a `### UI mockup`
  section to the issue.
- `refine` treats a missing image as a missing dimension; the issue is not ready
  to plan until it exists.
- `plan` names the mockup as the visual contract and writes acceptance criteria
  that can be checked against it.
- `implement` builds to the mockup. A deviation needs an issue/plan update
  first, not a local design decision.
- `pr-review` compares the delivered UI with the mockup. A deviation is a
  blocking finding unless the issue or plan was updated first.
- `land` reclassifies from the final diff per `docs/factory.md`: a close match
  stays `risk:medium` and the auto-merge lane; a deviation is `risk:high` and
  stops at the open PR. Without a fixed mockup the change is high from the start.

The mockup lowers uncertainty before implementation; it does not excuse running
the normal checks or the dashboard evidence capture.
