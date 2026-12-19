#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ABI="${1:-x86_64}"
PROFILE="${2:-debug}"
API_LEVEL=28

detect_ndk() {
  if [[ -n "${ANDROID_NDK_HOME:-}" && -d "$ANDROID_NDK_HOME" ]]; then
    echo "$ANDROID_NDK_HOME"
    return
  fi
  if [[ -n "${ANDROID_NDK_LATEST_HOME:-}" && -d "$ANDROID_NDK_LATEST_HOME" ]]; then
    echo "$ANDROID_NDK_LATEST_HOME"
    return
  fi
  local sdk_root="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
  if [[ -d "$sdk_root/ndk" ]]; then
    local latest
    latest="$(ls -1 "$sdk_root/ndk" | sort -V | tail -n 1)"
    if [[ -n "$latest" ]]; then
      echo "$sdk_root/ndk/$latest"
      return
    fi
  fi
  echo "Could not locate Android NDK. Set ANDROID_NDK_HOME." >&2
  exit 1
}

NDK_DIR="$(detect_ndk)"
TOOLCHAIN="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64/bin"

case "$ABI" in
  x86_64)
    TARGET="x86_64-linux-android"
    CLANG_PREFIX="x86_64-linux-android${API_LEVEL}"
    ;;
  arm64-v8a)
    TARGET="aarch64-linux-android"
    CLANG_PREFIX="aarch64-linux-android${API_LEVEL}"
    ;;
  *)
    echo "Unsupported ABI: $ABI (expected x86_64 or arm64-v8a)" >&2
    exit 1
    ;;
esac

CARGO_PROFILE_ARGS=()
if [[ "$PROFILE" == "release" ]]; then
  CARGO_PROFILE_ARGS+=(--release)
elif [[ "$PROFILE" != "debug" ]]; then
  echo "Unsupported profile: $PROFILE (expected debug or release)" >&2
  exit 1
fi

if [[ "${SIGIL_OFFLINE:-0}" == "1" ]]; then
  CARGO_PROFILE_ARGS+=(--offline)
fi

TARGET_UPPER="${TARGET^^}"
TARGET_UPPER="${TARGET_UPPER//-/_}"
TARGET_UNDERSCORE="${TARGET//-/_}"

export "CC_${TARGET_UNDERSCORE}=${TOOLCHAIN}/${CLANG_PREFIX}-clang"
export "CXX_${TARGET_UNDERSCORE}=${TOOLCHAIN}/${CLANG_PREFIX}-clang++"
export "AR_${TARGET_UNDERSCORE}=${TOOLCHAIN}/llvm-ar"
export "CARGO_TARGET_${TARGET_UPPER}_LINKER=${TOOLCHAIN}/${CLANG_PREFIX}-clang"
export "CARGO_TARGET_${TARGET_UPPER}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384"

cargo build --manifest-path "$ROOT_DIR/Cargo.toml" -p sigil-android --target "$TARGET" "${CARGO_PROFILE_ARGS[@]}"

OUT_DIR="$ROOT_DIR/android-app/app/src/main/jniLibs/$ABI"
mkdir -p "$OUT_DIR"
cp "$ROOT_DIR/target/$TARGET/$PROFILE/libsigil_android.so" "$OUT_DIR/libsigil_android.so"
echo "Built $OUT_DIR/libsigil_android.so ($PROFILE)"
