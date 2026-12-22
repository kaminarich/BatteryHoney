# BatteryHoney Changelog

## v8.1-Awaken (Staging)
- Migrated fully to standalone APK build (no Magisk zip module) with GitHub Actions workflow compiling Rust ARM64 daemons + Kotlin APK together.
- Rewrote all 3 native daemons (`batteryhoney-bin`, `autocut-bin`, `bypass-bin`) in Rust (~70% smaller binaries).
- Replaced hardcoded CPU core IDs (`7`/`17`/`567`) with dynamic `cpufreq/policy*` cluster detection and exact kHz percentage math (`30–100%`).
- Added strict `min <= max` write ordering, dual `scaling_min_freq`/`scaling_max_freq` read-back verification, kernel-snap support when `scaling_available_frequencies` is absent, periodic reset guard, and CPU hotplug re-detection.
- Removed indiscriminate `/sys/class/devfreq` throttling to prevent ISP/camera regressions.
- Reconstructed Kotlin Jetpack Compose UI from v8.0 Awaken and added Standby CPU Limit (`power.txt`) percentage control alongside Screen-on CPU Limit (`powersave.txt`).
