# Contributing to rowq

Thank you for your interest in contributing!

## Quick start

```sh
git clone https://github.com/denisotree/rowq
cd rowq
cargo build        # debug build
cargo test         # run all tests
cargo run -- path/to/file.csv   # run with a file
```

Requirements: the current stable Rust. CI builds with the newest stable release, which can
bring new clippy lints, so run `rustup update stable` before checking.

## How to contribute

### Reporting bugs

Use the [bug report template](.github/ISSUE_TEMPLATE/bug_report.md).
Include your OS, terminal emulator, rowq version (`rowq --version`), and the exact steps to reproduce.

### Requesting features

Use the [feature request template](.github/ISSUE_TEMPLATE/feature_request.md).
Explain the problem you're trying to solve, not just the solution you have in mind.

### Submitting a pull request

1. Fork the repository and create a branch from `master`:
   ```sh
   git checkout -b feat/my-feature
   ```
2. Make your changes. Keep commits focused — one logical change per commit.
3. Follow [Conventional Commits](https://www.conventionalcommits.org):
   ```
   feat: add export to JSON
   fix: histogram bins collapse when all values are equal
   docs: add pipe mode examples to README
   refactor: extract chart binning into separate module
   test: add sort stability test for equal values
   ```
4. Add a line under `## [Unreleased]` in `CHANGELOG.md` for anything a user would
   notice: a new feature, a changed behaviour, a fix.
5. Run the checks the way CI runs them before pushing:
   ```sh
   cargo fmt
   cargo clippy --all-targets --locked -- -D warnings
   cargo test --locked --no-fail-fast
   ```
6. Open a PR against `master`. Fill in the PR template.

## Code style

- `cargo fmt` — enforced by CI, no exceptions
- `cargo clippy --all-targets --locked -- -D warnings` — all warnings are errors in CI
- No `unwrap()` or `expect()` on user-provided input — return `Result` or show an error in the status bar
- New features touching the UI should work at terminal widths down to 80 columns

## Project structure

```
src/
  app/            — main App struct (mod.rs) and action handlers (actions/)
  types.rs        — AppMode, Action, ColumnType, ChartAgg enums
  event.rs        — keyboard → Action mapping
  sheet.rs        — Sheet and SheetStack
  theme.rs        — colour palette and styles
  data/           — DataFrame, loaders and writers (io/), expression engine, aggregators
  mcp/            — the MCP server (`rowq --mcp`)
  ui/             — ratatui rendering (table, charts, popups, bars)
docs/
  en/, ru/        — user guides in English and Russian
packaging/        — Homebrew, Debian, APT and AUR packaging files, the macOS release script
tests/            — integration tests
test_data/        — fixture files for tests
```

## Running specific tests

```sh
cargo test                          # all tests
cargo test --test data_tests        # single test file
cargo test histogram                # tests matching a pattern
```

Tests write only to the project's `.tmp`, which git ignores. `.cargo/config.toml` starts
each test binary with a system scratch directory there too, on macOS and Linux.

## Performance note

The app uses Polars LazyFrame for filtering and aggregation. When adding new data transformations, prefer `.lazy()` + `.collect()` over iterating rows manually.

## Questions

Open a [Discussion](https://github.com/denisotree/rowq/discussions) for anything that doesn't fit as a bug or feature request.
