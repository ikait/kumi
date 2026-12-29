#!/usr/bin/env bash
set -euo pipefail

SOURCE_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT

TEST_ROOT="${TMP_DIR}/repo"
FAKE_BIN="${TMP_DIR}/bin"
STATE_DIR="${TMP_DIR}/state"
mkdir -p \
  "${FAKE_BIN}" \
  "${STATE_DIR}" \
  "${TEST_ROOT}/examples/native/profile/schema" \
  "${TEST_ROOT}/scripts"
cp "${SOURCE_ROOT}/.gitignore" "${TEST_ROOT}/.gitignore"
cp "${SOURCE_ROOT}/scripts/run-android-native-profile.sh" "${TEST_ROOT}/scripts/"
cp "${SOURCE_ROOT}/scripts/native_profile_collector.py" "${TEST_ROOT}/scripts/"
cp "${SOURCE_ROOT}/scripts/validate-native-profile.py" "${TEST_ROOT}/scripts/"
cp "${SOURCE_ROOT}/scripts/native-profile-lock.sh" "${TEST_ROOT}/scripts/"
cp "${SOURCE_ROOT}/scripts/native_profile_lock.py" "${TEST_ROOT}/scripts/"
cp "${SOURCE_ROOT}/examples/native/profile/schema/fixture.sha256" \
  "${TEST_ROOT}/examples/native/profile/schema/"
cp "${SOURCE_ROOT}/examples/native/profile/schema/native-profile-v1.schema.json" \
  "${TEST_ROOT}/examples/native/profile/schema/"
cp "${SOURCE_ROOT}/examples/native/profile/schema/passing-scroll.json" \
  "${TEST_ROOT}/examples/native/profile/schema/"
git -C "${TEST_ROOT}" init -q
git -C "${TEST_ROOT}" config user.email pine-profile-test@example.invalid
git -C "${TEST_ROOT}" config user.name "Pine Profile Test"
git -C "${TEST_ROOT}" add .
git -C "${TEST_ROOT}" commit -qm "test fixture"

cat >"${FAKE_BIN}/gradle" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
if [[ "${PINE_TEST_SCENARIO}" == "build_failure" ]]; then
  echo "injected Gradle failure" >&2
  exit 44
fi
if [[ "${PINE_TEST_SCENARIO}" == "holder_sigkill" ]]; then
  holder_pid="$(ps -axo pid=,ppid=,command= | awk -v parent="${PPID}" \
    '$2 == parent && /native_profile_lock.py hold/ { print $1 }')"
  [[ -n "${holder_pid}" && "${holder_pid}" != *$'\n'* ]]
  kill -9 "${holder_pid}"
  : >"${PINE_TEST_STATE}/holder-killed"
fi
if [[ "${PINE_TEST_SCENARIO}" == "sigkill_lock" ]]; then
  printf '%s\n' "$$" >"${PINE_TEST_STATE}/sigkill-foreground-pid"
  sh -c 'trap "" HUP INT TERM; while [ ! -e "$1" ]; do sleep 0.05; done' \
    sh "${PINE_TEST_STATE}/sigkill-release" &
  printf '%s\n' "$!" >"${PINE_TEST_STATE}/sigkill-background-pid"
  trap '' HUP INT TERM
  while [[ ! -e "${PINE_TEST_STATE}/sigkill-release" ]]; do sleep 0.05; done
  exit 91
fi
if [[ "${PINE_TEST_SCENARIO}" == "concurrent_lock" ]]; then
  sleep 1
fi
mkdir -p "${PINE_TEST_ROOT}/examples/native/android/app/build/outputs/apk/profile/debug"
: >"${PINE_TEST_ROOT}/examples/native/android/app/build/outputs/apk/profile/debug/app-profile-debug.apk"
if [[ "${PINE_TEST_SCENARIO}" == "build_dirty_race" ]]; then
  printf '# changed during build\n' >>"${PINE_TEST_ROOT}/.gitignore"
