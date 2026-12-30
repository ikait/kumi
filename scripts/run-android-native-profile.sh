#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="${ROOT_DIR}/examples/native/android"
PACKAGE="dev.pine.sample"
ACTIVITY="dev.pine.sample/.PineNativeDemoActivity"
FIXED_RESULT="files/pine-profile-result.json"
PROFILE=""
WARMUP_MS="2000"
MEASURE_MS="10000"
SCROLL_SPEED="600"
ACCESSIBILITY_CADENCE_MS="250"
SERIAL="${ANDROID_SERIAL:-}"
HARNESS_VERSION="1"
ADB_TIMEOUT_SECONDS="${PINE_ADB_TIMEOUT_SECONDS:-10}"
LOGCAT_PID=""
LOCK_FILE=""
LOCK_TOKEN=""
RESULT_PATH=""
APP_OWNED=0
# shellcheck source=scripts/native-profile-lock.sh
source "${ROOT_DIR}/scripts/native-profile-lock.sh"

resolve_collector_outcome() {
  python3 "${ROOT_DIR}/scripts/native_profile_collector.py" "$@" | python3 -c '
import json
import sys

outcome = json.load(sys.stdin)
status = "none" if outcome["processExitStatus"] is None else outcome["processExitStatus"]
print(outcome["reason"], outcome["exitCode"], status)
'
}

run_bounded() {
  local timeout_seconds="$1"
  shift
  python3 - "${timeout_seconds}" "$@" <<'PY'
import subprocess
import signal
import sys

process = subprocess.Popen(sys.argv[2:])

def terminate(signum, _frame):
    process.terminate()
    try:
        process.wait(timeout=2)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()
    raise SystemExit(128 + signum)

signal.signal(signal.SIGTERM, terminate)
signal.signal(signal.SIGINT, terminate)
try:
    return_code = process.wait(timeout=float(sys.argv[1]))
except subprocess.TimeoutExpired:
    process.terminate()
    try:
        process.wait(timeout=2)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()
    raise SystemExit(124)
raise SystemExit(return_code)
PY
}

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  if [[ "${PINE_NATIVE_PROFILE_LOCK_HELD}" -eq 1 ]] && \
      ! pine_assert_native_profile_lock_held; then
    [[ ${status} -ne 0 ]] || status=1
  fi
  if [[ -n "${LOGCAT_PID}" ]]; then
    kill "${LOGCAT_PID}" 2>/dev/null || true
    wait "${LOGCAT_PID}" 2>/dev/null || true
  fi
  if [[ ${APP_OWNED} -eq 1 ]]; then
    run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" shell am force-stop "${PACKAGE}" \
      >/dev/null 2>&1 || true
  fi
  if [[ -n "${RESULT_PATH}" ]]; then
    rm -f "${RESULT_PATH}.partial" "${RESULT_PATH}.log.partial" "${RESULT_PATH}.pidof.partial"
  fi
  [[ -z "${LOCK_TOKEN}" ]] || pine_release_native_profile_lock "${LOCK_TOKEN}"
  exit "${status}"
}

trap cleanup EXIT INT TERM

usage() {
  cat >&2 <<'EOF'
Usage: scripts/run-android-native-profile.sh --profile scroll|accessibility [options]
  --serial SERIAL
  --warmup-ms N
  --measure-ms N
  --scroll-speed N
  --accessibility-cadence-ms N
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --profile) PROFILE="${2:-}"; shift 2 ;;
    --serial) SERIAL="${2:-}"; shift 2 ;;
    --warmup-ms) WARMUP_MS="${2:-}"; shift 2 ;;
    --measure-ms) MEASURE_MS="${2:-}"; shift 2 ;;
    --scroll-speed) SCROLL_SPEED="${2:-}"; shift 2 ;;
    --accessibility-cadence-ms) ACCESSIBILITY_CADENCE_MS="${2:-}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown runner argument: $1" >&2; usage; exit 2 ;;
  esac
done

[[ "${PROFILE}" == "scroll" || "${PROFILE}" == "accessibility" ]] || {
  echo "--profile must be scroll or accessibility" >&2
  exit 2
}
for value in "${WARMUP_MS}" "${MEASURE_MS}" "${ACCESSIBILITY_CADENCE_MS}"; do
  [[ "${value}" =~ ^[1-9][0-9]*$ ]] || { echo "durations must be positive integer milliseconds" >&2; exit 2; }
