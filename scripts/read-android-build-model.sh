#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="${1:-${ROOT_DIR}/examples/native/android}"
REQUIRED_VARIANT="${2:-profileDebug}"
GRADLE_BIN="${GRADLE_BIN:-}"

if [[ -z "${GRADLE_BIN}" ]]; then
  GRADLE_BIN="$(find "${HOME}/.gradle/wrapper/dists" -path '*/bin/gradle' -type f 2>/dev/null | sort -V | tail -1)"
fi
[[ -x "${GRADLE_BIN}" ]] || {
  echo "Gradle executable not found; set GRADLE_BIN" >&2
  exit 1
}

AGP_VERSION="$(sed -n 's/.*com.android.application.*version "\([^"]*\)".*/\1/p' "${ANDROID_DIR}/build.gradle.kts")"
GRADLE_HOME="$(cd "$(dirname "${GRADLE_BIN}")/.." && pwd)"
MODEL_JAR_DIR="${HOME}/.gradle/caches/modules-2/files-2.1/com.android.tools.build/builder-model/${AGP_VERSION}"
MODEL_JAR_COUNT="$(find "${MODEL_JAR_DIR}" -name "builder-model-${AGP_VERSION}.jar" -type f | wc -l | tr -d '[:space:]')"
[[ "${MODEL_JAR_COUNT}" -eq 1 ]] || {
  echo "expected one AGP builder model jar, found ${MODEL_JAR_COUNT}" >&2
  exit 1
}
MODEL_JAR="$(find "${MODEL_JAR_DIR}" -name "builder-model-${AGP_VERSION}.jar" -type f)"
MODEL_CLASSPATH="$(find "${GRADLE_HOME}/lib" "${GRADLE_HOME}/lib/plugins" -name '*.jar' -type f | tr '\n' ':')${MODEL_JAR}"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT
javac -cp "${MODEL_CLASSPATH}" -d "${WORK_DIR}" \
  "${ROOT_DIR}/scripts/AndroidDefaultVariantModelCheck.java"
java -cp "${WORK_DIR}:${MODEL_CLASSPATH}" AndroidDefaultVariantModelCheck \
  "${ANDROID_DIR}" "${REQUIRED_VARIANT}"
