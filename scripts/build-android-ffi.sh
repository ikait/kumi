#!/usr/bin/env bash
set -euo pipefail

PROFILE="${PROFILE:-release}"
ANDROID_API_LEVEL="${ANDROID_API_LEVEL:-24}"
DIST_DIR="${DIST_DIR:-dist/android}"
CRATE="pine-ffi"
HEADER="crates/pine-ffi/include/pine_ffi.h"
TARGETS=(
  "aarch64-linux-android"
  "armv7-linux-androideabi"
  "i686-linux-android"
  "x86_64-linux-android"
)

"$(dirname "${BASH_SOURCE[0]}")/check-ffi-header.sh"

# 配布物に、ビルドした環境のフォルダー名を残さない。
export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS:+${CARGO_ENCODED_RUSTFLAGS}"$'\x1f'"}--remap-path-prefix=${CARGO_HOME:-${HOME}/.cargo}=/cargo"$'\x1f'"--remap-path-prefix=${PWD}=/pine"

if [[ -n "${ANDROID_NDK_HOME:-}" ]]; then
  NDK_DIR="${ANDROID_NDK_HOME}"
elif [[ -n "${ANDROID_HOME:-}" && -d "${ANDROID_HOME}/ndk" ]]; then
  NDK_DIR="$(find "${ANDROID_HOME}/ndk" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -n 1)"
else
  printf 'ANDROID_NDK_HOME is not set and no NDK was found under ANDROID_HOME/ndk\n' >&2
  exit 1
fi

case "$(uname -s)" in
  Darwin) HOST_TAG="darwin-x86_64" ;;
  Linux) HOST_TAG="linux-x86_64" ;;
  *)
    printf 'Unsupported host OS for Android NDK auto-linker: %s\n' "$(uname -s)" >&2
    exit 1
    ;;
esac

TOOLCHAIN_BIN="${NDK_DIR}/toolchains/llvm/prebuilt/${HOST_TAG}/bin"
if [[ ! -d "${TOOLCHAIN_BIN}" ]]; then
  printf 'Android NDK toolchain bin directory not found: %s\n' "${TOOLCHAIN_BIN}" >&2
  exit 1
fi

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="${TOOLCHAIN_BIN}/aarch64-linux-android${ANDROID_API_LEVEL}-clang"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="${TOOLCHAIN_BIN}/armv7a-linux-androideabi${ANDROID_API_LEVEL}-clang"
export CARGO_TARGET_I686_LINUX_ANDROID_LINKER="${TOOLCHAIN_BIN}/i686-linux-android${ANDROID_API_LEVEL}-clang"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="${TOOLCHAIN_BIN}/x86_64-linux-android${ANDROID_API_LEVEL}-clang"

if [[ "${PROFILE}" == "release" ]]; then
  PROFILE_DIR="release"
else
  PROFILE_DIR="debug"
fi

mkdir -p "${DIST_DIR}/include"
cp "${HEADER}" "${DIST_DIR}/include/pine_ffi.h"

for target in "${TARGETS[@]}"; do
  if [[ "${PROFILE}" == "release" ]]; then
    cargo rustc -p "${CRATE}" --lib --target "${target}" --release -- \
      -C link-arg=-Wl,-soname,libpine_ffi.so
  else
    cargo rustc -p "${CRATE}" --lib --target "${target}" -- \
      -C link-arg=-Wl,-soname,libpine_ffi.so
  fi
  case "${target}" in
    aarch64-linux-android) abi="arm64-v8a" ;;
    armv7-linux-androideabi) abi="armeabi-v7a" ;;
    i686-linux-android) abi="x86" ;;
    x86_64-linux-android) abi="x86_64" ;;
    *) abi="${target}" ;;
  esac

  mkdir -p "${DIST_DIR}/jniLibs/${abi}"
  cp "target/${target}/${PROFILE_DIR}/libpine_ffi.so" "${DIST_DIR}/jniLibs/${abi}/libpine_ffi.so"
  if ! "${TOOLCHAIN_BIN}/llvm-readelf" -d "${DIST_DIR}/jniLibs/${abi}/libpine_ffi.so" \
    | grep -Fq 'Library soname: [libpine_ffi.so]'; then
    printf 'Android FFI artifact is missing the expected SONAME: %s\n' "${abi}" >&2
    exit 1
  fi
done

printf 'Android FFI artifacts written to %s\n' "${DIST_DIR}"