elif [[ "${PINE_TEST_SCENARIO}" == "build_head_race" ]]; then
  git -C "${PINE_TEST_ROOT}" commit --allow-empty -qm "concurrent build input change"
fi
SH

cat >"${FAKE_BIN}/adb" <<'SH'
#!/usr/bin/env bash
set -euo pipefail

if [[ "${1:-}" == "-s" ]]; then
  shift 2
fi
printf '%s\n' "$*" >>"${PINE_TEST_STATE}/adb-calls"
case "${1:-}" in
  get-state)
    if [[ "${PINE_TEST_SCENARIO}" == "adb_timeout" ]]; then
      sleep 2
    fi
    echo device
    ;;
  install)
    if [[ "${PINE_TEST_SCENARIO}" == "install_failure" ]]; then
      exit 41
    fi
    ;;
  logcat)
    if [[ "${2:-}" == "-c" ]]; then
      exit 0
    fi
    if [[ "${PINE_TEST_SCENARIO}" == "process_exit" || \
          "${PINE_TEST_SCENARIO}" == "pidof_timeout" || \
          "${PINE_TEST_SCENARIO}" == "pidof_error" || \
          "${PINE_TEST_SCENARIO}" == "timeout" || \
          "${PINE_TEST_SCENARIO}" == "marker_missing" ]]; then
      if [[ "${PINE_TEST_SCENARIO}" == pidof_* || "${PINE_TEST_SCENARIO}" == "process_exit" ]]; then
        trap ': >"${PINE_TEST_STATE}/logcat-reaped"; exit 0' TERM INT
        : >"${PINE_TEST_STATE}/logcat-started"
        while true; do sleep 1; done
      fi
      exit 0
    fi
    run_id="$(cat "${PINE_TEST_STATE}/run-id")"
    status=passed
    stage=none
    if [[ "${PINE_TEST_SCENARIO}" == failed_* ]]; then
      status=failed
      stage=draw
    fi
    printf 'PINE_PROFILE_RESULT runId=%s profile=scroll status=%s errorStage=%s path=pine-profile-result.json\n' \
      "${run_id}" "${status}" "${stage}"
    ;;
  shell)
    shift
    if [[ "${1:-}" == "pidof" ]]; then
      if [[ "${PINE_TEST_SCENARIO}" == "pidof_timeout" ]]; then
        sleep 2
      elif [[ "${PINE_TEST_SCENARIO}" == "pidof_error" ]]; then
        echo "injected pidof adb failure" >&2
        exit 42
      fi
      [[ "${PINE_TEST_SCENARIO}" != "process_exit" && ! -f "${PINE_TEST_STATE}/stopped" ]] && echo 4321
      exit 0
    fi
    if [[ "${1:-}" == "am" && "${2:-}" == "force-stop" ]]; then
      : >"${PINE_TEST_STATE}/stopped"
      exit 0
    fi
    if [[ "${1:-}" == "am" && "${2:-}" == "start" ]]; then
      rm -f "${PINE_TEST_STATE}/stopped"
      while [[ $# -gt 0 ]]; do
        if [[ "$1" == "dev.pine.sample.RUN_ID" ]]; then
          printf '%s' "$2" >"${PINE_TEST_STATE}/run-id"
          break
        fi
        shift
      done
    fi
    ;;
  exec-out)
    if [[ "${PINE_TEST_SCENARIO}" == "success_copy_failure" ]]; then
      exit 31
    fi
    if [[ "${PINE_TEST_SCENARIO}" == "failed_malformed" || \
          "${PINE_TEST_SCENARIO}" == "success_malformed" ]]; then
      printf '{malformed'
      exit 0
    fi
    python3 - "${PINE_TEST_ROOT}/examples/native/profile/schema/passing-scroll.json" <<'PY'
import json
import os
import pathlib
import sys

result = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
scenario = os.environ["PINE_TEST_SCENARIO"]
result["runId"] = pathlib.Path(os.environ["PINE_TEST_STATE"], "run-id").read_text()
result["platform"] = {
    "name": "android",
    "osVersion": "16",
    "deviceModel": "fixture",
    "isSimulatorOrEmulator": True,
}
result["build"].update({
    "gitRevision": os.environ["PINE_TEST_REVISION"],
    "gitTreeState": os.environ["PINE_TEST_FIXTURE_TREE_STATE"],
    "buildConfiguration": "profileDebug",
    "ffiAbiVersion": 11,
    "profileHarnessVersion": 1,
})
result["display"].update({
    "maximumRefreshRateHz": 120.0,
    "activeDisplayModeRefreshRateHz": 120.0,
    "observedEffectiveRefreshRateHz": 120.0,
    "requestedFrameRateRangeHz": {"min": 120.0, "max": 120.0, "preferred": 120.0},
    "cadenceSource": "display_mode",
    "nominalPeriodNs": 8333333,
    "callbackStartOffsetNs": [0, 8333333],
    "callbackIntervalNs": [8333333],
    "scheduledPeriodNs": [],
    "displayModeId": [1, 1],
    "displayModeRefreshRateHz": [120.0, 120.0],
    "displayModeChangeCount": 0,
    "sampleOverflowCount": 0,
    "summaryMs": {"p50": 8.333333, "p95": 8.333333, "p99": 8.333333, "max": 8.333333},
    "estimatedMissedPeriods": 0,
    "missedEstimateUnavailableReason": None,
})
result["footprint"]["metric"] = "pss"
result["baselineEligibility"] = {
    "physicalDevice": False,
    "lowPowerModeDisabled": True,
    "cleanGitTree": os.environ["PINE_TEST_FIXTURE_TREE_STATE"] == "clean",
    "displayModeStable": True,
    "requestedOrScheduledCadenceAtLeast115Hz": True,
    "eligibleFor120HzBaseline": False,
}
if scenario.startswith("failed_"):
    result["status"] = "failed"
    result["error"] = {"stage": "draw", "message": "injected draw failure"}
if scenario == "failed_provenance_mismatch":
    result["build"]["gitRevision"] = "0" * 40
if scenario == "success_provenance_mismatch":
    result["fixture"]["utf8Sha256"] = "0" * 64
if scenario == "success_schema_shape":
    del result["status"]
if scenario == "success_nan":
    result["configuration"]["scrollSpeedLogicalPxPerSecond"] = float("nan")
if scenario == "failed_tree_state_mismatch":
    result["build"]["gitTreeState"] = (
        "dirty" if result["build"]["gitTreeState"] == "clean" else "clean"
    )
    result["baselineEligibility"]["cleanGitTree"] = result["build"]["gitTreeState"] == "clean"
encoded = json.dumps(result, separators=(",", ":"))
if scenario == "success_duplicate_status":
    encoded = encoded.replace('"status":"passed"', '"status":"passed","status":"passed"', 1)
elif scenario == "success_duplicate_provenance":
    encoded = encoded.replace('"build":{', '"build":{"gitRevision":"duplicate",', 1)
elif scenario == "success_duplicate_nested":
    encoded = encoded.replace('"configuration":{', '"configuration":{"warmupDurationNs":0,', 1)
sys.stdout.write(encoded)
PY
    ;;
  *)
    echo "unexpected fake adb command: $*" >&2
    exit 97
    ;;
