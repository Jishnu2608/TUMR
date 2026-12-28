#!/bin/sh
# Builds the two React Native projects into the host's assets (production bundles). The host copies
# them to app storage and loads them from there, as it would load a bundle TUMR had sent.
set -e
here=$(cd "$(dirname "$0")/.." && pwd -W 2>/dev/null || pwd)
out="$here/host/app/src/main/assets/rn"
mkdir -p "$out"
cd "$here/../../sample-app/Maison-Vale-React_Native"
for p in a b; do
  node node_modules/react-native/cli.js bundle --platform android --dev false --entry-file "$here/projects/rn/$p.js" \
    --config "$here/projects/rn/metro.config.js" --bundle-output "$out/$p.bundle"
done
# Project A as a development bundle that claims React Native 0.71 (a simulated mismatch: only the
# number changes, not the code). Production bundles contain no version check at all.
node node_modules/react-native/cli.js bundle --platform android --dev true --minify false --entry-file "$here/projects/rn/a.js" \
  --config "$here/projects/rn/metro.config.js" --bundle-output "$out/old.bundle"
sed -i 's/ReactNativeVersion.minor = 88;/ReactNativeVersion.minor = 71;/' "$out/old.bundle"
grep -c "ReactNativeVersion.minor = 71;" "$out/old.bundle"
# The two Expo projects, with Expo's own bundler
cd "$here/projects/expo"
for p in index other; do
  node ../../node_modules/expo/bin/cli export:embed --platform android --dev false --entry-file "$p.js" --bundle-output "$out/expo-$p.bundle"
done
# POC-10: projects with native modules of their own (`modules.mjs check` puts those in place)
for p in needs-battery needs-stepper1 needs-stepper2 needs-hardware; do
  cd "$here/projects/$p"
  node ../../scripts/modules.mjs check . || true
  node ../../node_modules/expo/bin/cli export:embed --platform android --dev false --entry-file index.js --bundle-output "$out/$p.bundle"
done
# POC-11: TUMR's own samples, which are also exported as standalone apps
cd "$here/../../sample-app/Maison-Vale-React_Native"
node node_modules/react-native/cli.js bundle --platform android --dev false --entry-file index.js --bundle-output "$out/sample-react-native.bundle"
cd "$here/../../sample-app/Tern-Expo"
node node_modules/expo/bin/cli export:embed --platform android --dev false --entry-file index.ts --bundle-output "$out/sample-expo.bundle"
