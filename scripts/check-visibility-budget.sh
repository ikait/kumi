#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MAX_VISIBLE_LOOKUP_P95_MS="${MAX_VISIBLE_LOOKUP_P95_MS:-0.25}"

OUTPUT="$("${ROOT_DIR}/scripts/bench-visibility.sh")"
printf '%s\n' "${OUTPUT}"

VISIBLE_LOOKUP_P95_MS="$(
  printf '%s\n' "${OUTPUT}" | awk -F= '/^visible_lookup_p95_ms=/ { print $2 }'
)"

if [[ -z "${VISIBLE_LOOKUP_P95_MS}" ]]; then
  echo "missing visible_lookup_p95_ms in benchmark output" >&2
  exit 2
fi

if ! awk -v actual="${VISIBLE_LOOKUP_P95_MS}" -v max="${MAX_VISIBLE_LOOKUP_P95_MS}" 'BEGIN { exit !(actual <= max) }'; then
  echo "visible_lookup_p95_ms=${VISIBLE_LOOKUP_P95_MS} exceeds budget ${MAX_VISIBLE_LOOKUP_P95_MS}ms" >&2
  exit 1
fi

echo "visible_lookup_p95_ms=${VISIBLE_LOOKUP_P95_MS} within budget ${MAX_VISIBLE_LOOKUP_P95_MS}ms"
