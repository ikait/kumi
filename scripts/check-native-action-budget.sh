#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BASELINE_FILE="${NATIVE_ACTION_BASELINE_FILE:-${ROOT_DIR}/docs/performance-baselines/native-action.env}"
BENCHMARK_RUNNER="${NATIVE_ACTION_BENCHMARK_RUNNER:-${ROOT_DIR}/scripts/bench-native-actions.sh}"
export LC_ALL=C

# shellcheck source=scripts/native-action-metrics.sh
source "${ROOT_DIR}/scripts/native-action-metrics.sh"

check_native_action_load_baseline() {
  local baseline="$1"

  CHECK_MAX_P95_MICROS="$(native_action_extract_value "${baseline}" MAX_NATIVE_ACTION_P95_MS decimal_micros)" || return $?
  CHECK_MAX_ALLOC_COUNT="$(native_action_extract_value "${baseline}" MAX_NATIVE_ACTION_ALLOC_COUNT integer)" || return $?
  CHECK_MAX_ALLOC_BYTES="$(native_action_extract_value "${baseline}" MAX_NATIVE_ACTION_ALLOC_BYTES integer)" || return $?
  CHECK_EXPECTED_SEMANTIC_COUNT="$(native_action_extract_value "${baseline}" EXPECTED_SEMANTIC_ACTION_COUNT integer)" || return $?
  CHECK_EXPECTED_PAYLOAD_BYTES="$(native_action_extract_value "${baseline}" EXPECTED_ACTION_PAYLOAD_BYTES integer)" || return $?
}

check_native_action_load_benchmark() {
  local output="$1"

  CHECK_P95_MICROS="$(native_action_extract_value "${output}" native_action_p95_ms decimal_micros)" || return $?
  CHECK_ALLOC_COUNT="$(native_action_extract_value "${output}" native_action_alloc_count integer)" || return $?
  CHECK_ALLOC_BYTES="$(native_action_extract_value "${output}" native_action_alloc_bytes integer)" || return $?
  CHECK_SEMANTIC_COUNT="$(native_action_extract_value "${output}" semantic_action_count integer)" || return $?
  CHECK_PAYLOAD_BYTES="$(native_action_extract_value "${output}" semantic_action_payload_bytes integer)" || return $?
  CHECK_HIT_BYTES="$(native_action_extract_value "${output}" hit_action_buffer_bytes integer)" || return $?
  CHECK_ACCESSIBILITY_BYTES="$(native_action_extract_value "${output}" accessibility_action_buffer_bytes integer)" || return $?
  CHECK_LINK_RECT_COUNT="$(native_action_extract_value "${output}" link_rect_count integer)" || return $?
}

check_native_action_compare() {
  if (( CHECK_P95_MICROS > CHECK_MAX_P95_MICROS )); then
    echo "native_action_p95_ms=$(native_action_format_micros "${CHECK_P95_MICROS}") exceeds budget $(native_action_format_micros "${CHECK_MAX_P95_MICROS}")ms" >&2
    return 1
  fi
  if (( CHECK_ALLOC_COUNT > CHECK_MAX_ALLOC_COUNT )); then
    echo "native_action_alloc_count=${CHECK_ALLOC_COUNT} exceeds budget ${CHECK_MAX_ALLOC_COUNT}" >&2
    return 1
  fi
  if (( CHECK_ALLOC_BYTES > CHECK_MAX_ALLOC_BYTES )); then
    echo "native_action_alloc_bytes=${CHECK_ALLOC_BYTES} exceeds budget ${CHECK_MAX_ALLOC_BYTES}" >&2
    return 1
  fi
  if [[ "${CHECK_SEMANTIC_COUNT}" != "${CHECK_EXPECTED_SEMANTIC_COUNT}" ]]; then
    echo "semantic_action_count=${CHECK_SEMANTIC_COUNT} does not match ${CHECK_EXPECTED_SEMANTIC_COUNT}" >&2
    return 1
  fi
  if [[ "${CHECK_PAYLOAD_BYTES}" != "${CHECK_EXPECTED_PAYLOAD_BYTES}" ]]; then
    echo "semantic_action_payload_bytes=${CHECK_PAYLOAD_BYTES} does not match ${CHECK_EXPECTED_PAYLOAD_BYTES}" >&2
    return 1
  fi
  if [[ "${CHECK_HIT_BYTES}" != "${CHECK_EXPECTED_PAYLOAD_BYTES}" ]]; then
    echo "hit_action_buffer_bytes=${CHECK_HIT_BYTES} does not match ${CHECK_EXPECTED_PAYLOAD_BYTES}" >&2
    return 1
  fi
  if [[ "${CHECK_ACCESSIBILITY_BYTES}" != "${CHECK_EXPECTED_PAYLOAD_BYTES}" ]]; then
    echo "accessibility_action_buffer_bytes=${CHECK_ACCESSIBILITY_BYTES} does not match ${CHECK_EXPECTED_PAYLOAD_BYTES}" >&2
    return 1
  fi
  if (( CHECK_LINK_RECT_COUNT <= CHECK_SEMANTIC_COUNT )); then
    echo "link_rect_count=${CHECK_LINK_RECT_COUNT} must exceed semantic_action_count=${CHECK_SEMANTIC_COUNT}" >&2
    return 1
  fi
}

check_native_action_budget_main() {
  local baseline
  local output

  if [[ ! -r "${BASELINE_FILE}" ]]; then
    echo "missing native action baseline: ${BASELINE_FILE}" >&2
    return 2
  fi
  baseline="$(cat "${BASELINE_FILE}")"
  check_native_action_load_baseline "${baseline}" || return $?

  if [[ ! -x "${BENCHMARK_RUNNER}" ]]; then
    echo "native action benchmark runner is not executable: ${BENCHMARK_RUNNER}" >&2
    return 2
  fi
  output="$("${BENCHMARK_RUNNER}")"
  printf '%s\n' "${output}"
  check_native_action_load_benchmark "${output}" || return $?
  check_native_action_compare || return $?

  echo "native action construction is within the recorded budget"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  check_native_action_budget_main "$@"
fi
