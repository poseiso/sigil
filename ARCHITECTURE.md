# Sigil — Architecture & Learning Guide

> A map of **what lives where**, **what each piece does**, and **how to use this codebase to actually learn modern GPU / WebGPU (`wgpu`) programming**.

---

## 1. High-Level Architecture

Sigil is split into four Cargo crates plus a thin Android Gradle wrapper. The golden rule of the codebase is **strict separation of concerns**:

* **`renderer-core`** knows *only* about WebGPU, 3D math, geometry, materials, and WGSL shaders. It has **zero dependency** on `winit`, `egui`, or Android—so you can drop it straight into a future Web (WASM) app, a native Kotlin/Compose Android UI, or a headless renderer later without touching a line of rendering code.
* **`app-shell`** owns the window loop (`winit`), unified mouse/multi-touch input, and the `egui-wgpu` overlay HUD. Both `desktop` and `sigil-android` call into this exact same shell.
* **`desktop`** and **`sigil-android`** are tiny (~15-line) platform entry points.

```mermaid
flowchart TD
    subgraph Entry["Platform Entry Points"]
        Desk["crates/desktop\n(main -> run_desktop)"]
        Andr["crates/android (cdylib)\n(android_main -> run_with_event_loop)"]
        Grad["android-app/\n(GameActivity Gradle Wrapper)"]
        Grad -->|"loads libsigil_android.so"| Andr
    end

    subgraph Shell["crates/app-shell (Shared Window, Input & UI)"]
        Loop["src/lib.rs\nSigilApp (winit ApplicationHandler)"]
        Input["src/input.rs\nCameraInput (Mouse + Multi-Touch)"]
        Hud["src/hud.rs\nHudState (Scene/PBR + Live WGSL Editor)"]
    end

    subgraph Core["crates/renderer-core (100% UI- & Platform-Agnostic)"]
        Facade["src/lib.rs\nRenderer Facade & SceneSettings"]
        Gpu["src/gpu.rs\nGpuContext (Instance, Surface, Device, Depth)"]
        Cam["src/camera.rs\nOrbitCamera (Portrait-Aware FOV)"]
        Scene["src/scene.rs\nModelData, glTF Loader, GpuModel"]
        Pipe["src/pipeline.rs\nScenePipeline, Bind Groups, Safe Shader Reload"]
        Wgsl["src/shaders/pbr.wgsl\nCook-Torrance PBR + ACES Tonemapping"]
    end

    Desk --> Loop
    Andr --> Loop
    Loop --> Input
    Loop --> Hud
    Loop --> Facade
    Facade --> Gpu
    Facade --> Cam
    Facade --> Scene
    Facade --> Pipe
    Pipe --> Wgsl
```

---

## 2. File-by-File: What Does What?

### `crates/renderer-core/` — The Portable WebGPU Engine
| File | Responsibility | Key Types / Functions |
| :--- | :--- | :--- |
| `src/lib.rs` | Public facade bridging any shell to the GPU engine. Owns the main frame submission and an `overlay` callback hook so `egui` (or any UI) can draw onto the same swapchain frame without `renderer-core` importing `egui`. | `Renderer`, `SceneSettings`, `render_with_overlay()`, `load_builtin()`, `load_gltf_bytes()`, `try_reload_shader()` |
| `src/gpu.rs` | WebGPU initialization and swapchain lifecycle: creates `Instance`, `Surface`, `Adapter`, `Device`, `Queue`, sRGB `SurfaceConfiguration`, and the `Depth32Float` depth buffer (recreated on `resize()`). Requests mobile-safe limits (`downlevel_webgl2_defaults`). | `GpuContext::new()`, `resize()`, `reconfigure()`, `DEPTH_FORMAT` |
| `src/camera.rs` | Spherical orbit camera math (`glam`). Computes right-handed view & perspective matrices and widens vertical FOV in portrait mode (`effective_fov_y`) so models don't crop on narrow phone screens. | `OrbitCamera`, `orbit()`, `pan()`, `zoom()`, `view_proj()` |
| `src/scene.rs` | CPU & GPU geometry + material pipeline. Defines the interleaved `Vertex` layout (`position`, `normal`, `uv`, `color`), generates the built-in showcase meshes (`TorusKnot`, `UvSphere`, `CrystalPrism`), parses `.glb`/`.gltf` scene graphs with node transforms & embedded base-color textures, normalizes bounding boxes, and uploads vertex/index buffers + RGBA8 textures to `wgpu`. | `Vertex`, `BuiltinModel`, `ModelData`, `ModelData::from_gltf_bytes()`, `GpuModel` |
| `src/pipeline.rs` | GPU state setup: builds the `BindGroupLayout` (`binding(0)` uniform buffer, `binding(1)` albedo texture, `binding(2)` linear sampler), compiles WGSL modules into `RenderPipeline`s, holds preset shaders (`DEFAULT_PBR_WGSL`, `IRIDESCENT_SHADER_WGSL`, `NORMALS_SHADER_WGSL`), and validates live user edits safely inside `device.push_error_scope(Validation)` so typos never crash the app. | `FrameUniforms`, `ScenePipeline`, `try_reload_shader()` |
| `src/shaders/pbr.wgsl` | Default Cook-Torrance microfacet PBR shader: GGX normal distribution, Smith geometry shadowing, Schlick Fresnel, directional key + cool rim fill light, procedural studio softbox environment reflections, and ACES Filmic tonemapping. | `vs_main`, `fs_main`, `distribution_ggx`, `geometry_smith`, `fresnel_schlick`, `studio_environment` |

