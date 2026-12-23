#!/bin/sh
# Moves CellRune to the version given in every file that names it, and opens that version's section
# of the changelog from what is under Unreleased, dated today.
#
#   scripts/bump-version.sh 0.2.3
set -eu
cd "$(dirname "$0")/.."

if [ $# -ne 1 ] || ! printf '%s\n' "$1" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+'; then
    echo "usage: scripts/bump-version.sh X.Y.Z" >&2
    exit 2
fi
NEW=$1
OLD=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
if [ "$NEW" = "$OLD" ]; then
    echo "CellRune is already $NEW" >&2
    exit 1
fi
export NEW OLD

# The workspace's version and the exact versions its crates depend on each other at.
perl -pi -e 's/^version = "\Q$ENV{OLD}\E"$/version = "$ENV{NEW}"/' \
    Cargo.toml bindings/python/pyproject.toml
perl -pi -e 's/^(cellrune[a-z-]* = \{.*version = "=)\Q$ENV{OLD}\E"/$1$ENV{NEW}"/;
    s{(target/package/cellrune-)\Q$ENV{OLD}\E"}{$1$ENV{NEW}"}' \
    crates/*/Cargo.toml bindings/*/Cargo.toml fuzz/Cargo.toml release-tests/*/Cargo.toml
cargo update --workspace --quiet
cargo update --workspace --quiet --manifest-path fuzz/Cargo.toml
# This package depends on the crate `cargo package` unpacks, which does not exist yet, so Cargo
# cannot update its lockfile.
perl -0pi -e 's/(name = "cellrune"\nversion = ")\Q$ENV{OLD}\E"/$1$ENV{NEW}"/' \
    release-tests/package-consumer/Cargo.lock

# The npm packages, and the version the generated loader requires of the native package. Only
# CellRune's own packages in the lockfile move; others there can have the same version.
perl -pi -e 's/^(  "version": ")\Q$ENV{OLD}\E"/$1$ENV{NEW}"/;
    s/("\@cellrune\/node-[a-z0-9-]+": ")\Q$ENV{OLD}\E"/$1$ENV{NEW}"/' \
    bindings/node/package.json bindings/node/npm/*/package.json
perl -0pi -e 's/(\@cellrune\/node-[a-z0-9-]+\x27:\s+specifier: )\Q$ENV{OLD}\E(?=\s)/$1$ENV{NEW}/g' \
    bindings/node/pnpm-lock.yaml
perl -pi -e 's/(bindingPackageVersion !== \x27|version mismatch, expected )\Q$ENV{OLD}\E/$1$ENV{NEW}/g' \
    bindings/node/native.js

# Every other version these files name is CellRune's.
perl -pi -e 's/(?<![\d.])\Q$ENV{OLD}\E(?!\.?\d)/$ENV{NEW}/g' \
    README.md bindings/node/README.md llms.txt
perl -pi -e 's/(for CellRune )\Q$ENV{OLD}\E/$1$ENV{NEW}/' \
    THIRD_PARTY_LICENSES.md crates/cellrune/THIRD_PARTY_LICENSES.md

DATE=$(date +%F)
export DATE
perl -pi -e 's/^## \[Unreleased\]$/## [Unreleased]\n\n## [$ENV{NEW}] - $ENV{DATE}/;
    s{^\[Unreleased\]: (.*)/compare/v(.*)\.\.\.HEAD$}{[Unreleased]: $1/compare/v$ENV{NEW}...HEAD\n[$ENV{NEW}]: $1/compare/v$2...v$ENV{NEW}}' \
    CHANGELOG.md

echo "CellRune $OLD -> $NEW; check the changes with git diff"
