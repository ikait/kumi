#!/usr/bin/env bash

KUMI_NATIVE_ACTION_MAX_SAFE_INTEGER=9007199254740991
KUMI_NATIVE_ACTION_MAX_SCALABLE_INTEGER=6004799503160660

native_action_normalize_integer() {
  local key="$1"
  local value="$2"
  local normalized="${value}"

  if [[ ! "${normalized}" =~ ^[0-9]+$ ]]; then
    echo "malformed integer value for ${key}: ${value}" >&2
    return 2
  fi
  while [[ "${#normalized}" -gt 1 && "${normalized:0:1}" == "0" ]]; do
    normalized="${normalized:1}"
  done
  if [[ "${#normalized}" -gt "${#KUMI_NATIVE_ACTION_MAX_SAFE_INTEGER}" ]] ||
    [[ "${#normalized}" -eq "${#KUMI_NATIVE_ACTION_MAX_SAFE_INTEGER}" && "${normalized}" -gt "${KUMI_NATIVE_ACTION_MAX_SAFE_INTEGER}" ]]; then
    echo "integer value for ${key} exceeds safe maximum ${KUMI_NATIVE_ACTION_MAX_SAFE_INTEGER}: ${value}" >&2
    return 2
  fi

  printf '%s\n' "${normalized}"
}

native_action_decimal_to_micros() {
  local key="$1"
  local value="$2"
  local integer_part
  local fraction_part
  local combined

  if [[ ! "${value}" =~ ^[0-9]+([.][0-9]+)?$ ]]; then
    echo "malformed decimal value for ${key}: ${value}" >&2
    return 2
  fi

  integer_part="${value%%.*}"
  if [[ "${value}" == *.* ]]; then
    fraction_part="${value#*.}"
  else
    fraction_part=""
  fi
  if [[ "${#fraction_part}" -gt 6 ]]; then
    echo "decimal value for ${key} has more than 6 fractional digits: ${value}" >&2
    return 2
  fi
  while [[ "${#fraction_part}" -lt 6 ]]; do
    fraction_part="${fraction_part}0"
  done

  integer_part="$(native_action_normalize_integer "${key}" "${integer_part}")" || return $?
  if [[ "${integer_part}" == "0" ]]; then
    combined="${fraction_part}"
  else
    combined="${integer_part}${fraction_part}"
  fi
  native_action_normalize_integer "${key}" "${combined}"
}

native_action_format_micros() {
  local micros="$1"
  printf '%s.%06d\n' "$(( micros / 1000000 ))" "$(( micros % 1000000 ))"
}

native_action_extract_value() {
  local content="$1"
  local key="$2"
  local kind="$3"
  local count
  local line
  local value

  count="$(printf '%s\n' "${content}" | awk -v prefix="${key}=" 'index($0, prefix) == 1 { count += 1 } END { print count + 0 }')"
  if [[ "${count}" != "1" ]]; then
    echo "expected exactly one ${key} key, found ${count}" >&2
    return 2
  fi

  line="$(printf '%s\n' "${content}" | awk -v prefix="${key}=" 'index($0, prefix) == 1 { print }')"
  value="${line#*=}"
  case "${kind}" in
    decimal_micros)
      if [[ ! "${value}" =~ ^[0-9]+([.][0-9]+)?$ ]]; then
        echo "malformed decimal line for ${key}: ${line}" >&2
        return 2
      fi
      native_action_decimal_to_micros "${key}" "${value}"
      ;;
    integer)
      if [[ ! "${value}" =~ ^[0-9]+$ ]]; then
        echo "malformed integer line for ${key}: ${line}" >&2
        return 2
      fi
      native_action_normalize_integer "${key}" "${value}"
      ;;
    *)
      echo "unknown native action metric kind: ${kind}" >&2
      return 2
      ;;
  esac
}

native_action_require_scalable_integer() {
  local key="$1"
  local value="$2"

  if [[ "${#value}" -gt "${#KUMI_NATIVE_ACTION_MAX_SCALABLE_INTEGER}" ]] ||
    [[ "${#value}" -eq "${#KUMI_NATIVE_ACTION_MAX_SCALABLE_INTEGER}" && "${value}" -gt "${KUMI_NATIVE_ACTION_MAX_SCALABLE_INTEGER}" ]]; then
    echo "integer value for ${key} cannot be scaled safely by 150%: ${value}" >&2
    return 2
  fi
}

native_action_scale_150_percent() {
  local key="$1"
  local value="$2"

  native_action_require_scalable_integer "${key}" "${value}" || return $?
  printf '%s\n' "$(( (value * 3 + 1) / 2 ))"
}
