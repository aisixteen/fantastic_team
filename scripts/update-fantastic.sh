#!/bin/sh
# Move fantastic (every fantastic crate, one commit of branch main) to its
# newest commit, then build and test. Never commits by itself.
set -e
cd "$(dirname "$0")/.."
# Every fantastic package in the lock (all come from the one git commit).
set --
for n in $(awk -F'"' '/^name = "fantastic/{print $2}' Cargo.lock | sort -u); do
  set -- "$@" -p "$n"
done
cargo update "$@"
# the e2e crate (its own workspace) follows the same fantastic commit: its `fantastic-e2e`
sha=$(sed -n 's/^source = "git+https:\/\/github.com\/aisixteen\/fantastic?branch=main#\([0-9a-f]*\)"$/\1/p' Cargo.lock | head -1)
(cd e2e && cargo update -p fantastic-e2e --precise "$sha")
cargo build
cargo test
(cd e2e && cargo build && cargo test)
echo "fantastic now at:"
grep -A2 'name = "fantastic-kernel"' Cargo.lock | grep source
echo "commit with: git commit -am \"bump fantastic to <short sha>\""
