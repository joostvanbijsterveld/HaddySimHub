# Design review: seams, implicit concepts and external writes

Shared by the skills that judge a design (pr-review, explain-change, plan, plan-verifier). Correctness checks ask whether the code works; these ask whether the shape will hold once a second consumer, a new game, another dashboard or a move to another codebase arrives.

## When

Checks 1–9: the change **introduces or widens a seam**: a new interface or abstraction, a second implementation of something that had one, a shared pipeline or protocol taking a new consumer, a new persisted value, a contract other code produces or consumes. A local change inside one implementation touches no seam → say "no seam touched" in one line and skip checks 1–9. Checks 10–15 have their own trigger below.

## Checks

1. **Implicit concepts.** A distinction the system relies on (kind, purpose, retention class, visibility, ownership) can only be derived indirectly: from the route or channel it came through, a join, a magic string, a naming convention. → An explicit, typed field, set when the record is created. Saved without it → a migration later.
2. **Meaning in names.** Scope, game, type or policy is parsed from, or string-compared against, a name, display value or path. → A typed field separate from the display value. Renaming stored values later is a data migration; adding a field now is not.
3. **Policy at every entry point.** List every entry point that takes an id of the concept (the `GAMES` registry, the runner's detection, the feed threads, the display selection, the UI handle, background jobs) and check that each applies the same validation, scope and gating. Enforced on some → enforce it once, at the boundary all of them pass through.
4. **Assumptions of the first implementation.** Shared code still hard-codes the original consumer: telemetry field names, dashboard labels, defaults, references to the first game or dashboard's constants. Each one mislabels or miscounts the new consumer. `grep` the first implementation's name across the shared path.
5. **Responsibilities and lifetimes.** One abstraction mixes identity, policy, UI content and runtime behaviour. Symptoms: lazy statics or factory workarounds, every implementation constructed per frame just to read static metadata. → A static descriptor (id, name, process name, dashboard kind) plus a feed resolved per use; points 1, 2 and 4 then have a natural home.
6. **Contract shape.** Two fields for the same concept, or stringly-typed kinds and statuses in a protocol that several producers emit. → One concept, typed kinds (`DisplayUpdate`, the telemetry structs). Tighten it while there are few producers. Also:
   - one game's result type reused as another game's response → a dedicated type, or a change for one silently changes the other;
   - the same set of display kinds spelled out separately in several crates → one source that derives the rest;
   - two layers asked about the same thing at different granularity → pass the same answer down.
7. **Invariants.** A rule ("one feed per process", "one repaint queued") holds only as a side effect of one code path. → State the rule and validate it where the state is created.
8. **Direction.** A known future direction (a planned move to another repo or crate, a fork, a different display contract in the docs or the issue): does the seam port, or does it encode a local convention? Name it.
9. **Layering.** Logic in the crate the repo puts it (decoding in `simhub-telemetry`, conversion in `simhub-convert`, snapshots in `simhub-core`), not in the Slint bindings or a feed thread, where it is harder to test.

## External writes and shared state

When the change writes outside the process (a GitHub commit, push, comment or release asset; the window config file; the updater's download and replace; a game through SimConnect), runs as a feed loop or background job, or changes state that two copies, threads or runs can change at the same time. Otherwise skip this section.

10. **Replay safety.** A crash, an ambiguous response (a timeout, a 5xx after the write landed), a feed retry or a second run must not repeat an irreversible write. Each external write has a stable target identity or an idempotency key, recorded before the write and confirmed after it; an unknown outcome is reconciled against the target, and an ambiguous match stops instead of guessing - the same reason the updater compares the release tag before replacing the exe.
11. **Retries.** A retry policy (in the app, a crate or the updater) that also retries a non-idempotent write replays the write inside one call, before any caller-level guard sees it. → Retries scoped per operation, or an enforced idempotency key.
12. **Partial failure converges.** A multi-step operation (download, verify, replace; or reply, then resolve a thread) that fails after the irreversible step stores enough state to resume only the missing step on a later run, with an attempt ceiling only where retrying is safe.
13. **Blast radius.** One bad datagram, frame or comment fails that item (a warning, `continue`), not the whole feed, dashboard or run — unless the design says otherwise, in which case the stuck state is detectable (attempt count, last attempt, candidate ids) and can be resolved without a data edit.
14. **Shared state changes.** Read-modify-write on a file or GitHub object that two copies, threads or runs can touch at once (the window config, the resolved flag of a PR thread, the release asset) is guarded: one writer per object, a conditional update that checks the state it read, or the version it read (`If-Match`, the PR head SHA). Side effects land in the same step as the winning change, and the loser maps to the existing conflict result. No mechanism on the target side → the remaining race is documented as a known limitation.
15. **Single instance.** State that only one copy may own (the running display, the updater's replace) has an explicit guard, and the code trusts that guard rather than hoping. A second copy stops, waits or hands over, and the design names what a crash between claim and release leaves behind.

## Weighing

Judge each point by **what it costs to change later**, not by how small the fix is now:

- **Now or never — blocking:** a saved value a later build reads back (the window-config shape), asset and file names installed copies depend on, telemetry offsets, dashboard contracts, and every gap in checks 10–15 that can duplicate or lose an external write. Cheapest in the change that introduces the seam; a design defect in that seam is part of the change's goal, not a follow-up.
- **Cheap later — non-blocking:** internal code shape that a later refactor can change without touching data or contracts.
- A defect in a sibling elsewhere that the change merely makes visible stays a follow-up.

Per finding: what is implicit or coupled, the `file:line` evidence, the concrete fix, and what it costs if it waits.
