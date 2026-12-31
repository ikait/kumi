#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD_DIR="${ROOT_DIR}/.tmp"
BINARY="${BUILD_DIR}/kumi_utf8_test"

mkdir -p "${BUILD_DIR}"
trap 'rm -f "${BINARY}"' EXIT

c++ -std=c++17 -DNDEBUG -Wall -Wextra -Werror \
  "${ROOT_DIR}/examples/native/android/app/src/test/cpp/kumi_utf8_test.cpp" \
  -o "${BINARY}"
"${BINARY}"
