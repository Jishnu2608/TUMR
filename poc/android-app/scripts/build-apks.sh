#!/bin/sh
# Builds the ordinary Android projects and puts their APKs into the host's assets. They are never
# installed. Gradle by hand: TUMR can only build and install in one step.
set -e
here=$(cd "$(dirname "$0")/.." && pwd -W 2>/dev/null || pwd)
export JAVA_HOME='D:\UMR\jdks\temurin-17.0.21_9' ANDROID_HOME='D:\UMR\android-sdk' ANDROID_USER_HOME='D:\UMR\android-user-home' TEMP='D:\UMR\tmp' TMP='D:\UMR\tmp'
out="$here/host/app/src/main/assets/apk"
mkdir -p "$out"
for p in kotlin-k java-j; do
  (cd "$here/projects/$p" && ./gradlew.bat :app:assembleDebug -q)
  cp "$here/projects/$p/app/build/outputs/apk/debug/app-debug.apk" "$out/$p.apk"
done
for p in kotlin java hardware; do # TUMR's own samples, unchanged
  cp "$here/../../sample-app/sample-$p/app/build/outputs/apk/debug/app-debug.apk" "$out/sample-$p.apk"
done
