#!/bin/sh
# Full workspace checks for pull requests and main. Run before committing.
set -eux
cargo fmt --all --check
shellcheck dev install.sh scripts/*.sh scripts/tests/*.sh
sh scripts/tests/install-rollback.sh
sh scripts/tests/distribution.sh
sh scripts/tests/release.sh

cargo clippy --workspace --all-targets --locked -- -D warnings
if [ "${GITHUB_ACTIONS:-}" != true ]; then
    exec cargo test --workspace --locked
fi

# A fresh rust-analyzer index takes about as long as the rest of the tests.
# Build first so both runs reuse the same binaries. Always collect both results.
cargo test --workspace --locked --no-run
member_test=reader_member_dependencies
cargo test --workspace --locked --test members -- --exact "$member_test" &
members_pid=$!
result=0
cargo test --workspace --locked -- --exact --skip "$member_test" || result=1
wait "$members_pid" || result=1
exit "$result"
