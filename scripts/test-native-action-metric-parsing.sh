#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export LC_ALL=C

# These scripts expose parser functions when sourced; their normal main paths remain unchanged.
# shellcheck source=scripts/check-native-action-budget.sh
source "${ROOT_DIR}/scripts/check-native-action-budget.sh"
# shellcheck source=scripts/capture-native-action-baseline.sh
source "${ROOT_DIR}/scripts/capture-native-action-baseline.sh"

valid_baseline() {
  printf '%s\n' \
    'MAX_NATIVE_ACTION_P95_MS=10.000000' \
    'MAX_NATIVE_ACTION_ALLOC_COUNT=999999999' \
    'MAX_NATIVE_ACTION_ALLOC_BYTES=999999999' \
    'EXPECTED_SEMANTIC_ACTION_COUNT=2' \
    'EXPECTED_ACTION_PAYLOAD_BYTES=62'
}

valid_benchmark() {
  printf '%s\n' \
    'native_action_p95_ms=1.000000' \
    'native_action_alloc_count=1' \
    'native_action_alloc_bytes=1' \
    'semantic_action_count=2' \
    'semantic_action_payload_bytes=62' \
    'hit_action_buffer_bytes=62' \
    'accessibility_action_buffer_bytes=62' \
    'link_rect_count=3'
}

replace_line() {
  local content="$1"
  local key="$2"
  local replacement="$3"
  printf '%s\n' "${content}" | awk -v key="${key}=" -v replacement="${replacement}" '
    index($0, key) == 1 { print replacement; next }
    { print }
  '
}

remove_line() {
  local content="$1"
  local key="$2"
  printf '%s\n' "${content}" | awk -v key="${key}=" 'index($0, key) != 1 { print }'
}

expect_status() {
  local expected_status="$1"
  local label="$2"
  local expected_message="$3"
  shift 3
  local output
  local result

  set +e
  output="$("$@" 2>&1)"
  result=$?
  set -e
  if [[ "${result}" != "${expected_status}" ]]; then
    echo "${label}: expected exit ${expected_status}, got ${result}" >&2
    printf '%s\n' "${output}" >&2
    exit 1
  fi
  if [[ -n "${expected_message}" && "${output}" != *"${expected_message}"* ]]; then
    echo "${label}: expected output containing: ${expected_message}" >&2
    printf '%s\n' "${output}" >&2
    exit 1
  fi
  printf '%s: ok\n' "${label}"
}

expect_value() {
  local expected="$1"
  local label="$2"
  shift 2
  local actual

  actual="$("$@")"
  if [[ "${actual}" != "${expected}" ]]; then
    echo "${label}: expected ${expected}, got ${actual}" >&2
    exit 1
  fi
  printf '%s: ok\n' "${label}"
}

run_budget_compare() {
  check_native_action_load_baseline "$1" || return $?
  check_native_action_load_benchmark "$2" || return $?
  check_native_action_compare
}

baseline="$(valid_baseline)"
benchmark="$(valid_benchmark)"

expect_status 0 'normal budget metrics remain accepted' '' run_budget_compare "${baseline}" "${benchmark}"
expect_status 0 'normal capture metrics remain accepted' '' capture_native_action_load_benchmark "${benchmark}"
expect_value 9007199254740991 'maximum safe integer is accepted exactly' native_action_normalize_integer boundary 9007199254740991
expect_status 2 '2^53 is rejected' 'exceeds safe maximum' native_action_normalize_integer boundary 9007199254740992
expect_status 2 '2^53 plus one is rejected' 'exceeds safe maximum' native_action_normalize_integer boundary 9007199254740993
expect_status 2 'far beyond signed range is rejected' 'exceeds safe maximum' native_action_normalize_integer boundary 999999999999999999999999999999999999
expect_value 9007199254740990 'largest scalable integer produces an exact 150% ceiling' native_action_scale_150_percent boundary 6004799503160660
expect_status 2 'capture scaling rejects unsafe input' 'cannot be scaled safely by 150%' native_action_scale_150_percent boundary 6004799503160661

