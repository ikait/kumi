#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
python3 "${ROOT_DIR}/scripts/check-native-profile-source-contract.py" --root "${ROOT_DIR}"
SERIAL="${ANDROID_SERIAL:-emulator-5554}"

check_profile() {
  local profile="$1"
  local output
  local result
  output="$(ANDROID_SERIAL="${SERIAL}" "${ROOT_DIR}/scripts/run-android-native-profile.sh" \
    --profile "${profile}" \
    --warmup-ms 250 \
    --measure-ms 2000 \
    --accessibility-cadence-ms 250)"
  printf '%s\n' "${output}"
  result="$(sed -n 's/^RESULT_PATH=//p' <<<"${output}" | tail -1)"
  [[ -s "${result}" ]] || { echo "profile runner did not report a result path" >&2; exit 1; }
  python3 - "${result}" "${profile}" <<'PY'
import json
import pathlib
import sys

result = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
profile = sys.argv[2]
assert result["status"] == "passed"
assert result["profile"] == profile
assert result["platform"]["isSimulatorOrEmulator"] is True
eligibility = result["baselineEligibility"]
assert eligibility["physicalDevice"] is False
assert eligibility["eligibleFor120HzBaseline"] is False
assert result["display"]["requestedFrameRateRangeHz"]["preferred"] == 120.0
assert all(value is True for value in result["invariants"].values() if value is not None)
if profile == "scroll":
    assert result["accessibility"]["extractionAttemptDelta"] == 0
else:
    assert result["accessibility"]["queryPairCount"] >= 8
PY
}

check_profile scroll
check_profile accessibility

echo "Android native profile short workloads passed on ${SERIAL}"
