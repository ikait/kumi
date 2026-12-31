#!/usr/bin/env bash
set -euo pipefail

ITERATIONS="${ITERATIONS:-500}"
PARAGRAPHS="${PARAGRAPHS:-120}"
REPEAT_PER_PARAGRAPH="${REPEAT_PER_PARAGRAPH:-8}"
VIEWPORT_WIDTH="${VIEWPORT_WIDTH:-360}"
VIEWPORT_HEIGHT="${VIEWPORT_HEIGHT:-720}"
ADVANCE="${ADVANCE:-10}"

cargo run -p kumi-core --example visibility_benchmark --release -- \
  "${ITERATIONS}" \
  "${PARAGRAPHS}" \
  "${REPEAT_PER_PARAGRAPH}" \
  "${VIEWPORT_WIDTH}" \
  "${VIEWPORT_HEIGHT}" \
  "${ADVANCE}"
