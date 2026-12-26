# AGENTS.md

## Build & Test

The Cargo workspace is the repository root; run cargo from there. The toolchain is
pinned in `rust-toolchain.toml` (Rust 1.92.0).

- Test: `cargo test --workspace --locked`
- Format check: `cargo fmt --all -- --check` (fix with `cargo fmt --all`)
- Build the app: `cargo build -p simhub-app` (release: add `--release`); the exe is
  `target/<profile>/HaddySimHub.exe`
- Run against games: `cargo run -p simhub-app -- --no-update`
- Run with sample data: `cargo run -p simhub-app -- --demo race` (also `rally`,
  `truck`, `flight`)

## Code Quality

Run these from the repository root; CI runs all of them. They are not required to
compile the app, so install them on demand.

- Unused dependencies: `cargo machete` (`cargo install cargo-machete`).
- Licenses, duplicate crates, bans and advisories: `cargo deny check`
  (`cargo install cargo-deny`); the policy lives in `deny.toml`.
- RustSec advisories: `cargo audit` (`cargo install cargo-audit`).
- Coverage: `cargo llvm-cov --workspace --locked --lcov --output-path lcov.info`
  (`cargo install cargo-llvm-cov`). It needs the `llvm-tools-preview` component:
  `rustup component add llvm-tools-preview`.

## Environment & Setup

- Windows is the runtime target: CI and CD run on `windows-latest`; there is
  no CodeQL scanning. The workspace also builds and tests on Linux for
  development — game acquisition (shared memory, SimConnect, simetry) is
  `cfg(windows)` with a not-running stub elsewhere. Nothing talks to a game
  off Windows; developing and testing the decoders and logic there is fine.
