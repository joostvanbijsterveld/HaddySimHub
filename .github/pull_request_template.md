## Issue
Fixes #

## Risk
low | medium | high — why

## What and why
<!-- 2-4 sentences: the behaviour that changes and the reason. Every claim must be visible in the diff. -->

## Verified
- `cargo fmt --all -- --check` →
- `cargo test --workspace --locked` →
- `cargo build -p simhub-app --locked` →

<!-- Actual output only. A check that did not run is written as **not run**. -->

## Screenshots
<!-- Layout or UI change: add before/after screenshots on the same data (demo or live), so the visible effect can be judged from the PR. Captures go on the orphan `pr-<pr>-evidence` branch under `screenshots/` and are embedded by raw URL at the evidence commit — never committed to this branch. Remove this section when nothing visual changed; if a layout change could not be captured, write "Not captured: <reason>" instead. -->

## Notes
<!-- Saved config, a telemetry offset, a known limitation, a follow-up — or "None". -->
