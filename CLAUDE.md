# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

A bootable Rust+Debian-live agent for IT Asset Disposition intake. Boots a donated PC from USB, inventories hardware, runs auto + interactive tests, writes a versioned JSON result to the USB, and best-effort POSTs to an API. Two artifacts: the workspace's Rust binaries, and a hybrid BIOS+UEFI ISO that bundles `itad-tester` as the tty1 foreground service.

v1 scope is **deliberately narrow**: no secure storage wipe, no server-side, no on-device grading rubric (just pass/fail + itemized issues), x86_64 only. ARM and the receiving server are separate follow-on projects — don't scope-creep into them.

## Common commands

```sh
# Build the agent binary
cargo build --release --bin itad-tester

# Run inventory-only on the current machine (no TUI; prints JSON to stdout)
cargo run -p itad-tester -- --inventory-only | jq .

# Full TUI in dev (creates ./ITAD-DATA/ for config + results)
mkdir -p ./ITAD-DATA/{config,results,logs}
cargo run -p itad-tester

# All tests (workspace, ~86 fixture-driven, no root required)
cargo test --workspace

# Single crate / single module
cargo test -p itad-collect
cargo test -p itad-tests runner::

# Lint + format
cargo fmt --all
cargo clippy --workspace --all-targets

# ISO build (produces iso/out/itad-tester-<version>-<YYYYMMDD>.iso{,.sha256})
cd iso && make iso-docker      # WSL2, Ubuntu, Fedora, macOS — ANY non-Bookworm host
cd iso && make iso             # ONLY on a native Debian Bookworm host

# Boot the ISO under QEMU
qemu-system-x86_64 -m 2048 -boot d -cdrom iso/out/itad-tester-*.iso         # BIOS
qemu-system-x86_64 -m 2048 -bios /usr/share/ovmf/OVMF.fd -cdrom iso/out/*.iso # UEFI
```

## Critical host gotchas

- **WSL2 / non-Bookworm host: use `make iso-docker`, not `make iso`.** debootstrap+chroot misbehave under WSL2, and a binary built against a newer host glibc will fail on the Bookworm ISO with `version 'GLIBC_2.xx' not found`. The Docker path builds the agent binary inside a Bookworm container so the libc matches by construction.
- `make iso-docker` needs `--privileged` (or `CAP_SYS_ADMIN` + loop access) for debootstrap's chroot mounts. The Makefile already passes it; don't strip it.
- The Docker build uses `CARGO_TARGET_DIR=/build/target-docker` and `CARGO_HOME=/build/.docker-cargo` to keep container artifacts separate from the host's `target/`. Both dirs are gitignored.

## Architecture

Workspace layout (one binary, six crates):

```
bin/itad-tester/      orchestrator + CLI; owns the AppState and drives the FSM
crates/itad-core/     versioned JSON schema, types, errors — pure data, no I/O
crates/itad-collect/  hardware probes; one trait per domain, Linux backend in linux.rs
crates/itad-tests/    AutoTest trait + InteractiveTest enum + bounded thread-pool runner
crates/itad-tui/      ratatui screens (Screen enum); reads AppState, returns NextAction
crates/itad-sink/     atomic local write (tempfile + rename + fsync) + best-effort HTTP POST
crates/itad-imager/   separate binary: partitions USB into ITAD-BOOT + ITAD-DATA
```

**Probe trait-per-domain pattern.** `itad-collect::traits` defines `CpuProbe`, `MemProbe`, `DiskProbe`, etc.; `LinuxProbes` implements all of them; `collect_inventory<P: Probes>` is generic over the marker trait so an ARM backend or test mock slots in without changing call sites. Probe failures are logged and produce `None`/empty rather than aborting — partial inventory beats no inventory.

**Pure parsers, fixture-tested.** Every parser is exercised against captured byte streams in `crates/itad-collect/tests/fixtures/` (`/proc/cpuinfo`, `dmidecode --type 17`, `smartctl -j`, `nvme smart-log`, EDID, etc.). When adding a probe, **capture the source data into the fixtures dir and write the parser test before touching I/O**.

**Auto vs. interactive tests are separate worlds.**
- `AutoTest` (trait, `crates/itad-tests/src/auto.rs`) runs without humans in a bounded thread pool. Adding one: implement `AutoTest`, register in `default_auto_suite()`, and document the `IssueCode`s it may emit at the top of the impl — those codes are part of the schema's stable surface.
- `InteractiveTest` (enum, `crates/itad-tests/src/interactive.rs`) is paced by the technician. Adding one: add an enum variant, implement the screen in `crates/itad-tui/src/screens/interactive.rs`, register in `default_interactive_suite()`.

**TUI is a finite state machine.** `Screen` enum (`Welcome → UnitId → AutoProgress → Interactive(…) → Review → Submit → Done`) lives in `itad-tui::app`. Auto tests run on a background thread (`PendingAuto` in `bin/itad-tester/src/main.rs`) and pump results into `AppState` via mpsc while the TUI redraws. The orchestrator owns all the data; the TUI is a renderer + input layer.