esac
SH

cat >"${FAKE_BIN}/date" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
if [[ "$*" == "+%s" && \
      ("${PINE_TEST_SCENARIO}" == "timeout" || "${PINE_TEST_SCENARIO}" == "marker_missing") ]]; then
  count_file="${PINE_TEST_STATE}/date-count"
  count=0
  [[ -f "${count_file}" ]] && count="$(cat "${count_file}")"
  printf '%s' "$((count + 1))" >"${count_file}"
  if [[ ${count} -eq 0 ]]; then
    echo 100
  elif [[ "${PINE_TEST_SCENARIO}" == "marker_missing" && ${count} -ge 2 ]]; then
    echo 110
  else
    echo 121
  fi
  exit 0
fi
exec /bin/date "$@"
SH

chmod +x "${FAKE_BIN}/adb" "${FAKE_BIN}/date" "${FAKE_BIN}/gradle"

export PATH="${FAKE_BIN}:${PATH}"
export PINE_TEST_ROOT="${TEST_ROOT}"
export PINE_TEST_STATE="${STATE_DIR}"
export PINE_NATIVE_PROFILE_LOCK_ROOT="${TMP_DIR}/native-profile-locks"
export PINE_TEST_REVISION
PINE_TEST_REVISION="$(git -C "${TEST_ROOT}" rev-parse HEAD)"
export GRADLE_BIN="${FAKE_BIN}/gradle"

