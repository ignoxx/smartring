#!/usr/bin/env bash
# Regenerates web/src/api/types from the Rust API types (ts-rs exports them during `cargo test`).
# ts-rs maps i64 to `bigint`; ours are timestamps and counts and arrive as JSON numbers.
set -euo pipefail
cd "$(dirname "$0")/.."
rm -rf web/src/api/types
TS_RS_EXPORT_DIR="$PWD/web/src/api/types" cargo test -q -p server export_bindings >/dev/null
sed -i 's/\bbigint\b/number/g' web/src/api/types/*.ts
echo "types written to web/src/api/types"
