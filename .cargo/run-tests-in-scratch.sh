#!/bin/sh
# Runs a test binary with a system scratch directory of its own inside the project's .tmp,
# and removes it afterwards: the program under test writes there too. `cargo run` comes
# through here as well, and the program itself is started as it is.
case "${1##*/}" in
    rowq) exec "$@" ;;
esac
root=$(cd "$(dirname "$0")/.." && pwd) || exit 1
TMPDIR="$root/.tmp/test-run.$$"
mkdir -p "$TMPDIR" || exit 1
export TMPDIR
trap 'rm -rf "$TMPDIR"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
"$@"
