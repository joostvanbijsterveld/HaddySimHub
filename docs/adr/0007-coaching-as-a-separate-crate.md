# ADR-0007: Put coaching in a separate, UI-independent crate

- **Status:** Accepted
- **Date:** 2026-12-13

## Context

Assetto Corsa Competizione coaching — trail braking and racing-line feedback —
needs corner detection over a lap, per-corner rule evaluation, a reference
store of better laps, and eventual audio cues. That is derived analysis over
telemetry, not a dashboard display: ADR-0001's pipeline produces one
`DisplayUpdate` for the screen, and coaching events are not part of it.

Three placements were available: inside `simhub-core` next to the dashboard
snapshots, inside the Slint UI crate, or directly in the ACC feed thread.
The first couples coaching state to display state and invites it into the
`DisplayUpdate` contract; the second couples it to the UI thread and Slint;
the third makes the rules untestable without a running game and repeats the
wiring for every future game.

## Decision

Coaching lives in its own crate, `simhub-coach`, with no dependencies. It
knows nothing about shared memory, simetry, or the UI. It consumes the
normalized `TelemetrySample` (`crates/simhub-coach/src/coach/types.rs`),
which is deliberately independent of any simulator's layouts, and emits
structured `CoachingEvent`s and completed `CornerTrace`s.

The seam is explicit in both directions:

- **In:** the caller maps game telemetry into `TelemetrySample` —
  `simhub_convert::acc_coach::to_coach_sample` for ACC, clamping each field
  to the range the engine expects and supplying a monotonic timestamp.
- **Out:** the engine owns no threads and no audio device. Callers drive it
  from their telemetry loop with `push_sample`, call `finish_lap` at a lap
  boundary, take debrief events, and pump audio
  (`crates/simhub-coach/src/coach/engine.rs`).

Audio playback is behind an `AudioBackend` trait (ADR-0003 allows an
interface where there is a clear external seam; an audio device is one).
The output queue applies priority, a time-to-live, and per-corner/rule
deduplication. The ACC feed currently wires `CoachEngine::muted()`, whose
backend discards everything: the engine runs and its events are logged —
debrief at info level, live cues at debug — but nothing is audible yet.

## Consequences

- The rules (trail braking, racing line) are testable with synthetic
  samples and a recording backend, without a game, Windows, or an audio
  device.
- A second coached game needs a new mapping into `TelemetrySample`, not new
  coaching logic. The cost is the adapter: each game clamps and fills the
  same normalized shape, and a field the game cannot supply has to be
  decided case by case.
- Until a real audio backend is wired, the logs are the only observable
  surface of the feature, so debrief quality is judged from log lines.
- Reference laps are held in memory only and seeded from the first corners
  seen; restarting the app forgets them.
- When audible coaching or a coach display arrives, it should be wiring at
  this seam — a backend implementation or a new event consumer — not a
  redesign of where the engine lives.
