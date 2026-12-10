# How to build a signed release APK

1. **Make a key once.** Keep it and its password safe: if you lose the key you
   cannot update the app in place.

   ```sh
   mkdir -p ~/.termux-rs && cd ~/.termux-rs
   keytool -genkeypair -v -keystore release.jks -alias termux-rs -keyalg RSA -keysize 4096 -validity 10950
   ```

2. **Describe it** in `~/.termux-rs/keystore.properties` (never commit this):

   ```properties
   storeFile=/home/you/.termux-rs/release.jks
   keyAlias=termux-rs
   storePassword=...
   keyPassword=...
   ```

   Set `TERMUX_RS_KEYSTORE_PROPERTIES` to use another path.

3. **Build the Rust library** and copy it in, as in
   [Tutorial 3](../tutorials/03-run-on-a-phone.md), then in the termux-app tree:

   ```sh
   ./gradlew :app:downloadBootstraps
   ./gradlew :app:assembleRelease -PndkVersion=27.1.12297006
   ```

4. **Check the signature**:

   ```sh
   apksigner verify --print-certs app/build/outputs/apk/release/termux-app_apt-android-7-release_universal.apk
   ```

   The signer must be your certificate, not the Termux test key.

The release build keeps the classes the Rust library calls by name (R8 rules in
`app/proguard-rules.pro`) and packages arm64 only.

> [!WARNING]
> An app signed with the release key cannot update one signed with the debug key.
> Android makes you uninstall first, which deletes the app's files.
