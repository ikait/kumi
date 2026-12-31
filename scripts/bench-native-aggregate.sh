#!/usr/bin/env bash
set -euo pipefail

ITERATIONS="${ITERATIONS:-50}"
PARAGRAPHS="${PARAGRAPHS:-180}"
REPEAT_PER_PARAGRAPH="${REPEAT_PER_PARAGRAPH:-3}"
VIEWPORT_WIDTH="${VIEWPORT_WIDTH:-360}"
VIEWPORT_HEIGHT="${VIEWPORT_HEIGHT:-720}"

cargo run -p kumi-ffi --example native_aggregate_benchmark --release -- \
  "${ITERATIONS}" \
  "${PARAGRAPHS}" \
  "${REPEAT_PER_PARAGRAPH}" \
  "${VIEWPORT_WIDTH}" \
  "${VIEWPORT_HEIGHT}"
