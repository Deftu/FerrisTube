# Patches to `wgpu-hal`

A copy of [wgpu-hal 31.0.1](https://crates.io/crates/wgpu-hal/31.0.1) (MIT or Apache-2.0) with one change:

- `src/gles/egl.rs`: if there is no EGL configuration that can also draw off-screen, `choose_config` asks for one that only
  has to draw into windows. Before version 25.3, Mesa has no other kind on Wayland: Ubuntu 24.04 has 25.2. Without this, OpenGL
  isn't found there, and the window doesn't open on computers without Vulkan. Where wgpu found a configuration before, it still gets the same one.

The examples are left out, with their entries in `Cargo.toml`.

wgpu knows about it as [#11459](https://github.com/gfx-rs/wgpu/issues/11459). Delete this copy, and its line in the
`Cargo.toml` of the workspace, once we use a version of wgpu with [#11460](https://github.com/gfx-rs/wgpu/pull/11460) or
another fix for that issue. 31.0.1, the newest one when this was written, has none.
