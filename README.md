
# Toy Renderer

Goal
----

Build a minimal, educational GPU renderer in Rust focused on learning graphics pipelines and practical GPU programming and browser implementation.

Primary objectives:

- Render a simple scene (triangle/mesh) using `wgpu`.
- Implement a basic camera and transformation pipeline.
- Add hot swappable items
- Add simple shading (Lambertian or basic PBR) and lighting.
- 
- Keep the code small, well-documented, and easy to experiment with.

This repository is intended as a learning project rather than a production renderer. Contributions and experiments are welcome.

Building & Running
------------------

Requires Rust 1.95 or newer.

### Standalone app (native, best for debugging)

```sh
cargo run
```

Set `RUST_LOG=debug cargo run` for verbose logging. Close the window to quit.

The project Cargo config (`.cargo/config.toml`) supplies defaults of
`TOY_RENDERER_WINDOW_SYSTEM=x11` and `RUST_LOG=info`, so plain `cargo run` uses
the tested X11 path on Linux/WSL. Existing shell environment values take
precedence. These defaults apply to Cargo-launched processes, not direct binary
launches; Windows and browser code ignore the Linux window-system setting.

Native Windows selects DirectX 12; Linux/WSL selects Vulkan without probing
EGL/OpenGL. The selected backend must be available: neither platform falls back
to other GPU backends. Other platforms and browser builds retain wgpu's default
backend selection. Use `RUST_LOG=info cargo run` to see the selected GPU adapter.
For a native Windows executable, run Cargo with the Windows Rust toolchain,
not inside WSL.

If the WSLg Wayland connection disconnects with `Broken pipe`, select the X11
window-system path while keeping Vulkan:

```sh
TOY_RENDERER_WINDOW_SYSTEM=x11 RUST_LOG=info cargo run
```

Linux supports `TOY_RENDERER_WINDOW_SYSTEM=auto` (when unset outside Cargo), `x11`, and
`wayland`. X11 requires a working `DISPLAY`/X server. This selects the window
system, not the GPU backend; it does not repair the Wayland compositor itself.

### Browser (wasm)

Requires `wasm-pack` (`cargo install wasm-pack`).

```sh
wasm-pack build --target web --dev   # use --release for optimized builds
python3 -m http.server 8080          # any static file server works
```

Then open http://localhost:8080 in a browser. The app renders into the
`<canvas id="canvas">` element in `index.html`. WebGPU is used when available,
with a WebGL2 fallback (via wgpu's `webgl` feature).

### Camera controls

- Hold the right mouse button and drag to look around.
- WASD moves along the camera's local forward/right axes.
- Space / Left Ctrl moves along the camera's local up/down axis.
- Q / E rolls; either Shift key triples movement speed.
- Escape cancels held controls; leaving the window or losing focus resets input.

The free-flight camera stores a normalized quaternion and applies rotations
around local axes, with no pitch clamp or Euler-angle accumulation. Movement
uses elapsed frame time and normalized input so diagonals are not faster.
Browser dragging does not require pointer lock.

### Scene and coordinates

The **Scene** dropdown lets you choose an asteroid count from 0 to 128, then
apply it. Asteroids are generated deterministically and each has its own orbit
and spin. The **Coordinates** dropdown selects the format shown in the right
inspector. Click the ground grid to select a world-space point and display a
marker there. Click an asteroid to select the nearest visible asteroid; a
screen-space square tracks its projected bounds as it moves. Clicking empty sky
clears the current selection.

The **Scene** menu also offers **4x MSAA** when the adapter supports 4x color,
depth, and color resolve. It is off by default. The scene is resolved before
the single-sample editor UI is drawn. Wireframe edges use screen-space
derivatives independently of MSAA; neither technique eliminates temporal
shimmer. Library users can keep `SceneRenderer::new` and `depth_view` for 1x,
or use `SceneRenderer::with_sample_count`, `depth_view_with_sample_count`, and
`multisampled_color_view` for a 4x scene pass and resolve into a 1x target.
Check adapter format features before requesting 4x and use matching sample
counts for the scene pipeline, color, and depth attachments.
On native platforms, `TOY_RENDERER_MSAA=4 cargo run` starts with 4x enabled
when supported; otherwise it logs a warning and uses 1x.

- Cartesian: x, y, z.
- Polar: radius and azimuth in the XZ ground plane, plus y height.
- Spherical: radius, azimuth `theta`, and elevation `phi` from the XZ plane.

The asteroid simulation lives in `src/asteroid_field.rs`; coordinate conversion
and picking are in `src/coordinates.rs`; the UI and selection marker have their
own modules. `State` coordinates these systems with the camera and renderer.
`Scene::set_emissive_tint` gives an ordinary mesh a steady unlit color; it does
not illuminate other geometry. `Scene::set_glow_tint` creates a soft radial
halo with adjustable opacity; `Scene::set_glow_opacity` updates it at runtime.
Glow meshes are alpha blended, depth tested, and do not write depth.
`Scene::set_tint` restores directional shading.

### Adding scene objects

The startup scene contains a ground grid and rotating cube. The pipeline embeds
`assets/shaders/wireframe.wgsl` at build time. It draws triangle meshes with
camera/model uniforms, barycentric wireframe edges, and depth testing; the same
shader draws anti-aliased, distance-faded grid lines across the ground plane.
The default camera is angled down so the grid is visible immediately. Shader
edits take effect after rebuilding either target.

Add a mesh from local-space triangles through `State::add_mesh`:

```rust
let triangle = [[[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]]];
let object = state.add_mesh(
	&triangle,
	glam::Mat4::from_translation(glam::Vec3::new(3.0, 0.0, 0.0)),
)?;
state.scene.objects[object].transform = glam::Mat4::IDENTITY;
```

Transforms are uploaded each frame. `state.scene.objects.clear()` starts an
empty scene, and `remove(index)` removes an object. Returned indices are vector
positions, not stable IDs; removal shifts subsequent indices. All objects
currently share the same shader/material.

`cargo test --lib` checks camera and mesh data. To also verify shader rendering
and transforms through offscreen GPU pixel readback on a machine with a graphics
adapter, run:

```sh
cargo test --lib scene::tests::shader_draws_objects -- --ignored
```

### Native startup smoke test

The offscreen shader test does not exercise the desktop compositor or window
surface. To test actual window creation, GPU initialization, and presentation:

```sh
cargo run -- --smoke-test
cargo test --test native_startup -- --ignored --nocapture
```

The smoke mode exits successfully only after presenting three frames. The
integration test runs the executable in a subprocess, drains both output pipes,
and fails on a nonzero exit or a 25-second deadline, including captured output in
failure diagnostics. A Linux negative case verifies startup failure without
display environment variables. These tests are opt-in because they need a
desktop display and graphics adapter.

Portal timeouts and EGL probe errors alone are not test failures: another GPU
backend may still work. The test checks the outcome, not log severity. It does
not prove that the window is visually correct or catch failures occurring after
the three-frame startup check; keep the offscreen pixel test for shader output.

For longer native checks, set `TOY_RENDERER_SMOKE_FRAMES` to a positive frame
count. The X11 regression test requires 600 presented frames within the same
25-second subprocess deadline:

```sh
TOY_RENDERER_WINDOW_SYSTEM=x11 TOY_RENDERER_SMOKE_FRAMES=600 cargo run -- --smoke-test
cargo test --test native_startup native_x11_window_presents_six_hundred_frames -- --ignored
```
