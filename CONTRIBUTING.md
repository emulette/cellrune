# Contributing

## Build and test

The pinned toolchain in `rust-toolchain.toml` and the committed lockfiles are used everywhere.
The regex functions need a C compiler for PCRE2.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
cargo test --package cellrune --lib --tests --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
```

The second `cargo test` builds the published crate with only its default features.

Python binding (from `bindings/python`, in a virtual environment):

```bash
python -m pip install --require-hashes -r requirements-dev.txt
maturin develop --release --locked
python tests/binding_contract.py   # and the other scripts in tests/
mypy --strict tests/typing_check.py
```

Node.js binding (from `bindings/node`, Node.js 22 or later):

```bash
pnpm install --frozen-lockfile
pnpm build
pnpm typecheck
pnpm test
```

## Excel conformance expectations

The Excel-saved workbooks under `conformance/` are fixed reference fixtures. When CellRune
implements a case they already contain:

1. Run `cargo run --package cellrune-integration-tests --bin check_excel_oracle --locked --
   --report <profile-directory>` for both `conformance/cellrune/online` and
   `conformance/cellrune/desktop-2021`.
2. Check that every changed classification comes from the implementation.
3. Update only the two `expectations.json` files.
4. Run the full audit (the same command without arguments) and `cargo test`.

[conformance/README.md](conformance/README.md) describes the classifications and fixture rules.

## Fuzzing

Fuzzing runs locally when a change touches the reader, writer, calculation or session code. It
needs a nightly toolchain and `cargo install cargo-fuzz --locked`:

```bash
cargo +nightly fuzz run xlsx_reader -- -max_total_time=300
```

The other targets are `formula_calculation`, `interactive_session` and `xlsx_writer_rewrite`.

## Releasing

Set the new version in every manifest (`python3 bindings/scripts/check_version_consistency.py`
lists any it misses), move the `Unreleased` entries in `CHANGELOG.md` under the new version, and
merge that to `main`. After CI passes, push a `vX.Y.Z` tag. The Release workflow checks that the
tag matches the workspace version, builds and tests the artifacts, and publishes to crates.io,
PyPI, npm, the GitHub release and the MCP registry. A version is never reused: a failure after
any upload is fixed in the next patch release.