### `crates/app-shell/` — Shared Windowing, Input & HUD
| File | Responsibility | Key Types / Functions |
| :--- | :--- | :--- |
| `src/lib.rs` | Implements `winit::application::ApplicationHandler` (`SigilApp`). Handles window creation, Android `suspended()` / `resumed()` surface teardown, `.glb` drag-and-drop (`DroppedFile`), and composites `egui-wgpu` on top of the 3D render pass every frame. | `SigilApp`, `run_desktop()`, `run_with_event_loop()` |
| `src/input.rs` | Unified input translator: maps desktop mouse drag/wheel AND Android 1-finger drag / 2-finger pinch-pan into the exact same `OrbitCamera` calls. | `CameraInput`, `on_cursor_moved()`, `on_touch()` |
| `src/hud.rs` | Minimal dark-themed `egui` UI: top floating bar (`Sigil | FPS | Scene | Shader`, padded below Android's status bar), bottom `Scene & PBR` panel (model presets, Metallic/Roughness/Exposure sliders, light angles, color pickers), and the collapsible `WGSL Shader Editor` with live compile feedback. | `HudState`, `draw()` |

### Platform Shells, Android Packaging & CI/CD
| Path | Responsibility |
| :--- | :--- |
| `crates/desktop/src/main.rs` | Desktop binary entry point (`cargo run -p desktop`) — your fastest iteration and GPU debugging (RenderDoc) loop. |
| `crates/android/src/lib.rs` | Compiles as a `cdylib` (`libsigil_android.so`) exporting `#[unsafe(no_mangle)] pub fn android_main(app: AndroidApp)`. |
| `android-app/` | Minimal Gradle wrapper (`com.posei.sigil`, `targetSdk 36`, `minSdk 28`, R8/ProGuard with `GameActivity` JNI keep rules, crystal launcher icons). |
| `scripts/build-android.sh` | Cross-compiles `sigil-android` with Android NDK clang + `-Wl,-z,max-page-size=16384` (16 KB ELF page alignment required by Android 15+ / Google Play). |
| `.github/workflows/android-release.yml` | **`Build and Push to Play Store`** workflow: triggered on `v*` tags or manual dispatch; runs unit tests, builds release `arm64-v8a` `.so`, signs `.aab`/`.apk`, and publishes to Google Play Internal Testing. |

---

## 3. Lifecycle of a Single Frame

When `WindowEvent::RedrawRequested` fires in `crates/app-shell/src/lib.rs`:

```mermaid
sequenceDiagram
    participant OS as Window / Touch / Mouse
    participant Shell as app-shell (SigilApp)
    participant Core as renderer-core (Renderer)
    participant GPU as WebGPU (wgpu -> Vulkan / GLES)

    OS->>Shell: Input events (Touch / Mouse / DroppedFile)
    Shell->>Core: Update OrbitCamera / load_gltf_bytes / try_reload_shader
    Shell->>Shell: Build egui UI shapes & textures (HudState::draw)
    Shell->>Core: render_with_overlay(|device, queue, encoder, view| ...)
    Core->>GPU: surface.get_current_texture()
    Core->>GPU: queue.write_buffer(FrameUniforms)
    Core->>GPU: Pass 1: Clear color+depth, bind PBR pipeline & mesh, draw_indexed()
    Core->>Shell: Invoke overlay closure on same CommandEncoder & TextureView
    Shell->>GPU: Pass 2: Load color, draw egui overlay primitives
    Core->>GPU: queue.submit() + surface_texture.present()
```

---

## 4. How to Actually Learn Graphics From Sigil (Hands-On Path)

Running a working app is step zero; the real learning happens when you **change one layer at a time** and see the pixels respond immediately on desktop (`cargo run -p desktop`) and your phone.

### Level 1 — Shaders & Math (Zero Rust boilerplate)
* **Where:** Open Sigil → tap **Shader** (or edit `crates/renderer-core/src/shaders/pbr.wgsl`).
* **Try this:**
  1. Visualize individual PBR terms by returning them directly from `fs_main`:
     * Return `vec4(n * 0.5 + 0.5, 1.0)` (world normals)
     * Return `vec4(vec3(ndf), 1.0)` (GGX specular lobe — watch it tighten as you drag Roughness!)
     * Return `vec4(f, 1.0)` (Schlick Fresnel — watch edges glow at grazing angles!)
  2. Build a **cel / toon shader** by quantizing `ndotl` (`floor(ndotl * 4.0) / 4.0`) + adding a crisp dark silhouette outline when `ndotv < 0.25`.
  3. Animate vertices in `vs_main` using `uniforms.pbr_params.w` (elapsed time) to displace `in.position` along `in.normal`.

### Level 2 — Buffers, Bind Groups & Textures (`wgpu` Core Concepts)
* **Where:** Read `crates/renderer-core/src/gpu.rs`, `scene.rs`, and `pipeline.rs` side by side.
* **Try this:**
  1. Generate a **procedural checkerboard or brick texture** in `TextureData` and bind it to `UvSphere` to see UV wrapping and `wgpu::Sampler` filtering (`Nearest` vs `Linear`) in action.
  2. Add a **Normal Map** (`@binding(3)`) + tangent vectors to `Vertex`, and perturb `in.world_normal` in `pbr.wgsl` (TBN matrix).
  3. Add a **Wireframe toggle** by creating a second `RenderPipeline` with `PolygonMode::Line` (desktop) or barycentric edge shading in WGSL (works on Android too!).

### Level 3 — Multi-Pass Rendering (Real Engine Architecture)
* **Where:** `crates/renderer-core/src/lib.rs` (`render_with_overlay`) and `gpu.rs`.
* **Try this:**
  1. **Offscreen Render Target + Post-Processing:** Render the 3D scene into an offscreen `Rgba16Float` HDR texture instead of straight to the swapchain, then draw a fullscreen triangle in Pass 2 that applies vignette, chromatic aberration, or bloom before tonemapping.
  2. **Shadow Mapping:** Add a ground plane + a light-space depth-only Pass 0 (`Depth32Float` shadow texture), then sample it in `pbr.wgsl` with PCF soft shadows.

### Level 4 — Portability & Platform Shells
* **Where:** `crates/renderer-core` vs `crates/app-shell` / `crates/android`.
* **Try this:**
  1. **Android `.glb` File Picker:** Add a tiny Kotlin/Java `ActivityResultLauncher` in `MainActivity.java` that passes picked `.glb` bytes across JNI to `Renderer::load_gltf_bytes()`.
  2. **Web (WASM) Target:** Add `crates/web` (`wasm-bindgen`) pointing `Renderer::new` at an HTML `<canvas>`—proving `renderer-core` truly runs on Desktop, Android, and Browser from one codebase.

---

## 5. Useful Commands

```bash
# Fast desktop dev loop
cargo run -p desktop

# Unit tests (camera math + outward CCW mesh winding)
cargo test -p renderer-core

# Build & test on Android emulator (x86_64)
./scripts/build-android.sh x86_64 debug
./android-app/gradlew -p android-app assembleDebug
adb install -r android-app/app/build/outputs/apk/debug/app-debug.apk

# Ship a new release to Google Play Internal Testing via GitHub Actions
git tag v0.2.1 && git push origin v0.2.1
```