- Needs the MSVC C++ build tools (Visual Studio Build Tools, "Desktop development
  with C++") and `rustup`. libclang is **not** needed: `simetry` is built without the
  features that run bindgen.
- Linux development host (Ubuntu): `sudo apt-get install -y build-essential
  pkg-config libfontconfig-dev` plus `rustup` for the pinned toolchain
  (`rust-toolchain.toml`). The unattended factory's dashboard captures
  additionally need `sudo apt-get install -y xvfb x11-apps ffmpeg
  libxkbcommon-x11-0` (the capture script names the missing tools when
  they are absent). `build-essential` provides the `cc` that `ring` compiles
  with and that rustc links through; `pkg-config` and `libfontconfig-dev` are what
  Slint's fontconfig probe needs — every other `*-sys` crate here dlopens at runtime
  or is `cfg`'d out, so no further `-dev` packages are required. There are no
  compiler or `pkg-config` shims on the host; don't add any. Extra `-dev` packages
  (wayland, xkbcommon) only become necessary if a non-dlopen Slint backend is ever
  enabled.
- `SimConnect.dll` is loaded at runtime, so building needs no MSFS SDK.
- The `watch-pr` scripts need PowerShell 7 (`pwsh`), not only `powershell.exe`.

## Conventions

- **Crates** (see [`docs/architecture.md`](./docs/architecture.md)): `simhub-app`
  (the exe), `simhub-games` (game list and feed threads), `simhub-telemetry`
  (readers), `simhub-model` (display contract and telemetry structs),
  `simhub-convert` (telemetry → `DisplayUpdate`), `simhub-core` (display selection
  and dashboard snapshots), `simhub-ui` (Slint window), `simhub-coach` (ACC
  coaching engine, ADR-0007), `simhub-update` (self-update and single instance).
- **Prefer existing crates** over in-house code. Write our own only where no
  maintained crate covers the need or the crate fails a concrete requirement, and
  say why in the module docs ([ADR-0006](./docs/adr/0006-use-existing-crates-and-drop-raw-capture.md)).
- **Readers split decoding from acquisition**: decoding bytes into a telemetry
  struct is pure and unit-tested against the offsets the game publishes;
  acquisition stays thin.
- **Adding a game**: telemetry struct → reader → converter → feed and `GAMES` entry.
  The steps are in `docs/architecture.md`.
- **Dashboard text** follows the web dashboards the app replaced; the truck
  dashboard is Dutch.
- **UI changes**: a UI issue fixes the intended screen before planning — an
  image mockup or wireframe, visual tokens and controls. A PR that closely
  matches that mockup is `risk:medium` and the agent lands it; a deviation is
  `risk:high` and stops for human review. Without a fixed mockup the change is
  high from the start ([`docs/factory.md`](./docs/factory.md#risk-decides-who-lands-it)).
- **Slint layout widths**: equal `horizontal-stretch` does not mean equal widths —
  a layout starts each element at its content-derived preferred size and only then
  distributes the remaining space by stretch. A card whose longest line is a live
  value therefore widens/narrows as that value gains or loses characters (seen on
  the ETS2 truck dashboard, where the fuel string drove the column widths). Pin
  dashboard columns with an explicit `width` on each instance, as the race, truck
  and flight rows in `crates/simhub-ui/ui/dashboard.slint` do. Rows whose longest
  line never changes (the rally sector cards, the truck footer indicators) can
  stay bare — their preferred width is stable.
- **Zero warnings**: keep `cargo test` and `cargo build` free of warnings.
- **Tests** are named as sentences describing the behaviour
  (`a_short_datagram_is_rejected`).
- **Command-line options** are defined with clap in `crates/simhub-app/src/main.rs`;
  unknown options are rejected.
- **Logging**: `log` macros everywhere; `simhub-app` sets up flexi_logger (console
  plus daily file in `log/`). `HADDYSIMHUB_DEBUG=1` enables debug level,
  `RUST_LOG` overrides it.
- **Version**: CD bakes the release tag into the exe through `HADDYSIMHUB_VERSION`;
  the self-updater compares it with the latest GitHub release.
- **Project skills and agents**: workflow skills live in `.opencode/skills/<id>/SKILL.md`
  and subagents in `.opencode/agents/<id>.md`; both are committed, and the shared
  rules they read are in `.agents/shared/` (`intake`, `issue-status`, `design-review`,
  `evidence`, `ui-mockup`). Plans, bug analyses and refinement files go to `.agents/plans/`, which
  stays local (git-ignored). Claude-specific personal settings and IDE scratch files
  under `.claude/` stay ignored.
- **Issues** live in this repository (`joostvanbijsterveld/HaddySimHub`), as `.agents/shared/intake.md`
  describes; there is no second tracker and no project board. Work is issue-first,
  small and risk-classified as [`docs/factory.md`](./docs/factory.md) sets out.
- **Live checks**: questions only a running game can answer are tracked in
  [`docs/live-verification.md`](./docs/live-verification.md). Remove an entry once
  a session has settled it.
- **Daily run**: `scripts/daily-factory.sh` drains the `ready` low/medium/high
  queue from cron on the Linux host - one issue per agent invocation until
  the queue is empty, a token limit hits, or a failure stops the loop; an
  issue still open after its ship is handed back with a comment, `ready`
  removed and `needs-human` added, and dependents unblocked by a merge are
  promoted and picked up in the same run. Low/medium may auto-merge when
  `Rust tests` is green; `risk:high` runs only in the PR lane (local checks,
  PR/evidence, then stop for human merge, never auto-merged). The agent runs
  from a dedicated factory worktree (`hsh-factory`, detached at `origin/main`),
  never from the interactive checkout, whose branch or uncommitted work must
  not block the run. See
  [`docs/factory.md`](./docs/factory.md#the-daily-run).
- **Host wrapper notifications**: the cron shim under `~/.local/bin/` can
  send ntfy pushes from log markers independently of the tracked script's
  stdout. When pushes continue after script output is silenced, inspect the
  installed shim and the checkout it invokes; merging repository changes
  does not update either automatically. Keep the private ntfy topic in the
  host-local shim, never in Git.
- **Host schedules are not documentation**: cron times live in the host
  crontab only; docs and comments say a job runs from cron, never the
  specific times, so a schedule change needs no docs change.

## Do Not

- Do not commit `target/` or `log/`.
- Do not enable simetry's default features: they run bindgen and need libclang.

## Issues, Branches and Landing

- **Issues and pull requests are in English**: never paste Dutch dashboard text,
  labels or user wording into an issue or PR body; translate or paraphrase it.
- Work is issue-first and small: one issue is one behaviour, one PR and one squash
  commit on `main`. An issue the factory may pick up carries `ready`;
  `risk:low`, `risk:medium` and `risk:high` say who lands it. A change closes its
  issue with `Fixes #<n>`.
- Every issue also carries exactly one area label: `area:app` for end-user
  application and game-integration work, or `area:factory` for factory automation,
  agents, skills, scripts and workflow documentation. Area is independent of bug,
  risk and readiness labels; see [`docs/factory.md`](./docs/factory.md#the-issue-shape).
- `main` is protected: direct pushes are rejected. `land` opens a thin PR so the
  required check can run, and squash-merges it for low and medium risk. High risk
  stops at the open PR for a human (never auto-merged). Unattended high-risk
  pickup is PR-lane only for eligible classes and requires `ready` as explicit
  pre-approval; true-dangerous high-risk classes are never marked `ready` for
  unattended pickup and unblock automation does not auto-add `ready` to
  `risk:high` issues.
- Required status check: **Rust tests** (defined in `.github/workflows/ci.yml`).
  `Rust quality` and `Coverage` run on every pull request too; they do not block
  the merge.
- Admin enforcement is on (`enforce_admins`), so even `gh pr merge --admin` still
  requires green checks. GitHub auto-merge is enabled; `land` arms it for low and
  medium risk, so GitHub squash-merges when the required check is green.
- No approving review is required (required review count is 0), but the required
  check is mandatory.
- GitHub Actions are pinned to commit SHAs with a trailing `# vX.Y.Z` comment in the workflow files. When updating an action, change both the SHA and the version comment.

## Security & Deployment

- **Runtime**: a single Windows executable; no web server, no network listener
  except the UDP telemetry ports of DiRT Rally 2 (20777) and Forza Horizon 5 (5300)
  while that game is selected.
- **Network access**: only the startup update check against the GitHub releases API
  (skipped with `--no-update`).
- **Release**: CD builds `HaddySimHub.exe`, zips it as `haddy-simhub.zip` and creates
  the `v0.1.<run>` GitHub release that installed copies update from.