done
[[ "${SCROLL_SPEED}" =~ ^[0-9]+([.][0-9]+)?$ && "${SCROLL_SPEED}" != "0" ]] || {
  echo "--scroll-speed must be positive" >&2
  exit 2
}
if [[ "${PROFILE}" == "accessibility" && $((MEASURE_MS * 1000000)) -lt $((ACCESSIBILITY_CADENCE_MS * 8000000)) ]]; then
  echo "accessibility measurement must span at least eight query cadences" >&2
  exit 2
fi

command -v adb >/dev/null
command -v git >/dev/null
command -v python3 >/dev/null
if [[ -z "${SERIAL}" ]]; then
  SERIAL="$(run_bounded "${ADB_TIMEOUT_SECONDS}" adb devices | awk 'NR > 1 && $2 == "device" { print $1 }')"
fi
[[ -n "${SERIAL}" && "${SERIAL}" != *$'\n'* ]] || {
  echo "expected exactly one Android device; set ANDROID_SERIAL or --serial" >&2
  exit 2
}
ADB=(adb -s "${SERIAL}")
LOCK_KEY="$(printf '%s-%s' "${SERIAL}" "${PACKAGE}" | tr -c 'A-Za-z0-9_.-' '_')"
LOCK_ROOT="${PINE_NATIVE_PROFILE_LOCK_ROOT:-${TMPDIR:-/tmp}/pine-native-profile-locks-${EUID}}"
LOCK_FILE="${LOCK_ROOT}/android-${LOCK_KEY}.lock"
LOCK_TOKEN="$$-$(python3 -c 'import uuid; print(uuid.uuid4())')"
if pine_acquire_native_profile_lock \
    "${LOCK_FILE}" "${LOCK_TOKEN}" "${SERIAL}/${PACKAGE}"; then
  :
else
  LOCK_STATUS=$?
  if [[ ${LOCK_STATUS} -eq 1 ]]; then
    echo "Android profile runner is already active for ${SERIAL}/${PACKAGE}" >&2
  else
    echo "could not securely acquire Android profile runner lock" >&2
  fi
  exit 1
fi

run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" get-state >/dev/null

GRADLE_BIN="${GRADLE_BIN:-$(find "${HOME}/.gradle/wrapper/dists" -path '*/bin/gradle' -type f 2>/dev/null | sort -V | tail -1)}"
[[ -x "${GRADLE_BIN}" ]] || { echo "Gradle executable not found; set GRADLE_BIN" >&2; exit 2; }

cd "${ROOT_DIR}"

git_input_hash() {
  python3 - "${ROOT_DIR}" <<'PY'
import hashlib
import pathlib
import subprocess
import sys

root = pathlib.Path(sys.argv[1])
paths = subprocess.check_output(
    ["git", "-C", str(root), "ls-files", "-co", "--exclude-standard", "-z"],
).split(b"\0")
digest = hashlib.sha256()
for raw_path in sorted(path for path in paths if path):
    path = root / raw_path.decode("utf-8", "surrogateescape")
    digest.update(raw_path)
    digest.update(b"\0")
    digest.update(hashlib.sha256(path.read_bytes()).digest())
print(digest.hexdigest())
PY
}

GIT_REVISION="$(git rev-parse HEAD)"
if [[ -n "$(git status --porcelain)" ]]; then
  GIT_TREE_STATE="dirty"
else
  GIT_TREE_STATE="clean"
fi
FIXTURE_SHA="$(tr -d '[:space:]' < examples/native/profile/schema/fixture.sha256)"
FIXTURE_INPUT_HASH="$(shasum -a 256 examples/native/profile/schema/fixture.sha256 | awk '{print $1}')"
BUILD_INPUT_HASH="$(git_input_hash)"

verify_build_provenance() {
  local current_tree_state=clean
  [[ -n "$(git status --porcelain)" ]] && current_tree_state=dirty
  if [[ "$(git rev-parse HEAD)" != "${GIT_REVISION}" || \
        "${current_tree_state}" != "${GIT_TREE_STATE}" || \
        "$(git_input_hash)" != "${BUILD_INPUT_HASH}" || \
        "$(shasum -a 256 examples/native/profile/schema/fixture.sha256 | awk '{print $1}')" != "${FIXTURE_INPUT_HASH}" ]]; then
    echo "Android profile collection failed: failure=provenance_race build inputs changed during runner execution" >&2
    exit 1
  fi
}
RUN_ID="$(python3 -c 'import uuid; print(uuid.uuid4())')"
RESULT_PATH="${ROOT_DIR}/.tmp/native-profile/android/${RUN_ID}.json"
mkdir -p "$(dirname "${RESULT_PATH}")"
rm -f "${RESULT_PATH}" "${RESULT_PATH}.partial" "${RESULT_PATH}.log.partial"

