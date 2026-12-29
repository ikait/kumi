#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUTPUT_DIR="${ROOT_DIR}/.tmp/native-profile/parity"
OUTPUT_EXPLICIT=0
KOTLIN_HOST="${ROOT_DIR}/examples/native/profile/tests/kotlin/NativeProfileParityHost.kt"
SWIFT_HOST="${ROOT_DIR}/examples/native/profile/tests/swift/NativeProfileParityHost.swift"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --output-dir)
      [[ $# -ge 2 ]] || { echo "usage: $0 [--output-dir DIR] [--kotlin-host FILE] [--swift-host FILE]" >&2; exit 2; }
      OUTPUT_DIR="$2"
      OUTPUT_EXPLICIT=1
      shift 2
      ;;
    --kotlin-host)
      [[ $# -ge 2 ]] || { echo "--kotlin-host requires a file" >&2; exit 2; }
      KOTLIN_HOST="$2"
      shift 2
      ;;
    --swift-host)
      [[ $# -ge 2 ]] || { echo "--swift-host requires a file" >&2; exit 2; }
      SWIFT_HOST="$2"
      shift 2
      ;;
    *)
      echo "usage: $0 [--output-dir DIR] [--kotlin-host FILE] [--swift-host FILE]" >&2
      exit 2
      ;;
  esac
done
KOTLIN_HOST="$(python3 - "${KOTLIN_HOST}" <<'PY'
import os
import sys

print(os.path.abspath(sys.argv[1]))
PY
)"
SWIFT_HOST="$(python3 - "${SWIFT_HOST}" <<'PY'
import os
import sys

print(os.path.abspath(sys.argv[1]))
PY
)"
if [[ -z "${PINE_NATIVE_PROFILE_PARITY_STAGING:-}" ]]; then
  if [[ "${OUTPUT_DIR}" != /* ]]; then
    OUTPUT_DIR="${ROOT_DIR}/${OUTPUT_DIR}"
  fi
  OUTPUT_DIR="$(python3 - "${OUTPUT_DIR}" <<'PY'
import os
import sys

print(os.path.abspath(sys.argv[1]))
PY
)"
  if [[ ${OUTPUT_EXPLICIT} -eq 0 ]]; then
    mkdir -p "${ROOT_DIR}/.tmp/native-profile"
  fi
  COORDINATOR_ARGUMENTS=(
    --target "${OUTPUT_DIR}"
    --repo-root "${ROOT_DIR}"
  )
  if [[ ${OUTPUT_EXPLICIT} -eq 1 ]]; then
    COORDINATOR_ARGUMENTS+=(--explicit)
  fi
  COORDINATOR_ARGUMENTS+=(run)
  exec python3 "${ROOT_DIR}/scripts/native_profile_parity_io.py" \
    "${COORDINATOR_ARGUMENTS[@]}" \
    -- \
    "${ROOT_DIR}/scripts/check-native-profile-parity.sh" \
    --kotlin-host "${KOTLIN_HOST}" \
    --swift-host "${SWIFT_HOST}"
fi
STAGING_DIR="${PINE_NATIVE_PROFILE_PARITY_STAGING}"
[[ "${STAGING_DIR}" == "payload" ]] || {
  echo "invalid parity staging basename" >&2
  exit 2
}
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

SWIFT_BINARY="${WORK_DIR}/native-profile-parity"
python3 "${ROOT_DIR}/scripts/native_profile_parity_platform.py" \
  --output "${SWIFT_BINARY}" \
  "${ROOT_DIR}/examples/native/ios/profile/PineNativeProfileContract.swift" \
  "${ROOT_DIR}/examples/native/ios/profile/PineNativeProfileEnvironment.swift" \
  "${SWIFT_HOST}"
"${SWIFT_BINARY}" "${STAGING_DIR}"

KOTLINC="${KOTLINC:-}"
if [[ -z "${KOTLINC}" ]]; then
  KOTLINC="$(command -v kotlinc 2>/dev/null || true)"
fi
if [[ -z "${KOTLINC}" && -f "/Applications/Android Studio.app/Contents/plugins/Kotlin/kotlinc/bin/kotlinc" ]]; then
  KOTLINC="/Applications/Android Studio.app/Contents/plugins/Kotlin/kotlinc/bin/kotlinc"
fi
[[ -f "${KOTLINC}" || -x "${KOTLINC}" ]] || {
  echo "Kotlin compiler not found; set KOTLINC" >&2
  exit 1
}
GSON_JAR="${GSON_JAR:-$(find "${HOME}/.gradle/wrapper/dists" -path '*/lib/gson-*.jar' -type f 2>/dev/null | sort -V | tail -1)}"
[[ -f "${GSON_JAR}" ]] || {
  echo "Gson runtime from the Gradle distribution was not found; set GSON_JAR" >&2
  exit 1
}

KOTLIN_JAR="${WORK_DIR}/native-profile-parity.jar"
bash "${KOTLINC}" \
  -cp "${GSON_JAR}" \
  -include-runtime \
  "${ROOT_DIR}/examples/native/profile/tests/kotlin/OrgJsonHost.kt" \
  "${KOTLIN_HOST}" \
  "${ROOT_DIR}/examples/native/android/app/src/profile/java/dev/pine/sample/PineNativeProfileContract.kt" \
  "${ROOT_DIR}/examples/native/android/app/src/profile/java/dev/pine/sample/PineNativeProfileSemanticValidator.kt" \
  "${ROOT_DIR}/examples/native/android/app/src/profile/java/dev/pine/sample/PineNativeProfileAtomicWriter.kt" \
  -d "${KOTLIN_JAR}"
java -cp "${KOTLIN_JAR}:${GSON_JAR}" dev.pine.sample.NativeProfileParityHostKt \
  "${STAGING_DIR}"

python3 - "${STAGING_DIR}" <<'PY'
import json
import pathlib
import sys


output = pathlib.Path(sys.argv[1])


def normalize(result):
    result["runId"] = "<run-id>"
    result["platform"] = {
        "name": "<platform>",
        "osVersion": "<os-version>",
        "deviceModel": "<device-model>",
        "isSimulatorOrEmulator": result["platform"]["isSimulatorOrEmulator"],
    }
    result["build"]["buildConfiguration"] = "<profile-build>"
    result["footprint"]["metric"] = "<process-footprint>"
    display = result["display"]
    display["activeDisplayModeRefreshRateHz"] = None
    display["cadenceSource"] = "<platform-cadence>" if display["cadenceSource"] is not None else None
    display["scheduledPeriodNs"] = []
    display["displayModeId"] = []
    display["displayModeRefreshRateHz"] = []
    return result


fixtures = []
for fixture in ("failed-layout", "passing-scroll"):
    swift = json.loads((output / f"swift-{fixture}.json").read_text(encoding="utf-8"))
    kotlin = json.loads((output / f"kotlin-{fixture}.json").read_text(encoding="utf-8"))
    if normalize(swift) != normalize(kotlin):
        raise SystemExit(f"normalized native encoder output differs for {fixture}")
    fixtures.append(fixture)

(output / "parity-manifest.json").write_text(
    json.dumps(
        {
            "fixtures": fixtures,
            "comparison": "all-normalized-fields-equal",
            "generatedFiles": [
                "swift-passing-scroll.json",
                "swift-failed-layout.json",
                "kotlin-passing-scroll.json",
                "kotlin-failed-layout.json",
                "parity-manifest.json",
            ],
        },
        indent=2,
        sort_keys=True,
    ) + "\n",
    encoding="utf-8",
)
PY
