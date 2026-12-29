#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP_DIR="$(mktemp -d)"
# shellcheck source=scripts/native-profile-lock.sh
source "${ROOT_DIR}/scripts/native-profile-lock.sh"

cleanup() {
  pine_release_native_profile_lock "${PINE_NATIVE_PROFILE_LOCK_TOKEN:-}" || true
  rm -rf "${TMP_DIR}"
}
trap cleanup EXIT

assert_rejected() {
  local lock_file="$1"
  if pine_acquire_native_profile_lock "${lock_file}" "test-token" "test-owner"; then
    pine_release_native_profile_lock "test-token"
    echo "unsafe lock path was accepted: ${lock_file}" >&2
    exit 1
  fi
}

PRIVATE_ROOT="${TMP_DIR}/private"
mkdir "${PRIVATE_ROOT}"
chmod 700 "${PRIVATE_ROOT}"

TARGET="${TMP_DIR}/symlink-target"
printf 'must-remain-unchanged\n' >"${TARGET}"
ln -s "${TARGET}" "${PRIVATE_ROOT}/symlink.lock"
assert_rejected "${PRIVATE_ROOT}/symlink.lock"
[[ "$(cat "${TARGET}")" == "must-remain-unchanged" ]]

mkfifo "${PRIVATE_ROOT}/fifo.lock"
assert_rejected "${PRIVATE_ROOT}/fifo.lock"

mkdir "${PRIVATE_ROOT}/directory.lock"
assert_rejected "${PRIVATE_ROOT}/directory.lock"

touch "${PRIVATE_ROOT}/wide-mode.lock"
chmod 644 "${PRIVATE_ROOT}/wide-mode.lock"
assert_rejected "${PRIVATE_ROOT}/wide-mode.lock"

REAL_ROOT="${TMP_DIR}/real-root"
mkdir "${REAL_ROOT}"
chmod 700 "${REAL_ROOT}"
ln -s "${REAL_ROOT}" "${TMP_DIR}/root-link"
assert_rejected "${TMP_DIR}/root-link/root-symlink.lock"

FOREIGN_ROOT="$(python3 - <<'PY'
import os
import pathlib

for candidate in (pathlib.Path("/private/tmp"), pathlib.Path("/tmp"), pathlib.Path("/")):
    try:
        stat_result = candidate.lstat()
    except OSError:
        continue
    if candidate.is_dir() and not candidate.is_symlink() and stat_result.st_uid != os.geteuid():
        print(candidate)
        break
else:
    raise SystemExit("no foreign-owned directory is available for the negative test")
PY
)"
FOREIGN_LOCK="${FOREIGN_ROOT}/pine-native-profile-foreign-owner-$$.lock"
assert_rejected "${FOREIGN_LOCK}"
[[ ! -e "${FOREIGN_LOCK}" ]]

python3 - "${ROOT_DIR}/scripts/native_profile_lock.py" "${PRIVATE_ROOT}" <<'PY'
import importlib.util
import os
import pathlib
import stat
import sys
from unittest import mock

spec = importlib.util.spec_from_file_location("native_profile_lock", sys.argv[1])
module = importlib.util.module_from_spec(spec)
assert spec.loader is not None
spec.loader.exec_module(module)
root_fd = module.open_private_root(pathlib.Path(sys.argv[2]))
real_fstat = module.os.fstat

def foreign_file_owner(fd):
    metadata = real_fstat(fd)
    if stat.S_ISREG(metadata.st_mode):
        values = list(metadata)
        values[4] = os.geteuid() + 1
        return os.stat_result(values)
    return metadata

try:
    with mock.patch.object(module.os, "fstat", side_effect=foreign_file_owner):
        try:
            module.open_lock_file(root_fd, "foreign-file-owner.lock")
        except module.LockPathError as error:
            assert "lock file is not owned by the effective uid" in str(error)
        else:
            raise AssertionError("foreign-owned lock file was accepted")
finally:
    os.close(root_fd)
PY

VALID_LOCK="${PRIVATE_ROOT}/valid.lock"
pine_acquire_native_profile_lock "${VALID_LOCK}" "valid-token" "test-owner"
pine_release_native_profile_lock "valid-token"
[[ -f "${VALID_LOCK}" && ! -s "${VALID_LOCK}" ]]
python3 - "${VALID_LOCK}" <<'PY'
import os
import stat
import sys

assert stat.S_IMODE(os.stat(sys.argv[1]).st_mode) == 0o600
PY