"${GRADLE_BIN}" \
  -p "${ANDROID_DIR}" \
  :app:assembleProfileDebug \
  "-PpineFfiLibDir=${ROOT_DIR}/dist/android/jniLibs" \
  "-PpineGitRevision=${GIT_REVISION}" \
  "-PpineGitTreeState=${GIT_TREE_STATE}" \
  "-PpineFixtureSha256=${FIXTURE_SHA}" \
  "-PpineProfileHarnessVersion=${HARNESS_VERSION}"

verify_build_provenance

APK="${ANDROID_DIR}/app/build/outputs/apk/profile/debug/app-profile-debug.apk"
[[ -f "${APK}" ]] || { echo "profile APK was not produced" >&2; exit 1; }
verify_build_provenance
pine_assert_native_profile_lock_held
APP_OWNED=1
run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" shell am force-stop "${PACKAGE}"
run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" install -r "${APK}" >/dev/null
run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" logcat -c
run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" shell run-as "${PACKAGE}" rm -f "${FIXED_RESULT}"
pine_assert_native_profile_lock_held
run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" shell am start -W -n "${ACTIVITY}" \
  --es dev.pine.sample.PROFILE "${PROFILE}" \
  --es dev.pine.sample.RUN_ID "${RUN_ID}" \
  --es dev.pine.sample.WARMUP_MS "${WARMUP_MS}" \
  --es dev.pine.sample.MEASURE_MS "${MEASURE_MS}" \
  --es dev.pine.sample.SCROLL_SPEED "${SCROLL_SPEED}" \
  --es dev.pine.sample.ACCESSIBILITY_CADENCE_MS "${ACCESSIBILITY_CADENCE_MS}" >/dev/null

pine_assert_native_profile_lock_held
COLLECTION_TIMEOUT_SECONDS=$(( (WARMUP_MS + MEASURE_MS) / 1000 + 20 ))
run_bounded "${COLLECTION_TIMEOUT_SECONDS}" "${ADB[@]}" logcat -v raw -s PineNativeProfile:I \
  >"${RESULT_PATH}.log.partial" 2>/dev/null &
LOGCAT_PID=$!

MARKER=""
PROCESS_DISAPPEARED=0
TIMED_OUT=0
PROCESS_CHECK_FAILED=0
PROCESS_CHECK_STATUS=0
DEADLINE=$(( $(date +%s) + COLLECTION_TIMEOUT_SECONDS ))
while [[ $(date +%s) -lt ${DEADLINE} ]]; do
  MARKER="$(grep -E '^PINE_PROFILE_RESULT runId=[^ ]+ profile=[^ ]+ status=(passed|failed) errorStage=[^ ]+ path=[^ ]+$' \
      "${RESULT_PATH}.log.partial" 2>/dev/null \
    | tail -1 || true)"
  [[ -n "${MARKER}" ]] && break
  if run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" shell pidof "${PACKAGE}" \
      >"${RESULT_PATH}.pidof.partial"; then
    PROCESS_CHECK_STATUS=0
  else
    PROCESS_CHECK_STATUS=$?
  fi
  PIDOF_OUTPUT="$(tr -d '\r\n' <"${RESULT_PATH}.pidof.partial")"
  rm -f "${RESULT_PATH}.pidof.partial"
  if [[ ${PROCESS_CHECK_STATUS} -eq 124 ]]; then
    TIMED_OUT=1
    break
  elif [[ ${PROCESS_CHECK_STATUS} -ne 0 ]]; then
    PROCESS_CHECK_FAILED=1
    break
  elif [[ -z "${PIDOF_OUTPUT}" ]]; then
    PROCESS_DISAPPEARED=1
    break
  fi
  sleep 0.1
done
if [[ -z "${MARKER}" ]]; then
  if [[ ${PROCESS_DISAPPEARED} -eq 0 && ${PROCESS_CHECK_FAILED} -eq 0 && \
        ${TIMED_OUT} -eq 0 && $(date +%s) -ge ${DEADLINE} ]]; then
    TIMED_OUT=1
  fi
