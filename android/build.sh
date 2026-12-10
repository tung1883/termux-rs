#!/usr/bin/env bash
# Build termux-rs APK without Gradle: cargo (NDK) + javac + d8 + aapt2 + zipalign + apksigner.
set -euo pipefail
cd "$(dirname "$0")"
ROOT=$(cd .. && pwd)
SDK=${ANDROID_SDK:-/c/Android/sdk}
BT=$SDK/build-tools/34.0.0
AJ=$SDK/platforms/android-34/android.jar
OUT=build
rm -rf $OUT && mkdir -p $OUT/classes

(cd "$ROOT" && cargo build --release --target aarch64-linux-android -p termux-android)
SO="$ROOT/target/aarch64-linux-android/release/libtermux_android.so"

javac -nowarn -source 17 -target 17 -cp "$AJ" -d $OUT/classes $(find src -name '*.java') 2>&1 | grep -v "^Note\|warning" || true
(cd $OUT/classes && "$SDK/build-tools/36.0.0/d8.bat" --min-api 24 --lib "$AJ" --output .. $(find . -name '*.class'))
"$BT/aapt2.exe" link -o $OUT/base.apk --manifest AndroidManifest.xml -I "$AJ" --min-sdk-version 24 --target-sdk-version 33
python - "$OUT" "$SO" <<'PY'
import sys, zipfile
out, so = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(out + "/base.apk") as src, zipfile.ZipFile(out + "/unaligned.apk", "w", zipfile.ZIP_DEFLATED) as dst:
    for i in src.infolist():
        dst.writestr(i, src.read(i.filename))
    dst.write(out + "/classes.dex", "classes.dex")
    dst.write(so, "lib/arm64-v8a/libtermux_android.so", compress_type=zipfile.ZIP_STORED)
PY
"$BT/zipalign.exe" -f -p 4 $OUT/unaligned.apk $OUT/aligned.apk
"$BT/apksigner.bat" sign --ks "$HOME/.android/debug.keystore" --ks-pass pass:android --out $OUT/termux-rs.apk $OUT/aligned.apk
ls -la $OUT/termux-rs.apk
