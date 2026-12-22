# BatteryHoney

APK-only root battery optimization app for Android (Jetpack Compose + Rust native daemons).
No Magisk/KernelSU zip module required — all native ARM64 binaries are compiled from Rust and bundled directly inside the APK.

## Architecture

- **`app/`** — Kotlin + Jetpack Compose Material 3 UI (`MainActivity`, `OverlayActivity`, `QSTileService`, `HoneyService`, `BootReceiver`, `RootUtils`).
- **`native/`** — Rust Cargo workspace compiled for `aarch64-linux-android` automatically during Gradle APK builds (`app/build.gradle.kts` `buildRustBinaries` task):
  - **`batteryhoney-bin`** — Dynamic cluster-aware CPU frequency limiter:
    - Auto-detects CPU clusters via `/sys/devices/system/cpu/cpufreq/policy*` (`related_cpus` / `affected_cpus`), with per-core fallback.
    - Classifies cluster roles (`efficiency`, `mid`, `performance`/`prime`) by hardware max frequency.
    - Computes exact kHz percentage limits (`target = cpuinfo_max_freq * pct / 100`) and selects the largest `scaling_available_frequencies` step `<= target` (or writes exact `target_freq` when steps are absent so the kernel snaps it cleanly).
    - Enforces safe `scaling_min_freq <= scaling_max_freq` write ordering (`min -> max` when limiting, `max -> min` when restoring) and verifies both `scaling_min_freq` and `scaling_max_freq` via read-back after every write.
    - Restores every cluster to its own hardware min/max on screen on (or applies optional screen-on cap), guards against external resets, handles CPU hotplug, and runs on `inotify` + `poll`.
  - **`autocut-bin`** — Automatic charge cut-off daemon with working-node discovery, caching, verification, and clean restore on exit.
  - **`bypass-bin`** — Direct-power charging bypass daemon for supported kernels.

## Building

Requires JDK 17+, Android SDK (API 34) + NDK 26.1, and Rust with target `aarch64-linux-android`:

```bash
rustup target add aarch64-linux-android
./gradlew assembleRelease
```

The resulting APK (with compiled `batteryhoney-bin`, `autocut-bin`, and `bypass-bin` inside `assets/bin/`) is output to `app/build/outputs/apk/release/`.
