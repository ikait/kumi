#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MAX_NATIVE_AGGREGATE_P95_MS="${MAX_NATIVE_AGGREGATE_P95_MS:-16.0}"
MAX_VISIBLE_PAYLOAD_WALK_P95_MS="${MAX_VISIBLE_PAYLOAD_WALK_P95_MS:-0.25}"

OUTPUT="$("${ROOT_DIR}/scripts/bench-native-aggregate.sh")"
printf '%s\n' "${OUTPUT}"

NATIVE_AGGREGATE_P95_MS="$(
  printf '%s\n' "${OUTPUT}" | awk -F= '/^native_aggregate_p95_ms=/ { print $2 }'
)"
VISIBLE_PAYLOAD_WALK_P95_MS="$(
  printf '%s\n' "${OUTPUT}" | awk -F= '/^visible_payload_walk_p95_ms=/ { print $2 }'
)"

if [[ -z "${NATIVE_AGGREGATE_P95_MS}" ]]; then
  echo "missing native_aggregate_p95_ms in benchmark output" >&2
  exit 2
fi

if [[ -z "${VISIBLE_PAYLOAD_WALK_P95_MS}" ]]; then
  echo "missing visible_payload_walk_p95_ms in benchmark output" >&2
  exit 2
fi

if ! awk -v actual="${NATIVE_AGGREGATE_P95_MS}" -v max="${MAX_NATIVE_AGGREGATE_P95_MS}" 'BEGIN { exit !(actual <= max) }'; then
  echo "native_aggregate_p95_ms=${NATIVE_AGGREGATE_P95_MS} exceeds budget ${MAX_NATIVE_AGGREGATE_P95_MS}ms" >&2
  exit 1
fi

if ! awk -v actual="${VISIBLE_PAYLOAD_WALK_P95_MS}" -v max="${MAX_VISIBLE_PAYLOAD_WALK_P95_MS}" 'BEGIN { exit !(actual <= max) }'; then
  echo "visible_payload_walk_p95_ms=${VISIBLE_PAYLOAD_WALK_P95_MS} exceeds budget ${MAX_VISIBLE_PAYLOAD_WALK_P95_MS}ms" >&2
  exit 1
fi

echo "native_aggregate_p95_ms=${NATIVE_AGGREGATE_P95_MS} within budget ${MAX_NATIVE_AGGREGATE_P95_MS}ms"
echo "visible_payload_walk_p95_ms=${VISIBLE_PAYLOAD_WALK_P95_MS} within budget ${MAX_VISIBLE_PAYLOAD_WALK_P95_MS}ms"
