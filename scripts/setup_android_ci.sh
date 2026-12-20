#!/usr/bin/env bash
# Additional SDK packages are only needed when assembling an APK.
set -euo pipefail
ANDROID_HOME="${ANDROID_HOME:-/usr/local/lib/android/sdk}"
SDKMANAGER="$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager"
if [[ ! -x "$SDKMANAGER" ]]; then
  SDKMANAGER="$(find "$ANDROID_HOME/cmdline-tools" -name sdkmanager -type f 2>/dev/null | head -n 1)"
fi
test -x "$SDKMANAGER"
{ yes || true; } | "$SDKMANAGER" --licenses >/dev/null 2>&1 || true
"$SDKMANAGER" "ndk;$NDK_VERSION" "$@"
ndk="$ANDROID_HOME/ndk/$NDK_VERSION"
bin="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
{
  echo "ANDROID_HOME=$ANDROID_HOME"
  echo "ANDROID_SDK_ROOT=$ANDROID_HOME"
  echo "NDK_HOME=$ndk"
  echo "CC_aarch64_linux_android=$bin/aarch64-linux-android24-clang"
  echo "AR_aarch64_linux_android=$bin/llvm-ar"
  echo "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$bin/aarch64-linux-android24-clang"
} >> "$GITHUB_ENV"