assert_group_signal_keeps_lock_until_cleanup_release() {
  local signal_name="$1"
  local lock_file="${PRIVATE_ROOT}/group-${signal_name}.lock"
  local ready="${TMP_DIR}/group-${signal_name}.ready"
  local cleanup_started="${TMP_DIR}/group-${signal_name}.cleanup"
  local release="${TMP_DIR}/group-${signal_name}.release"
  local runner_pid_file="${TMP_DIR}/group-${signal_name}.pid"
  local runner_status_file="${TMP_DIR}/group-${signal_name}.status"
  local runner_log="${TMP_DIR}/group-${signal_name}.log"
  rm -f "${lock_file}" "${ready}" "${cleanup_started}" "${release}" \
    "${runner_pid_file}" "${runner_status_file}" "${runner_log}"

  python3 - "${ROOT_DIR}" "${lock_file}" "${ready}" "${cleanup_started}" \
      "${release}" "${runner_pid_file}" "${runner_status_file}" "${runner_log}" <<'PY' &
import os
import pathlib
import signal
import subprocess
import sys

root, lock_file, ready, cleanup_started, release, pid_file, status_file, log_file = sys.argv[1:]
script = r'''
set -euo pipefail
source "$1/scripts/native-profile-lock.sh"
lock_file="$2"
ready="$3"
cleanup_started="$4"
release="$5"
cleanup() {
  local status=$?
  trap - EXIT INT TERM
  touch "${cleanup_started}"
  while [[ ! -e "${release}" ]]; do sleep 0.01; done
  pine_release_native_profile_lock "group-token"
  exit "${status}"
}
trap cleanup EXIT INT TERM
pine_acquire_native_profile_lock "${lock_file}" "group-token" "group-owner"
touch "${ready}"
while true; do sleep 1; done
'''
def prepare_process_group():
    os.setsid()
    signal.signal(signal.SIGINT, signal.SIG_DFL)
    signal.signal(signal.SIGTERM, signal.SIG_DFL)

with open(log_file, "wb") as log:
    process = subprocess.Popen(
        ["bash", "-c", script, "signal-runner", root, lock_file, ready, cleanup_started, release],
        preexec_fn=prepare_process_group,
        stdout=log,
        stderr=subprocess.STDOUT,
    )
pathlib.Path(pid_file).write_text(str(process.pid), encoding="utf-8")
pathlib.Path(status_file).write_text(str(process.wait()), encoding="utf-8")
PY
  local launcher_pid=$!
  local deadline=$(( $(date +%s) + 10 ))
  while [[ (! -f "${runner_pid_file}" || ! -f "${ready}") && \
            $(date +%s) -lt ${deadline} ]]; do
    sleep 0.01
  done
  [[ -f "${runner_pid_file}" && -f "${ready}" ]]
  local runner_pid
  runner_pid="$(cat "${runner_pid_file}")"
  python3 - "${runner_pid}" "${signal_name}" <<'PY'
import os
import signal
import sys

os.killpg(int(sys.argv[1]), getattr(signal, f"SIG{sys.argv[2]}"))
PY
  while [[ ! -f "${cleanup_started}" && $(date +%s) -lt ${deadline} ]]; do
    sleep 0.01
  done
  [[ -f "${cleanup_started}" ]]

  if pine_acquire_native_profile_lock "${lock_file}" "contender-token" "contender"; then
    pine_release_native_profile_lock "contender-token"
    touch "${release}"
    wait "${launcher_pid}" 2>/dev/null || true
    echo "SIG${signal_name}: lock released before cleanup barrier completed" >&2
    exit 1
  fi

  touch "${release}"
  wait "${launcher_pid}"
  [[ -s "${runner_status_file}" ]]
  pine_acquire_native_profile_lock "${lock_file}" "after-cleanup-token" "after-cleanup"
  pine_release_native_profile_lock "after-cleanup-token"
}

assert_group_signal_keeps_lock_until_cleanup_release INT
assert_group_signal_keeps_lock_until_cleanup_release TERM

declare -F pine_assert_native_profile_lock_held >/dev/null
KILLED_HOLDER_LOCK="${PRIVATE_ROOT}/killed-holder.lock"
pine_acquire_native_profile_lock "${KILLED_HOLDER_LOCK}" "killed-token" "killed-owner"
kill -9 "${PINE_NATIVE_PROFILE_LOCK_HOLDER_PID}"
wait "${PINE_NATIVE_PROFILE_LOCK_HOLDER_PID}" 2>/dev/null || true
if pine_assert_native_profile_lock_held; then
  echo "killed holder was reported as live" >&2
  exit 1
fi
pine_release_native_profile_lock "killed-token"

echo "Native profile lock security tests passed"
