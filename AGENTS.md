# Repository Guidelines

## Project Structure

Cîntec is a keyboard-first Rust and GPUI music player for Linux and macOS. The binary starts in `src/main.rs`. GPUI views and commands live in `src/ui.rs`. Library scanning, selection, metadata, playback, and recovery have their own modules in `src/`. Linux MPRIS and logind integration live in `src/desktop.rs`. Embedded SVGs are in `assets/icons/`, integration tests are in `tests/`, and standalone checks are in `scripts/`. Nix packaging lives in `nix/`, and Linux release packaging uses `packaging/nfpm.yaml`.

## Build and Development

Use stable Rust and install the platform dependencies listed in `README.md`. Keep `mpv`, `ffmpeg`, and `ffprobe` on PATH for local playback and metadata.

- `cargo +stable run --release -- --library "$HOME/Music"` builds and launches the player with an explicit library root.
- `cargo +stable build --release --locked` builds the release binary using the resolved dependencies.
- On Linux, `nix develop` opens the development shell, and `nix build .#cintec` builds the package.

A fresh checkout may lack `Cargo.lock` because Git ignores it. Run `cargo +stable generate-lockfile` before using `--locked` or packaging. Ensure the lockfile is included in the flake source for Nix package builds.

## Coding Style

Use Rust 2024, four spaces, `snake_case` for modules and functions, and `PascalCase` for types. Check formatting with `cargo fmt --check` and lint with `cargo clippy --all-targets`. Keep dependency compatibility changes in the vendored patch under `vendor/xattr/`.

## Testing

Use Rust's built-in test harness. Keep unit tests in the relevant module's `#[cfg(test)]` block and name them for the behavior they check. Run `cargo test --locked --release` for unit and integration tests. No numeric coverage threshold is configured.

- `scripts/check-core.sh` tests library, recovery, and selection logic with standalone `rustc`.
- `cargo test --locked --release real_flac_opus_mp3_and_untagged_wav_are_probed -- --ignored` runs the FFmpeg-backed metadata test.
- `python3 scripts/backend-smoke.py` checks mpv playback and reconnect behavior without a desktop session.

## Commits and Pull Requests

Git history uses short, free-form subjects. Write a concise summary of the change, list the checks you ran, and link related issues when available. Include screenshots for visible UI changes.