current_tree_state() {
  if [[ -n "$(git -C "${TEST_ROOT}" status --porcelain)" ]]; then
    echo dirty
  else
    echo clean
  fi
}

set_tree_state() {
  local expected="$1"
  rm -f "${TEST_ROOT}/dirty-marker"
  if [[ "${expected}" == "dirty" ]]; then
    printf 'dirty\n' >"${TEST_ROOT}/dirty-marker"
  fi
  [[ "$(current_tree_state)" == "${expected}" ]]
}

run_failure_case() {
  local scenario="$1"
  local primary="$2"
  shift 2
  local output
  export PINE_TEST_SCENARIO="${scenario}"
  export PINE_TEST_FIXTURE_TREE_STATE
  PINE_TEST_FIXTURE_TREE_STATE="$(current_tree_state)"
  rm -f "${STATE_DIR}/date-count" "${STATE_DIR}/run-id" "${STATE_DIR}/stopped" \
    "${STATE_DIR}/adb-calls" "${STATE_DIR}/logcat-started" "${STATE_DIR}/logcat-reaped"
  if output="$(PINE_ADB_TIMEOUT_SECONDS="${PINE_TEST_ADB_TIMEOUT_SECONDS:-10}" \
      ANDROID_SERIAL=fixture-5554 "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
      --profile scroll --warmup-ms 1 --measure-ms 1 2>&1)"; then
    echo "${scenario}: runner unexpectedly passed" >&2
    exit 1
  fi
  [[ "${output}" == *"failure=${primary}"* ]] || {
    echo "${scenario}: wrong primary failure" >&2
    printf '%s\n' "${output}" >&2
    exit 1
  }
  for expected in "$@"; do
    [[ "${output}" == *"${expected}"* ]] || {
      echo "${scenario}: missing diagnostic ${expected}" >&2
      printf '%s\n' "${output}" >&2
      exit 1
    }
  done
}

assert_collection_cleanup() {
  local lock_file="${PINE_NATIVE_PROFILE_LOCK_ROOT}/android-fixture-5554-dev.pine.sample.lock"
  [[ -f "${STATE_DIR}/stopped" ]]
  [[ -f "${STATE_DIR}/logcat-started" && -f "${STATE_DIR}/logcat-reaped" ]]
  [[ -f "${lock_file}" && ! -s "${lock_file}" ]]
}

assert_no_force_stop() {
  if [[ -f "${STATE_DIR}/adb-calls" ]] && grep -q 'shell am force-stop dev.pine.sample' "${STATE_DIR}/adb-calls"; then
    echo "${PINE_TEST_SCENARIO}: cleanup stopped an app before runner ownership" >&2
    cat "${STATE_DIR}/adb-calls" >&2
    exit 1
  fi
}

run_preownership_failure_case() {
  local scenario="$1"
  export PINE_TEST_SCENARIO="${scenario}"
  export PINE_TEST_FIXTURE_TREE_STATE
  PINE_TEST_FIXTURE_TREE_STATE="$(current_tree_state)"
  rm -f "${STATE_DIR}/adb-calls" "${STATE_DIR}/stopped"
  if ANDROID_SERIAL=fixture-5554 "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
      --profile scroll --warmup-ms 1 --measure-ms 1 >/dev/null 2>&1; then
    echo "${scenario}: runner unexpectedly passed" >&2
    exit 1
  fi
  assert_no_force_stop
}

