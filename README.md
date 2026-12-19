# Sigil

> **Note:** Sigil is a personal learning & toy project for exploring modern graphics programming with Rust and WebGPU (`wgpu`) across Android and Desktop. Expect rough edges, experiments, and breaking changes.

Cross-platform WebGPU (`wgpu`) 3D renderer and shader sandbox targeting **Android** (`com.posei.sigil`) and **Desktop**, built with a 100% UI-agnostic Rust rendering core.

See **[ARCHITECTURE.md](ARCHITECTURE.md)** for a full breakdown of how the workspace fits together, what each file does, the frame data flow, and a hands-on graphics learning guide.

## Workspace Layout

```text
sigil/
├── Cargo.toml
├── .github/workflows/android-release.yml   # CI: tests, arm64 AAB/APK, Play Internal release
├── scripts/build-android.sh                # NDK cross-compile (x86_64 & arm64-v8a, 16 KB aligned)
├── android-app/                            # Gradle GameActivity wrapper (com.posei.sigil)
└── crates/
    ├── renderer-core/   # UI- & platform-agnostic wgpu engine (camera, scene, pipelines, WGSL)
    ├── app-shell/       # Shared winit + egui-wgpu event loop, touch/mouse gestures, HUD
    ├── desktop/         # Thin desktop binary (fast dev + RenderDoc loop)
    └── android/         # Thin Android cdylib entry point (android_main)
```

## Quick Start (Desktop)

```bash
cargo run -p desktop
cargo test -p renderer-core
```

Controls:
- **Left-drag / 1-finger drag**: Orbit camera
- **Right-drag / Shift + drag / 2-finger drag**: Pan camera
- **Mouse wheel / 2-finger pinch**: Zoom

## Local Android Build (Emulator & Phone)

```bash
# Emulator (x86_64)
rustup target add x86_64-linux-android
./scripts/build-android.sh x86_64 debug
cd android-app && ./gradlew assembleDebug

# Physical phone (arm64-v8a release AAB)
rustup target add aarch64-linux-android
./scripts/build-android.sh arm64-v8a release
cd android-app && ./gradlew bundleRelease
```

## Google Play Internal Testing Setup

1. **Generate an upload keystore** (keep outside git):
   ```bash
   keytool -genkeypair -v -keystore sigil-upload.jks -alias sigil \
     -keyalg RSA -keysize 2048 -validity 10000
   ```
2. **Add GitHub Actions Secrets** (`Settings -> Secrets and variables -> Actions`):
   - `SIGIL_KEYSTORE_BASE64` — `base64 -w 0 sigil-upload.jks`
   - `SIGIL_KEYSTORE_PASSWORD` — Keystore password
   - `SIGIL_KEY_ALIAS` — `sigil`
   - `SIGIL_KEY_PASSWORD` — Key password
   - `PLAY_SERVICE_ACCOUNT_JSON` — Google Cloud Service Account JSON granted **Release Manager** access in Play Console
3. **One-time manual bootstrap in Play Console:**
   - Create the app (`com.posei.sigil`) in Google Play Console.
   - Download the signed `app-release.aab` from your first GitHub Actions run and upload it once manually to **Testing -> Internal testing**.
   - Add your email / tester list and opt in via the Internal Testing link.
4. **Automated releases thereafter:**
   - Push a tag (`git tag v0.1.0 && git push origin v0.1.0`) or run the workflow manually with `upload_to_play = true` to publish directly to Internal Testing.
