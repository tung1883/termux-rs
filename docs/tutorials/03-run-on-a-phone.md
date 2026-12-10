# Tutorial 3: run termux-rs on a phone

> [!CAUTION]
> This **replaces the Termux you have installed** and deletes its files. Back up
> your home directory first (`tar czf /sdcard/termux-home.tgz -C ~ .` inside
> Termux). Use a spare phone if you have one.

The result: a Termux app whose terminal engine is the Rust one, running on your
phone.

You need: an Android phone (arm64) with USB debugging on, the Android SDK and
NDK 27, Rust with `rustup target add aarch64-linux-android`, a JDK 17+, and
`adb` on your path.

## 1. Point the linker at your NDK

Open `.cargo/config.toml` and change the two `linker` paths to your NDK.

## 2. Build the Rust library

```sh
cargo build --release --target aarch64-linux-android -p termux-android
```

You get `target/aarch64-linux-android/release/libtermux_android.so`.

## 3. Get the Termux source and apply the patch

```sh
git clone https://github.com/termux/termux-app
cd termux-app
git checkout 8629e63
git apply /path/to/termux-rs/termux-fork/0001-rust-core.patch
mkdir -p app/src/main/jniLibs/arm64-v8a
cp /path/to/termux-rs/target/aarch64-linux-android/release/libtermux_android.so app/src/main/jniLibs/arm64-v8a/
echo "sdk.dir=/path/to/android/sdk" > local.properties
```

## 4. Build and install

```sh
./gradlew assembleDebug -PndkVersion=27.1.12297006
adb uninstall com.termux            # deletes the old app's files
adb install app/build/outputs/apk/debug/termux-app_apt-android-7-debug_arm64-v8a.apk
```

Use your NDK version in `-PndkVersion`. The first build downloads the Termux
bootstrap packages from GitHub.

## 5. Check it

Open Termux and run:

```sh
printf '\033[1;31mred\033[0m \U0001F389 ❤️\n'
seq 1 5000
```

You should see coloured text and a colour emoji, and scrolling should be smooth.
If the screen stays black, run `adb logcat -s termux-rs` and read the last lines.

## Next

[Measure how fast it is](../how-to/measure-performance.md), or read
[why a Rust core behind Termux's Java API](../explanation/why-a-rust-core.md).