assert_holder_death_fails_before_device_ownership() {
  export PINE_TEST_SCENARIO=holder_sigkill
  export PINE_TEST_FIXTURE_TREE_STATE
  PINE_TEST_FIXTURE_TREE_STATE="$(current_tree_state)"
  rm -f "${STATE_DIR}/adb-calls" "${STATE_DIR}/stopped" \
    "${STATE_DIR}/holder-killed"
  local output
  if output="$(ANDROID_SERIAL=fixture-5554 \
      "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
      --profile scroll --warmup-ms 1 --measure-ms 1 2>&1)"; then
    echo "holder SIGKILL: Android runner unexpectedly passed" >&2
    exit 1
  fi
  [[ -f "${STATE_DIR}/holder-killed" ]]
  [[ "${output}" == *"native profile lock holder exited unexpectedly"* ]] || {
    printf '%s\n' "${output}" >&2
    exit 1
  }
  assert_no_force_stop
}

run_owned_failure_case() {
  local scenario="$1"
  export PINE_TEST_SCENARIO="${scenario}"
  export PINE_TEST_FIXTURE_TREE_STATE
  PINE_TEST_FIXTURE_TREE_STATE="$(current_tree_state)"
  rm -f "${STATE_DIR}/adb-calls" "${STATE_DIR}/stopped"
  if ANDROID_SERIAL=fixture-5554 "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
      --profile scroll --warmup-ms 1 --measure-ms 1 >/dev/null 2>&1; then
    echo "${scenario}: runner unexpectedly passed" >&2
    exit 1
  fi
  [[ -f "${STATE_DIR}/stopped" ]] || {
    echo "${scenario}: cleanup did not stop the runner-owned app" >&2
    cat "${STATE_DIR}/adb-calls" >&2
    exit 1
  }
}

run_success_case() {
  local output
  export PINE_TEST_SCENARIO=success
  export PINE_TEST_FIXTURE_TREE_STATE
  PINE_TEST_FIXTURE_TREE_STATE="$(current_tree_state)"
  rm -f "${STATE_DIR}/date-count" "${STATE_DIR}/run-id" "${STATE_DIR}/stopped" "${STATE_DIR}/adb-calls"
  output="$(ANDROID_SERIAL=fixture-5554 "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
      --profile scroll --warmup-ms 1 --measure-ms 1 2>&1)"
  [[ "${output}" == RESULT_PATH=* ]]
  local result_path="${output#RESULT_PATH=}"
  [[ ! -e "${result_path}.partial" && ! -e "${result_path}.log.partial" ]]
  [[ -f "${STATE_DIR}/stopped" ]] || {
    echo "success: profile process was not force-stopped by cleanup" >&2
    exit 1
  }
  [[ -z "$(PATH="${FAKE_BIN}:${PATH}" adb -s fixture-5554 shell pidof dev.pine.sample)" ]]
}

