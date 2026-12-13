---
name: explain-change
description: Use when a code change must be understood before it is judged or committed - a colleague's PR, or your own feature that the agent built - and explains intent, reading order, key decisions, hidden impact and intent-vs-code gaps as a walkthrough page, ending with questions to check your own understanding. Read-only. Use when the user says "explain-change", "leg deze PR uit", "leg deze wijziging uit", "wat doet deze PR", "help me dit begrijpen", "walkthrough", or when pr-review runs it for a structural change or implement offers a walkthrough.
---

# Explain change

Goal: the user understands a change well enough to judge it. Not a review - no verdict, no findings list - but where intent and code diverge, say so. Ordered for understanding, never file by file.

**Read-only, always.** No edits, commits, pushes or PR comments. `git status` after equals `git status` before.

Everything in English.

## 1. Target and intent

| Args | Target | Diff | Intent from |
|---|---|---|---|
| PR number or URL | that PR | `gh pr diff <n>` | issue + PR body and comments |
| Branch name | that branch | `git diff <default-branch>...<branch>` | issue + plan file |
| Empty | current worktree | `git diff <default-branch>...HEAD` plus uncommitted `git diff HEAD` | issue + plan file + implement report |

- **Issue:** follow `.agents/shared/intake.md`, looking in the target PR's title, body, branch name and commits, with the categories **Issue**, **PR description only**, **None**.
- **Plan file:** `.agents/plans/<issue-key-or-branch-slug>.md`, at the root of the main repository: the parent of `git rev-parse --path-format=absolute --git-common-dir`. Also read `<key>.analysis.md` / `<key>.refinement.md` there when present. Its decisions, **Risks** and the implement report's **Deviations** feed section 3.
- **Context:** `AGENTS.md`, `docs/` (including `docs/architecture.md` and the ADRs) for domain terms and conventions the change relies on.

Skip `Cargo.lock` and generated code in the reading; mention them in one line. Diff over ~40 files → group by concern first and explain per group.

## 2. Trace before writing

Read the changed files fully, not only the hunks. Find the entry point (`main`, the feed thread, a reader's acquisition loop, a Slint callback) and follow the flow to where data is decoded, converted or rendered. `grep` callers and siblings of every changed public function, and config, the `GAMES` registry, telemetry offsets or Cargo features that the diff depends on but does not touch. Every claim on the page is backed by a `file:line` you read; an inference is marked as one.

Hand this trace to the `change-tracer` subagent with the `subagent` tool, so the file reading stays out of this thread. Give it the target, the repository root and the intent (numbered requirements or the plan file path). Its sections map onto the walkthrough: **Reading order** → section 2, **Callers and siblings** and **Hidden dependencies** → section 4, **Seam**, **External writes** and **Contracts** → the decisions in section 3, **Intent vs code** → section 5.

- Before writing **Decisions** and **Intent vs code**, read the lines they rest on yourself. The tracer collects; the judgement and the claims on the page are yours.
- Called from `pr-review` with a tracer report and the issue already read → use both; do not trace or read the issue again.
- The subagent is unavailable → trace it yourself as described above.

## 3. The walkthrough

Sections, in this order:

1. **Intent** - at most 3 sentences: the problem, and what changes for the user or system, before → after.
2. **Reading order** - numbered steps from entry point to rendering. Per step: `file:line`, what happens there, and why it changed. More than 3 hops or more than one layer → a flow diagram (a Mermaid block in the Markdown page). This is the path to follow in the diff or the PR side by side.
3. **Decisions** - the 2-4 choices that shape the change. Per choice: what was chosen, the alternative that was rejected, why (from the plan, PR body or comments; otherwise mark it `inferred`). Name the trade-off it costs. When the change introduces or widens a seam, the seam is one of these decisions: go through `.agents/shared/design-review.md` and name what the seam makes explicit and what it leaves implicit (kind, scope, policy, first-implementation assumptions), with what each implicit point costs later.
4. **Hidden impact** - callers, siblings, config, saved state, the release file the updater reads, other crates or dashboards that the diff does not show but that behave differently because of it. "None found" is a valid answer, with what was checked.
5. **Intent vs code** - every place where the code does something other than, more than or less than the issue/plan says. Acceptance criteria not visible in the code. For a colleague's PR these are review input; for your own work, compare with the plan. Nothing → say "none" and what was compared.
6. **Check yourself** - 3-5 questions that someone who understands the change can answer and someone who skimmed it cannot: edge cases, failure paths, why a decision holds. Each answer sits collapsed under its question (`<details>`), so the user answers first.

Keep the prose short; the reader is a senior developer. Explain domain terms once, at first use. No restating the diff.

## 4. Output

Write the walkthrough as Markdown to `.agents/plans/<issue-key-or-branch-slug>.explain.md` (at the root of the main repository, next to the plan file). Update the same file on a rerun. Show its path and print the full page in the response.

In the terminal: the path, the intent in one line, and the count of intent-vs-code items. Then offer one line: answer the questions here (they are checked against the code, gaps are explained), or continue with `pr-review <n>` (colleague) or `land` (own work).
