# ADR-0008: Split telemetry decoding from acquisition

- **Status:** Accepted
- **Date:** 2026-12-13

## Context

The dominant correctness risk in this project is telemetry that is
structurally valid but numerically wrong: a shifted field or an off-by-one
offset draws a plausible dashboard instead of failing (ADR-0004).
ADR-0006 dropped the raw-capture corpus and the generated layout manifests;
byte decoders now carry their offsets as constants with tests instead.

The sources also differ in kind — shared-memory pages, UDP datagrams, a
vendor DLL, and a third-party crate's clients — and each needs Windows,
a socket, or a running game in a different way.

## Decision

Every reader in `simhub-telemetry` splits in two:

- **Decoding** — bytes to a telemetry struct in `simhub-model`. Pure,
  identical on any platform, and pinned by unit tests against the offsets
  the game publishes. Offsets are named constants; each decoder checks the
  length once, up front, and returns `None` for a short input rather than
  reading past it.
- **Acquisition** — thin code that gets the bytes: opening a shared-memory
  page (`shm.rs`), binding a UDP socket (`udp.rs`), loading
  `SimConnect.dll` at runtime (`msfs/`), or running a simetry client.

Where a maintained crate already decodes (ADR-0006 — simetry for Assetto
Corsa, Competizione and iRacing), acquisition adapts its decoded state into
the same telemetry structs in a `simetry_source` module, so converters see
one shape per game regardless of who decoded it. The one kept layout
record is MSFS: `msfs/layout.json` pins the simvar order the decoder
walks, because reordering either side alone misreads every later field
silently.

## Consequences

- A layout mistake fails a unit test anywhere, instead of being found by
  squinting at a dashboard during a play session.
- Windows-gated acquisition stays small, and the pure half compiles and is
  tested on every platform.
- The split does not prove a game publishes the layout we wrote down. A
  unit test inherits a wrong layout and still passes, so open doubts stay
  listed in `docs/live-verification.md` until a session in the game
  settles them.
- Acquisition owns the awkward runtime facts decoders must not: a game
  writes shared memory while we read it (torn copies are detected with
  packet ids or a double copy), a page exists before telemetry flows
  (retries, per ADR-0002), and a socket or DLL may simply be absent.
- Adapting simetry costs a mapping layer per game, and where simetry is
  lossier than our own decoders (ACC's session lap total) the gap is
  visible in `docs/live-verification.md`, not hidden in the adapter.