fi

MARKER_RUN_ID=""
MARKER_PROFILE=""
MARKER_STATUS=""
MARKER_STAGE=""
MARKER_PATH="none"
if [[ -n "${MARKER}" ]]; then
  read -r MARKER_RUN_ID MARKER_PROFILE MARKER_STATUS MARKER_STAGE MARKER_PATH < <(
    python3 - "${MARKER}" <<'PY'
import sys
import urllib.parse

parts = {}
for token in sys.argv[1].split()[1:]:
    key, value = token.split("=", 1)
    parts[key] = urllib.parse.unquote(value)
print(*(parts[key] for key in ("runId", "profile", "status", "errorStage", "path")))
PY
  )
fi

COPY_FAILED=0
if [[ -n "${MARKER}" && "${MARKER_PATH}" != "none" ]]; then
  if run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" exec-out run-as "${PACKAGE}" cat "${FIXED_RESULT}" >"${RESULT_PATH}.partial"; then
    mv "${RESULT_PATH}.partial" "${RESULT_PATH}"
  else
    COPY_FAILED=1
    rm -f "${RESULT_PATH}.partial"
  fi
elif [[ "${MARKER_STATUS}" == "passed" ]]; then
  COPY_FAILED=1
fi

COLLECTED_PROCESS_EXIT_STATUS=""
if [[ ${PROCESS_DISAPPEARED} -ne 0 ]]; then
  COLLECTED_PROCESS_EXIT_STATUS=1
elif [[ ${PROCESS_CHECK_FAILED} -ne 0 ]]; then
  COLLECTED_PROCESS_EXIT_STATUS="${PROCESS_CHECK_STATUS}"
fi
MARKER_PRESENT=1
[[ -z "${MARKER}" ]] && MARKER_PRESENT=0
COPY_SUCCEEDED=1
[[ ${COPY_FAILED} -ne 0 ]] && COPY_SUCCEEDED=0
if [[ ${COPY_SUCCEEDED} -eq 1 && -f "${RESULT_PATH}" ]]; then
  read -r FAILURE FAILURE_EXIT _ < <(
    PINE_NATIVE_PROFILE_PROCESS_EXIT_STATUS="${COLLECTED_PROCESS_EXIT_STATUS}" resolve_collector_outcome \
      --timed-out "${TIMED_OUT}" \
      --marker-present "${MARKER_PRESENT}" \
      --marker-status "${MARKER_STATUS:-missing}" \
      --copy-succeeded "${COPY_SUCCEEDED}" \
      --result "${RESULT_PATH}" \
      --schema "${ROOT_DIR}/examples/native/profile/schema/native-profile-v1.schema.json" \
      --expected-run-id "${RUN_ID}" \
      --expected-profile "${PROFILE}" \
      --expected-git-revision "${GIT_REVISION}" \
      --expected-git-tree-state "${GIT_TREE_STATE}" \
      --expected-fixture-sha "${FIXTURE_SHA}" \
      --expected-profile-harness-version "${HARNESS_VERSION}" \
      --expected-ffi-abi-version 12 \
      --expected-build-configuration profileDebug \
      --expected-platform android \
      --marker-run-id "${MARKER_RUN_ID}" \
      --marker-profile "${MARKER_PROFILE}" \
      --marker-error-stage "${MARKER_STAGE}" \
      --marker-path "${MARKER_PATH}" \
      --expected-marker-path pine-profile-result.json
  )
else
  read -r FAILURE FAILURE_EXIT _ < <(
    PINE_NATIVE_PROFILE_PROCESS_EXIT_STATUS="${COLLECTED_PROCESS_EXIT_STATUS}" resolve_collector_outcome \
      --timed-out "${TIMED_OUT}" \
      --marker-present "${MARKER_PRESENT}" \
      --marker-status "${MARKER_STATUS:-missing}" \
      --copy-succeeded "${COPY_SUCCEEDED}"
  )
fi

if [[ "${FAILURE}" != "success" ]]; then
  echo "Android profile collection failed: failure=${FAILURE} processCheckStatus=${PROCESS_CHECK_STATUS} markerStatus=${MARKER_STATUS:-missing} markerStage=${MARKER_STAGE:-none} result=${RESULT_PATH}" >&2
  exit "${FAILURE_EXIT}"
fi

pine_assert_native_profile_lock_held
printf 'RESULT_PATH=%s\n' "${RESULT_PATH}"
