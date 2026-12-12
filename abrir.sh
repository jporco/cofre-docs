#!/bin/sh
set -eu
cd "$(dirname "$0")"
if [ ! -x dist/cofre-docs ]; then
    cargo build --locked
    exec ./target/debug/cofre-docs "$@"
fi
exec ./dist/cofre-docs "$@"
