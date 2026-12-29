#!/usr/bin/env bash
# Compila el APK oficial de eGames, sin firmar: la clave solo está en ecg-infra-catalog.
set -euo pipefail
version=${1#v} out=$(realpath -m "$2")
: "${CATALOG_URL:?Falta CATALOG_URL}" "${CATALOG_PUBLIC_KEY:?Falta CATALOG_PUBLIC_KEY}"
export NDK_HOME=${NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-$ANDROID_NDK_HOME}}
unset ANDROID_KEYSTORE_PATH EGAMES_ID_SUFFIX
cd "$(dirname "$0")/../app"
npm ci
npm run tauri -- android build --apk --target aarch64 --config "{\"version\":\"$version\"}"
cp src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk "$out"
