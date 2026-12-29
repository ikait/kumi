#!/usr/bin/env bash
# Only the dedicated Python holder opens the lock file. Runner children inherit
# no lock descriptor, so the holder can release immediately when its parent dies.

PINE_NATIVE_PROFILE_LOCK_HELD=0
PINE_NATIVE_PROFILE_LOCK_TOKEN=""
PINE_NATIVE_PROFILE_LOCK_HOLDER_PID=""
PINE_NATIVE_PROFILE_LOCK_HELPER_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

pine_acquire_native_profile_lock() {
  local lock_file="$1"
  local token="$2"
  local owner="$3"
  local lock_root
  local lock_name
  local handshake
  local handshake_id
  local previous_umask
  local holder_status
  lock_root="$(dirname "${lock_file}")"
  lock_name="$(basename "${lock_file}")"

  if ! python3 "${PINE_NATIVE_PROFILE_LOCK_HELPER_DIR}/native_profile_lock.py" \
      prepare-root "${lock_root}"; then
    return 2
  fi
  handshake_id="$(python3 -c 'import uuid; print(uuid.uuid4())')"
  handshake="${lock_root}/.handshake-${handshake_id}"
  previous_umask="$(umask)"
  umask 077
  if ! mkfifo "${handshake}"; then
    umask "${previous_umask}"
    return 2
  fi
  umask "${previous_umask}"

  python3 "${PINE_NATIVE_PROFILE_LOCK_HELPER_DIR}/native_profile_lock.py" hold \
    "${lock_root}" "${lock_name}" "${token}" "${owner}" "$$" >"${handshake}" &
  PINE_NATIVE_PROFILE_LOCK_HOLDER_PID=$!
  if ! IFS= read -r holder_status <"${handshake}"; then
    holder_status="error:lock holder closed its handshake without a status"
  fi
  rm -f "${handshake}"

  case "${holder_status}" in
    ready)
      PINE_NATIVE_PROFILE_LOCK_HELD=1
      PINE_NATIVE_PROFILE_LOCK_TOKEN="${token}"
      return 0
      ;;
    busy)
      wait "${PINE_NATIVE_PROFILE_LOCK_HOLDER_PID}" 2>/dev/null || true
      PINE_NATIVE_PROFILE_LOCK_HOLDER_PID=""
      return 1
      ;;
    *)
      wait "${PINE_NATIVE_PROFILE_LOCK_HOLDER_PID}" 2>/dev/null || true
      PINE_NATIVE_PROFILE_LOCK_HOLDER_PID=""
      echo "native profile lock holder failed: ${holder_status#error:}" >&2
      return 2
      ;;
  esac
}

pine_release_native_profile_lock() {
  local token="$1"
  if [[ "${PINE_NATIVE_PROFILE_LOCK_HELD}" -ne 1 || \
        "${token}" != "${PINE_NATIVE_PROFILE_LOCK_TOKEN}" ]]; then
    return 0
  fi
  if [[ -n "${PINE_NATIVE_PROFILE_LOCK_HOLDER_PID}" ]]; then
    kill -USR1 "${PINE_NATIVE_PROFILE_LOCK_HOLDER_PID}" 2>/dev/null || true
    wait "${PINE_NATIVE_PROFILE_LOCK_HOLDER_PID}" 2>/dev/null || true
  fi
  PINE_NATIVE_PROFILE_LOCK_HELD=0
  PINE_NATIVE_PROFILE_LOCK_TOKEN=""
  PINE_NATIVE_PROFILE_LOCK_HOLDER_PID=""
}

pine_assert_native_profile_lock_held() {
  local holder_state
  if [[ "${PINE_NATIVE_PROFILE_LOCK_HELD}" -ne 1 || \
        -z "${PINE_NATIVE_PROFILE_LOCK_HOLDER_PID}" ]] || \
      ! kill -0 "${PINE_NATIVE_PROFILE_LOCK_HOLDER_PID}" 2>/dev/null; then
    echo "native profile lock holder exited unexpectedly" >&2
    return 1
  fi
  holder_state="$(ps -p "${PINE_NATIVE_PROFILE_LOCK_HOLDER_PID}" -o stat= 2>/dev/null || true)"
  if [[ -z "${holder_state}" || "${holder_state}" == Z* ]]; then
    echo "native profile lock holder exited unexpectedly" >&2
    return 1
  fi
}
