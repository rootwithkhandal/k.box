# Checks and CI

Every change must pass `ci-ok` before merging to `main`. A full nightly run runs on `main` at 02:30 UTC.

## Local gate: `tools/ci.py`

Run `python3 tools/hb.py gate` (or `tools/ci.py`). It checks crates changed against `origin/main` and crates that depend on them:

| Step | Command | Runs when |
| --- | --- | --- |
| `fmt` | `cargo fmt --all --check` | Always |
| `clippy` | `cargo clippy -p … --all-targets -- -D warnings` | Any crate changed |
| `test` | `cargo nextest run --profile ci -p …` | Any crate changed |
| `qml` | `hb.py qmltest --retry --changed` (use `--full` for all) | QML, UI kit, app, or demo data changed |

- Changes to build configuration (`Cargo.toml`, `Cargo.lock`, `.cargo/`, `ci.yml`, `tools/ci.py`, `tools/hb.py`, `packaging/ci/`) trigger a full run.
- Docs and packaging changes run `fmt` only.
- Use `--plan` to preview steps or `--step qml` to run one step.
- On a 16-core machine with a warm cache, a full gate takes about 5 minutes.

## Flaky tests and QML marks

Failed tests retry automatically (nextest once; QML up to twice). Passing on retry reports `FLAKY`, which indicates a bug to fix.

QML tests run in `kbox-capture` with **reduced motion** (`Theme.motionScale = 0`). Test end states, not animation frames. Add these comment marks in the first lines only when needed:

- `// motion: <why>`: allows motion (scroll physics, Motion setting, or hidden-item idle checks).
- `// serial`: wall-clock test; runs alone after parallel tests.
- `// nightly`: speed test; runs only with `--nightly` (`KBOX_QML_NIGHTLY=1`), never in the PR gate.
- `// quarantine: <why>`: known failure that still runs and prints `QUARANTINED`, without failing CI. Current quarantined tests: `tst_ComposeCcBcc`, `tst_SettingsSending`, `tst_ThreadFold`.

## How CI runs (`.github/workflows/ci.yml`)

| Event | Runner | What runs |
| --- | --- | --- |
| Internal PR needing Qt | Self-hosted (`kbox-ci`) | Full gate against `main`, changed QML tests |
| Internal PR without Qt (docs/packaging) | `ubuntu-24.04` | `ci.py --no-qt` |
| Fork PR | `ubuntu-24.04` | `ci.py --no-qt` (forks never run on self-hosted runners) |
| Nightly (02:30 UTC) / manual | Self-hosted (`kbox-ci`) | Full gate (`--full`) with all QML tests |

How `--changed` picks QML tests: changed test files, tests using a changed QML type, tests using a type registered by a changed Rust/C++ file, and tests one dependency hop outward. Demo data changes run all tests.

Key CI details:

- **Known gap on Ubuntu:** `ci.py --no-qt` skips speed tests (`*_within_N_ms`, `*_under_N_ms`) and `kbox-crash::native` (signal-handler unwinding issue with libgcc on Ubuntu).
- **CI container:** `packaging/ci/Dockerfile` (Arch Linux, Qt, pinned Rust version `RUST_VERSION`, nextest, sccache). Raise `RUST_VERSION` in both the Dockerfile and workflow together.
- **Self-hosted runner:** rootless Podman with systemd limits (`MemoryMax=15G`, `CPUQuota=1000%`) and shared cache volume `kbox-ci-cache`.
- **No push CI on `main`:** PRs already test the merge commit; nightly catches conflicts between simultaneous merges.

## Merging

Push your branch, open a PR, and run `gh pr merge --auto --merge`. Fix red nightly runs first.