safe_boundary_baseline="$(replace_line "${baseline}" MAX_NATIVE_ACTION_ALLOC_COUNT 'MAX_NATIVE_ACTION_ALLOC_COUNT=9007199254740991')"
safe_boundary_benchmark="$(replace_line "${benchmark}" native_action_alloc_count 'native_action_alloc_count=9007199254740991')"
unsafe_boundary_baseline="$(replace_line "${baseline}" MAX_NATIVE_ACTION_ALLOC_COUNT 'MAX_NATIVE_ACTION_ALLOC_COUNT=9007199254740992')"
huge_baseline="$(replace_line "${baseline}" MAX_NATIVE_ACTION_ALLOC_COUNT 'MAX_NATIVE_ACTION_ALLOC_COUNT=999999999999999999999999999999999999')"
expect_status 0 'budget compares the maximum safe integer exactly' '' run_budget_compare "${safe_boundary_baseline}" "${safe_boundary_benchmark}"
expect_status 2 'budget baseline rejects 2^53' 'exceeds safe maximum' check_native_action_load_baseline "${unsafe_boundary_baseline}"
expect_status 2 'budget baseline rejects integer far beyond signed range' 'exceeds safe maximum' check_native_action_load_baseline "${huge_baseline}"

malformed_baseline="$(replace_line "${baseline}" MAX_NATIVE_ACTION_P95_MS 'MAX_NATIVE_ACTION_P95_MS=10.000000=junk')"
duplicate_baseline="${baseline}"$'\n''MAX_NATIVE_ACTION_P95_MS=11.000000'
missing_baseline="$(remove_line "${baseline}" MAX_NATIVE_ACTION_P95_MS)"
expect_status 2 'budget baseline rejects malformed value' 'malformed decimal line' check_native_action_load_baseline "${malformed_baseline}"
expect_status 2 'budget baseline rejects duplicate key' 'found 2' check_native_action_load_baseline "${duplicate_baseline}"
expect_status 2 'budget baseline rejects missing key' 'found 0' check_native_action_load_baseline "${missing_baseline}"

for mode in missing duplicate malformed extra_separator; do
  case "${mode}" in
    missing)
      invalid_benchmark="$(remove_line "${benchmark}" native_action_p95_ms)"
      expected_message='found 0'
      ;;
    duplicate)
      invalid_benchmark="${benchmark}"$'\n''native_action_p95_ms=2.000000'
      expected_message='found 2'
      ;;
    malformed)
      invalid_benchmark="$(replace_line "${benchmark}" native_action_p95_ms 'native_action_p95_ms=not-a-number')"
      expected_message='malformed decimal line'
      ;;
    extra_separator)
      invalid_benchmark="$(replace_line "${benchmark}" native_action_p95_ms 'native_action_p95_ms=1.000000=junk')"
      expected_message='malformed decimal line'
      ;;
  esac
  expect_status 2 "budget benchmark rejects ${mode}" "${expected_message}" check_native_action_load_benchmark "${invalid_benchmark}"
  expect_status 2 "capture benchmark rejects ${mode}" "${expected_message}" capture_native_action_load_benchmark "${invalid_benchmark}"
done

unsafe_boundary_benchmark="$(replace_line "${benchmark}" native_action_alloc_bytes 'native_action_alloc_bytes=9007199254740993')"
huge_benchmark="$(replace_line "${benchmark}" native_action_alloc_bytes 'native_action_alloc_bytes=999999999999999999999999999999999999')"
unsafe_scaling_benchmark="$(replace_line "${benchmark}" native_action_alloc_bytes 'native_action_alloc_bytes=6004799503160661')"
expect_status 2 'budget benchmark rejects integer beyond 2^53 boundary' 'exceeds safe maximum' check_native_action_load_benchmark "${unsafe_boundary_benchmark}"
expect_status 2 'capture benchmark rejects integer far beyond signed range' 'exceeds safe maximum' capture_native_action_load_benchmark "${huge_benchmark}"
expect_status 2 'capture benchmark rejects integer that would produce an unsafe baseline' 'cannot be scaled safely by 150%' capture_native_action_load_benchmark "${unsafe_scaling_benchmark}"

low_latency_baseline="$(replace_line "${baseline}" MAX_NATIVE_ACTION_P95_MS 'MAX_NATIVE_ACTION_P95_MS=0.500000')"
wrong_payload_baseline="$(replace_line "${baseline}" EXPECTED_ACTION_PAYLOAD_BYTES 'EXPECTED_ACTION_PAYLOAD_BYTES=63')"
expect_status 1 'latency budget mismatch returns exit 1' 'exceeds budget' run_budget_compare "${low_latency_baseline}" "${benchmark}"
expect_status 1 'exact payload mismatch returns exit 1' 'does not match' run_budget_compare "${wrong_payload_baseline}" "${benchmark}"
