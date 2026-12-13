# Evidence: what the user still has to judge

Shared by the skills that end in a report the user acts on (`implement`, `pr-review`, `land`). Right after its result or verdict line, the report gives these three blocks, so the user reads the first block closely, spot-checks the second and can skip the third. Each line points to the detail further down the report; it does not repeat it.

```
## Needs your judgement
- <decision> — <options> — recommendation: <option, why>
## Spot-check (agent claims)
- <claim> — <file:line> — <agent>
## Verified (no need to look)
- <check> — `<command>` → <result>
```

## Which block

- **Verified:** a command or deterministic check ran this session and you saw its output: a test, build, lint, script, `grep` with its count, CI result. A check that did not run is not here; it is **not run** in the report.
- **Spot-check:** a claim that rests on reading and judging, by a subagent or by you: a verifier or review-pass verdict, a tracer's caller list, "requirement 2 is covered by …". Each names the `file:line` that proves it, so a spot check takes one look. You read the cited lines yourself before the claim goes here.
- **Needs your judgement:** only what no check can settle: a product or scope decision, a trade-off, accepting a risk, a change of course, a question for the author. Each line gives the options and your recommendation. Nothing → `None`, written out.

A line in **Needs your judgement** that a command or a check with fixed criteria could have settled does not belong there: run the check now and move the line up. It can't run in this session → leave it, and mark it `(automatable: <which check>)`. `learn` collects these.

Order inside a block: most important first. No line in two blocks.