assert_device_locking_and_adb_timeout() {
  local lock_file="${PINE_NATIVE_PROFILE_LOCK_ROOT}/android-fixture-5554-dev.pine.sample.lock"
  local ready="${STATE_DIR}/android-lock-ready"
  local complete="${STATE_DIR}/android-lock-complete"
  local completed="${STATE_DIR}/android-lock-completed"
  local release="${STATE_DIR}/android-lock-release"
  local output
  mkdir -p "${PINE_NATIVE_PROFILE_LOCK_ROOT}"
  chmod 700 "${PINE_NATIVE_PROFILE_LOCK_ROOT}"
  rm -f "${lock_file}" "${ready}" "${complete}" "${completed}" "${release}"
  python3 - "${lock_file}" "${ready}" "${complete}" "${completed}" "${release}" <<'PY' &
import fcntl
import os
import pathlib
import sys
import time

lock_file, ready, complete, completed, release = sys.argv[1:]
fd = os.open(lock_file, os.O_RDWR | os.O_CREAT, 0o600)
fcntl.flock(fd, fcntl.LOCK_EX)
os.ftruncate(fd, 0)
pathlib.Path(ready).touch()
while not pathlib.Path(complete).exists():
    time.sleep(0.01)
os.write(fd, b"pid=fixture\ntoken=other-run\n")
pathlib.Path(completed).touch()
while not pathlib.Path(release).exists():
    time.sleep(0.01)
os.close(fd)
PY
  local owner_pid=$!
  while [[ ! -e "${ready}" ]]; do sleep 0.01; done
  export PINE_TEST_SCENARIO=success
  rm -f "${STATE_DIR}/adb-calls" "${STATE_DIR}/stopped"
  if output="$(ANDROID_SERIAL=fixture-5554 "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
      --profile scroll --warmup-ms 1 --measure-ms 1 2>&1)"; then
    echo "active lock: runner unexpectedly passed" >&2
    touch "${release}"
    wait "${owner_pid}" 2>/dev/null || true
    exit 1
  fi
  [[ "${output}" == *"already active"* ]]
  assert_no_force_stop
  touch "${complete}"
  while [[ ! -e "${completed}" ]]; do sleep 0.01; done
  if output="$(ANDROID_SERIAL=fixture-5554 "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
      --profile scroll --warmup-ms 1 --measure-ms 1 2>&1)"; then
    echo "completed lock: runner unexpectedly passed" >&2
    touch "${release}"
    wait "${owner_pid}" 2>/dev/null || true
    exit 1
  fi
  [[ "${output}" == *"already active"* ]]
  assert_no_force_stop
  touch "${release}"
  wait "${owner_pid}" 2>/dev/null || true

  export PINE_TEST_FIXTURE_TREE_STATE
  PINE_TEST_FIXTURE_TREE_STATE="$(current_tree_state)"
  run_success_case

  export PINE_TEST_SCENARIO=adb_timeout
  if PINE_ADB_TIMEOUT_SECONDS=0.1 ANDROID_SERIAL=fixture-5554 \
      "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
      --profile scroll --warmup-ms 1 --measure-ms 1 >/dev/null 2>&1; then
    echo "adb timeout: runner unexpectedly passed" >&2
    exit 1
  fi
}

assert_concurrent_device_locking() {
  local barrier="${STATE_DIR}/android-concurrent-go"
  local output_one="${STATE_DIR}/android-concurrent-one.log"
  local output_two="${STATE_DIR}/android-concurrent-two.log"
  local status_one="${STATE_DIR}/android-concurrent-one.status"
  local status_two="${STATE_DIR}/android-concurrent-two.status"
  rm -f "${barrier}" "${output_one}" "${output_two}" "${status_one}" "${status_two}" \
    "${STATE_DIR}/adb-calls"
  export PINE_TEST_SCENARIO=concurrent_lock
  export PINE_TEST_FIXTURE_TREE_STATE
  PINE_TEST_FIXTURE_TREE_STATE="$(current_tree_state)"
  (
    while [[ ! -e "${barrier}" ]]; do sleep 0.01; done
    set +e
    ANDROID_SERIAL=fixture-5554 "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
      --profile scroll --warmup-ms 1 --measure-ms 1 >"${output_one}" 2>&1
    printf '%s\n' "$?" >"${status_one}"
  ) &
  local first=$!
  (
    while [[ ! -e "${barrier}" ]]; do sleep 0.01; done
    set +e
    ANDROID_SERIAL=fixture-5554 "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
      --profile scroll --warmup-ms 1 --measure-ms 1 >"${output_two}" 2>&1
    printf '%s\n' "$?" >"${status_two}"
  ) &
  local second=$!
  touch "${barrier}"
  wait "${first}" "${second}"
  [[ "$(sort "${status_one}" "${status_two}")" == $'0\n1' ]]
  [[ $(grep -c '^get-state$' "${STATE_DIR}/adb-calls") -eq 1 ]]
  grep -q 'already active' "${output_one}" "${output_two}"
}

