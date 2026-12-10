# How to refresh the Termux fork patch

`termux-fork/0001-rust-core.patch` is the difference between Termux
(`termux/termux-app`, commit `8629e63`) and the fork. Change the Java in a
checkout of that commit, then regenerate the patch.

```sh
cd termux-app
git add -A app/build.gradle app/proguard-rules.pro terminal-emulator terminal-view app/src/main/java
git diff --cached HEAD --binary -- . ':!*.so' ':!*.zip' > /path/to/termux-rs/termux-fork/0001-rust-core.patch
```

Check that it applies to a clean copy:

```sh
git worktree add ../verify 8629e63
cd ../verify && git apply --check /path/to/termux-rs/termux-fork/0001-rust-core.patch && echo ok
```

Leave out build output, `.so` files and the downloaded bootstrap zips. Never put
a keystore or password in the patch. Update
[`termux-fork/README.md`](../../termux-fork/README.md) if you changed what the
patch does.
