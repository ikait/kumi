#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export LC_ALL=C

cd "${ROOT_DIR}"
exec cargo run --quiet -p kumi-ffi --example native_action_benchmark --release