**Runtime config search paths** (`bin/itad-tester/src/main.rs::load_config`): explicit `--config` → `/run/itad/config/config.json` → `/media/ITAD-DATA/config/config.json` → `./ITAD-DATA/config/config.json`. Same precedence pattern for `results_dir`. No config = USB-only mode (no API POST attempted), not an error.

**Submit path.** Local write must succeed (atomic via tempfile+rename+fsync). Remote POST is single-attempt, short timeout, no retry — USB is the durable record; a separate importer handles re-uploads. Result filename: `<unit-id>_<YYYYMMDDTHHMMSSZ>.json`.

## Schema versioning rules

The JSON shape in `itad-core::result::ResultDocument` is the canonical wire/disk format consumed by downstream importers.
- Backward-incompatible changes bump the major component of `SCHEMA_VERSION`.
- **Existing `IssueCode` values are never repurposed.** New codes are appended.
- `iso_build` is populated from the `ITAD_ISO_BUILD` env var at compile time (set by `iso/Makefile` to `$(date -u +%Y%m%d)`); building outside the Makefile leaves it `None` — that's expected for dev runs.
- A snapshot test (`crates/itad-core/tests/schema_snapshot.rs`, via `insta`) serializes a fully-populated sentinel `ResultDocument` and diffs it against `tests/snapshots/`. A field rename/removal/retag fails CI. For an **intentional** change: make it, regenerate with `INSTA_UPDATE=always cargo test -p itad-core --test schema_snapshot`, and bump `SCHEMA_VERSION` in the same commit (the snapshot embeds it, so forgetting to bump shows up in the diff).

## CI & release (GitHub Actions)

Two workflows, two independent version dimensions:
- **Agent version** = `Cargo.toml` `workspace.package.version` (embedded in result docs via `env!("CARGO_PKG_VERSION")`). Bumps every release.
- **Result schema version** = `itad-core::result::SCHEMA_VERSION`. Bumps only when the JSON shape changes; always rides along in a release.

`.github/workflows/ci.yml` (push to `main` + PRs): `lint` (fmt + clippy) ∥ `test` (workspace) → `iso` (`make iso-docker`) → `qemu-smoke` (`scripts/qemu-smoke.sh` boots the ISO headlessly under QEMU and asserts a non-blank framebuffer via QMP screendump — permissive by design; see the script header for why it inspects the screen instead of grepping a serial log).

`.github/workflows/release.yml` (on `v*.*.*` tag push): `validate-tag` (tag must equal `Cargo.toml` version and exceed the previous tag) → `build-iso` + `build-binaries` (inside `debian:bookworm` to match ISO libc) → `publish` (draft GitHub Release; body comes from `scripts/extract-changelog.sh`).

**Cutting a release** — manual, tag-driven (no `cargo-release` machinery):
```sh
# 1. Bump the version (and SCHEMA_VERSION too, in the same commit, if the shape changed).
#    Move CHANGELOG.md's [Unreleased] entries under a new ## [X.Y.Z] - DATE heading.
sed -i 's/^version = "0.1.0"/version = "0.2.0"/' Cargo.toml
cargo build --workspace            # 2. refresh Cargo.lock so --locked CI stays happy
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "chore: release 0.2.0"
git tag -a v0.2.0 -m "Release 0.2.0"
git push origin main v0.2.0        # push commit + tag together
```
If `validate-tag` rejects it, nothing publishes: `git push --delete origin v0.2.0`, fix, re-tag.

## ISO build pipeline (what `make iso` actually does)

1. `cargo build --release --bin itad-tester` (with `ITAD_ISO_BUILD` set so the binary self-reports its ISO build date).
2. `lb config` lays down a Debian Bookworm live-build config with `non-free-firmware` enabled (drivers for old WiFi/GPU/BT) and bootloaders `syslinux,grub-efi`.
3. The release binary is copied to `live-build/config/includes.chroot/usr/local/bin/itad-tester`; `overlays/itad-tester.service` is dropped under `/etc/systemd/system/`; `getty@tty1.service` is masked so the TUI owns tty1.
4. `sudo lb build` produces a hybrid ISO; output is copied to `iso/out/` with a sha256 sidecar.

Kernel cmdline is `boot=live components quiet toram noeject` — the squashfs is copied into RAM so the USB can be removed mid-session.

## Things to avoid

- Don't add features beyond the v1 scope above. Secure wipe, grading logic, ARM support, multi-hour RAM tests, server/dashboard code — all explicitly deferred.
- Don't rename or reuse an existing `IssueCode`. Append a new one.
- Don't bypass the trait-per-domain pattern in `itad-collect` (e.g., calling Linux-specific helpers directly from the orchestrator) — it's the seam for the future ARM backend.
- Don't run `cargo build` on a newer-glibc host expecting the resulting binary to drop into the ISO. Either build in the Docker container or rebuild on a Bookworm host.
