#!/bin/sh
# Run after cargo test --workspace --locked --no-run on Linux and macOS.
set -eux

# Indexing with rust-analyzer takes about as long as the rest of the suite.
# Run both against the prebuilt binaries and collect both results.
member_test=reader_member_dependencies
cargo test --workspace --locked --test members -- --exact "$member_test" &
members_pid=$!
result=0
cargo test --workspace --locked -- --exact --skip "$member_test" || result=1
wait "$members_pid" || result=1
exit "$result"
