# Contributing

[AGENTS.md](AGENTS.md) holds the rules every change follows, whether a person or an agent writes it.
Report a suspected vulnerability as [SECURITY.md](SECURITY.md) describes, not in an issue.

Commit messages have a capitalized imperative summary without a type prefix, and a body that says
what the change answers. A pull request says whether AI tools helped write it.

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

## Test fixtures

The Excel-saved workbooks under `conformance/` are fixed. When a change to a calculation result
makes the conformance audit fail, follow [conformance/README.md](conformance/README.md).

The workbooks the binding tests share are generated. After changing a generator, run it from the
repository root:

```bash
cargo run -p cellrune-integration-tests --example generate_sheet_metadata_fixture --locked
cargo run -p cellrune-integration-tests --example generate_surface_authoring_fixture --locked
cargo run -p cellrune-integration-tests --example generate_table_authoring_fixture --locked
```

## Fuzzing

Fuzzing runs locally when a change touches the reader, writer, calculation or session code. It
needs a nightly toolchain and `cargo install cargo-fuzz --locked`:

```bash
cargo +nightly fuzz run xlsx_reader -- -max_total_time=300
```

The other targets are `formula_calculation`, `interactive_session` and `xlsx_writer_rewrite`.

## Releasing

The maintainer releases in this order, each step after the one before has finished:

1. On the last code commit of the work branch, run every binding build and wait for it. A push to
   `main` builds only a part of them:

   ```bash
   gh workflow run bindings.yml --ref <branch>
   ```

2. Fast-forward `main` to the branch with `git merge --ff-only <branch>`. On `main`, run
   `scripts/bump-version.sh X.Y.Z`, which sets the version in every manifest, lockfile and install
   example and moves the `Unreleased` entries in `CHANGELOG.md` under it, and commit the result.
3. Push `main` without the tag, and wait for that commit's CI. If it fails, there is no tag: fix it
   and push again.

   ```bash
   git push origin main
   gh run list --commit "$(git rev-parse HEAD)"
   ```

4. Tag the commit CI passed:

   ```bash
   git tag -a "vX.Y.Z" -m "CellRune X.Y.Z"
   git push origin "vX.Y.Z"
   ```

The Release workflow checks that the tag matches the workspace version, builds and tests the
artifacts, and publishes to crates.io, PyPI, npm, the GitHub release and the MCP registry. A version
is never reused: a failure after any upload is fixed in the next patch release.
