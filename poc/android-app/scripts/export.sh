#!/bin/sh
# POC-11: release APK and AAB of a project, exactly as its developer would build them for a store.
# usage: export.sh <project's android folder> [extra gradle arguments]
# Signed with Android's debug key: a throwaway key, so nothing here could ever be published.
# Gradle by hand: TUMR has no release build (TB-01).
set -e
cd "$1"; shift
export JAVA_HOME='D:\UMR\jdks\temurin-17.0.21_9' ANDROID_HOME='D:\UMR\android-sdk' ANDROID_USER_HOME='D:\UMR\android-user-home' TEMP='D:\UMR\tmp' TMP='D:\UMR\tmp'
key='D:\UMR\android-user-home\debug.keystore'
./gradlew.bat :app:assembleRelease :app:bundleRelease \
  "-Pandroid.injected.signing.store.file=$key" -Pandroid.injected.signing.store.password=android \
  -Pandroid.injected.signing.key.alias=androiddebugkey -Pandroid.injected.signing.key.password=android "$@"