assert_sigkill_releases_lock_with_children_alive() {
  rm -f "${STATE_DIR}/sigkill-foreground-pid" "${STATE_DIR}/sigkill-background-pid" \
    "${STATE_DIR}/sigkill-release" "${STATE_DIR}/sigkill-runner.log"
  export PINE_TEST_FIXTURE_TREE_STATE
  PINE_TEST_FIXTURE_TREE_STATE="$(current_tree_state)"
  PINE_TEST_SCENARIO=sigkill_lock ANDROID_SERIAL=fixture-5554 \
    "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
    --profile scroll --warmup-ms 1 --measure-ms 1 >"${STATE_DIR}/sigkill-runner.log" 2>&1 &
  local runner_pid=$!
  local deadline=$(( $(date +%s) + 10 ))
  while [[ (! -f "${STATE_DIR}/sigkill-foreground-pid" || \
            ! -f "${STATE_DIR}/sigkill-background-pid") && $(date +%s) -lt ${deadline} ]]; do
    sleep 0.01
  done
  [[ -f "${STATE_DIR}/sigkill-foreground-pid" && -f "${STATE_DIR}/sigkill-background-pid" ]]
  local foreground_pid
  local background_pid
  foreground_pid="$(cat "${STATE_DIR}/sigkill-foreground-pid")"
  background_pid="$(cat "${STATE_DIR}/sigkill-background-pid")"
  kill -9 "${runner_pid}"
  wait "${runner_pid}" 2>/dev/null || true
  kill -0 "${foreground_pid}"
  kill -0 "${background_pid}"
  sleep 0.1

  local output
  local second_status=0
  output="$(PINE_TEST_SCENARIO=success ANDROID_SERIAL=fixture-5554 \
    "${TEST_ROOT}/scripts/run-android-native-profile.sh" \
    --profile scroll --warmup-ms 1 --measure-ms 1 2>&1)" || second_status=$?
  touch "${STATE_DIR}/sigkill-release"
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    if ! kill -0 "${foreground_pid}" 2>/dev/null && ! kill -0 "${background_pid}" 2>/dev/null; then
      break
    fi
    sleep 0.05
  done
  kill "${foreground_pid}" "${background_pid}" 2>/dev/null || true
  [[ ${second_status} -eq 0 ]] || { printf '%s\n' "${output}" >&2; return 1; }
  [[ "${output}" == RESULT_PATH=* ]]
}

set_tree_state clean
run_success_case
run_failure_case failed_valid marker_reported
run_failure_case failed_malformed marker_reported
run_failure_case failed_provenance_mismatch marker_reported
run_failure_case success_copy_failure copy
run_failure_case success_malformed malformed_json
run_failure_case success_nan malformed_json
run_failure_case success_duplicate_status malformed_json
run_failure_case success_duplicate_provenance malformed_json
run_failure_case success_duplicate_nested malformed_json
run_failure_case success_schema_shape schema_mismatch
run_failure_case success_provenance_mismatch provenance_mismatch
run_failure_case process_exit process_exit
assert_collection_cleanup
PINE_TEST_ADB_TIMEOUT_SECONDS=0.1 run_failure_case pidof_timeout timeout
assert_collection_cleanup
run_failure_case pidof_error process_exit
assert_collection_cleanup
run_failure_case timeout timeout
run_failure_case marker_missing marker_missing

set_tree_state clean
run_preownership_failure_case build_failure
assert_holder_death_fails_before_device_ownership
run_owned_failure_case install_failure
set_tree_state clean
run_failure_case build_dirty_race provenance_race
assert_no_force_stop
git -C "${TEST_ROOT}" checkout -q -- .gitignore
set_tree_state clean
run_failure_case build_head_race provenance_race
assert_no_force_stop
PINE_TEST_REVISION="$(git -C "${TEST_ROOT}" rev-parse HEAD)"

for tree_state in clean dirty; do
  set_tree_state "${tree_state}"
  run_failure_case failed_tree_state_match marker_reported
  run_failure_case failed_tree_state_mismatch marker_reported
done

set_tree_state clean
assert_device_locking_and_adb_timeout
set_tree_state clean
assert_concurrent_device_locking
set_tree_state clean
assert_sigkill_releases_lock_with_children_alive

echo "Android native profile runner collector tests passed"
