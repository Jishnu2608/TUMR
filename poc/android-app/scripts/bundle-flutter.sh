#!/bin/sh
# Builds the Flutter projects' debug bundles into the host's assets. The host copies them to app
# storage and starts them from there. The two Dart VM snapshots belong to the Flutter version, not
# to a project, so the host has them once.
set -e
here=$(cd "$(dirname "$0")/.." && pwd -W 2>/dev/null || pwd)
flutter=${FLUTTER:-D:/UMR/flutter/3.50.0/bin/flutter.bat}
assets="$here/host/app/src/main/assets"
for p in a b; do
  cd "$here/projects/flutter-$p"
  "$flutter" --suppress-analytics pub get --offline >/dev/null
  "$flutter" --suppress-analytics build bundle --debug --target-platform android-x64 --no-pub
  out="$assets/flutter/$p"
  rm -rf "$out" && mkdir -p "$out" "$assets/flutter_assets"
  cp -r build/flutter_assets/. "$out/"
  mv "$out/vm_snapshot_data" "$out/isolate_snapshot_data" "$assets/flutter_assets/"
done
echo "placeholder: FlutterEngines.kt points this file at a project" > "$assets/flutter_assets/kernel_blob.bin"
# The Flutter version the host accepts: the Dart SDK hash in the kernel's header
dd if="$assets/flutter/a/kernel_blob.bin" of="$assets/flutter_assets/sdk_hash" bs=1 skip=8 count=10 2>/dev/null
# Project Alpha claiming another Flutter version (simulated): only the Dart SDK hash in the header changes
rm -rf "$assets/flutter/old" && cp -r "$assets/flutter/a" "$assets/flutter/old"
printf '0123456789' | dd of="$assets/flutter/old/kernel_blob.bin" bs=1 seek=8 conv=notrunc 2>/dev/null
# POC-11: TUMR's own Flutter sample
cd "$here/../../sample-app/Orrin-Flutter"
"$flutter" --suppress-analytics pub get --offline >/dev/null
"$flutter" --suppress-analytics build bundle --debug --target-platform android-x64 --no-pub
rm -rf "$assets/flutter/sample" && mkdir -p "$assets/flutter/sample"
cp -r build/flutter_assets/. "$assets/flutter/sample/"
rm "$assets/flutter/sample/vm_snapshot_data" "$assets/flutter/sample/isolate_snapshot_data"
