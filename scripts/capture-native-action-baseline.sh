#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BENCHMARK_RUNNER="${NATIVE_ACTION_BENCHMARK_RUNNER:-${ROOT_DIR}/scripts/bench-native-actions.sh}"
export LC_ALL=C

# shellcheck source=scripts/native-action-metrics.sh
source "${ROOT_DIR}/scripts/native-action-metrics.sh"

capture_native_action_load_benchmark() {
  local output="$1"

  CAPTURE_P95_MICROS="$(native_action_extract_value "${output}" native_action_p95_ms decimal_micros)" || return $?
  CAPTURE_ALLOC_COUNT="$(native_action_extract_value "${output}" native_action_alloc_count integer)" || return $?
  CAPTURE_ALLOC_BYTES="$(native_action_extract_value "${output}" native_action_alloc_bytes integer)" || return $?
  CAPTURE_SEMANTIC_COUNT="$(native_action_extract_value "${output}" semantic_action_count integer)" || return $?
  CAPTURE_PAYLOAD_BYTES="$(native_action_extract_value "${output}" semantic_action_payload_bytes integer)" || return $?
  CAPTURE_HIT_BYTES="$(native_action_extract_value "${output}" hit_action_buffer_bytes integer)" || return $?
  CAPTURE_ACCESSIBILITY_BYTES="$(native_action_extract_value "${output}" accessibility_action_buffer_bytes integer)" || return $?
  CAPTURE_LINK_RECT_COUNT="$(native_action_extract_value "${output}" link_rect_count integer)" || return $?

  native_action_require_scalable_integer native_action_p95_micros "${CAPTURE_P95_MICROS}" || return $?
  native_action_require_scalable_integer native_action_alloc_count "${CAPTURE_ALLOC_COUNT}" || return $?
  native_action_require_scalable_integer native_action_alloc_bytes "${CAPTURE_ALLOC_BYTES}" || return $?

  if [[ "${CAPTURE_SEMANTIC_COUNT}" != "2" || "${CAPTURE_HIT_BYTES}" != "${CAPTURE_PAYLOAD_BYTES}" || "${CAPTURE_ACCESSIBILITY_BYTES}" != "${CAPTURE_PAYLOAD_BYTES}" ]]; then
    echo "native action benchmark structural invariant failed" >&2
    return 2
  fi
  if (( CAPTURE_LINK_RECT_COUNT <= CAPTURE_SEMANTIC_COUNT )); then
    echo "native action benchmark did not produce wrapped link rectangles" >&2
    return 2
  fi
}

capture_native_action_baseline_main() {
  local output
  local max_p95_micros=0
  local max_alloc_count=0
  local max_alloc_bytes=0
  local expected_semantic_count=""
  local expected_payload_bytes=""
  local max_p95_budget
  local max_alloc_count_budget
  local max_alloc_bytes_budget

  cd "${ROOT_DIR}"
  if [[ -n "$(git status --porcelain=v1 --untracked-files=all)" ]]; then
    echo "native action baseline capture requires a clean worktree" >&2
    return 2
  fi
  if [[ ! -x "${BENCHMARK_RUNNER}" ]]; then
    echo "native action benchmark runner is not executable: ${BENCHMARK_RUNNER}" >&2
    return 2
  fi

  for _ in 1 2 3 4 5; do
    output="$("${BENCHMARK_RUNNER}")"
    capture_native_action_load_benchmark "${output}" || return $?

    if [[ -n "${expected_semantic_count}" && "${CAPTURE_SEMANTIC_COUNT}" != "${expected_semantic_count}" ]]; then
      echo "semantic_action_count changed between capture runs" >&2
      return 2
    fi
    if [[ -n "${expected_payload_bytes}" && "${CAPTURE_PAYLOAD_BYTES}" != "${expected_payload_bytes}" ]]; then
      echo "semantic_action_payload_bytes changed between capture runs" >&2
      return 2
    fi

    if (( CAPTURE_P95_MICROS > max_p95_micros )); then
      max_p95_micros="${CAPTURE_P95_MICROS}"
    fi
    if (( CAPTURE_ALLOC_COUNT > max_alloc_count )); then
      max_alloc_count="${CAPTURE_ALLOC_COUNT}"
    fi
    if (( CAPTURE_ALLOC_BYTES > max_alloc_bytes )); then
      max_alloc_bytes="${CAPTURE_ALLOC_BYTES}"
    fi
    expected_semantic_count="${CAPTURE_SEMANTIC_COUNT}"
    expected_payload_bytes="${CAPTURE_PAYLOAD_BYTES}"
  done

  max_p95_budget="$(native_action_scale_150_percent native_action_p95_micros "${max_p95_micros}")" || return $?
  max_alloc_count_budget="$(native_action_scale_150_percent native_action_alloc_count "${max_alloc_count}")" || return $?
  max_alloc_bytes_budget="$(native_action_scale_150_percent native_action_alloc_bytes "${max_alloc_bytes}")" || return $?

  printf 'MAX_NATIVE_ACTION_P95_MS=%s\n' "$(native_action_format_micros "${max_p95_budget}")"
  printf 'MAX_NATIVE_ACTION_ALLOC_COUNT=%s\n' "${max_alloc_count_budget}"
  printf 'MAX_NATIVE_ACTION_ALLOC_BYTES=%s\n' "${max_alloc_bytes_budget}"
  printf 'EXPECTED_SEMANTIC_ACTION_COUNT=%s\n' "${expected_semantic_count}"
  printf 'EXPECTED_ACTION_PAYLOAD_BYTES=%s\n' "${expected_payload_bytes}"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  capture_native_action_baseline_main "$@"
fi
