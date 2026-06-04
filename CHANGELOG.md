# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); the project version
(the agent binary, `Cargo.toml`) follows [Semantic Versioning](https://semver.org/).

The **result schema version** (`itad-core::result::SCHEMA_VERSION`) is tracked
separately — it only moves when the result JSON shape changes — and noted in the
Changed section of any release that touches it.

## [Unreleased]

### Added

### Changed

### Fixed

## [0.1.0] - 2026-06-04

Initial release. Result schema **1.1**.

### Added
- Bootable Rust + Debian-live agent for IT Asset Disposition intake: inventory,
  auto + interactive tests, versioned JSON result written to USB, best-effort
  API POST.
- Hybrid BIOS + UEFI ISO bundling `itad-tester` as the tty1 foreground service.
- `itad-imager` USB partitioning binary.
- GitHub Actions CI (lint, test, ISO build, QEMU boot smoke) and tag-driven
  release workflow.
