# ADR-0009: Ship a single Windows exe and self-update in place

- **Status:** Accepted
- **Date:** 2026-12-13

## Context

The C# application needed a separate `HaddySimHubUpdater.exe` and a
`version.txt`, because a running .NET app cannot overwrite its own files.
The Rust build is a single `HaddySimHub.exe` with no server, no installer
and no runtime beside it (ADR-0004), and `self_update` can swap a running
exe in place (ADR-0006). The app runs unattended on a sim rig, so an
update check must never block startup, loop on itself, or strand the user
on a broken install.

## Decision

Distribution is one Windows exe, updated in place from GitHub releases:

- CD builds on `windows-latest` with `HADDYSIMHUB_VERSION` set to the
  release tag `v0.1.<run number>`, zips the exe as `haddy-simhub.zip` with
  `HaddySimHub.exe` at the archive root, and publishes that as the release
  asset (`.github/workflows/cd.yml`). Local builds without the variable
  report the crate version instead.
- At startup the app parses its options first, so `--help` or a mistyped
  option never stops another instance or reaches the network. It then
  stops other copies of the same exe (matched by full path,
  case-insensitively), and — unless `--no-update` was given — checks
  GitHub unattended. Demo mode returns before any of this.
- Only forward updates install (the `Latest` strategy; the default
  "compatible" strategy would refuse a 0.1 → 0.2 crossing), and a release
  is installable only when it carries the asset matched by its exact name
  `haddy-simhub.zip`. After replacing the exe the app restarts with its
  original arguments plus `--no-update`, so a build that never got a
  version baked in cannot update itself in a loop.
- Every failure in the check, download or install is logged and swallowed;
  a failed update never stops the app from starting.

## Consequences

- The updater and CD form one contract: asset name, exe at the zip root,
  `v0.1.<run>` tag format, and the baked-in version have to change
  together or installed copies stop updating.
- There is no installer, signature check beyond the release asset itself,
  or rollback path. A bad release reaches every install at its next
  start; reverting means publishing a fixed release or asking users to
  run with `--no-update`.
- Stopping the previous instance goes straight to killing it: sysinfo
  cannot ask a Windows process to close its window gracefully.
- The only network access the app makes is this startup check, and no
  listener runs except the UDP telemetry ports while those games are
  selected (see `AGENTS.md`). The first real download-replace-restart
  still waits for its first release; it is tracked in
  `docs/live-verification.md`.
