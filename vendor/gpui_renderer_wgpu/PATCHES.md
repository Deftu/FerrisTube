# Patches to `gpui_renderer_wgpu`

A copy of [gpui_renderer_wgpu 0.3.0](https://crates.io/crates/gpui_renderer_wgpu/0.3.0) (Apache-2.0) that draws
video surfaces, for Linux and Android:

- `src/wgpu_video.rs`: `Videos`, which asks each video for its picture before a frame is recorded, and uploads it as two
  textures. A picture that was uploaded before isn't uploaded again, and textures are used again for the next one. Without
  16-bit textures, videos with 10 bits per color are shown with 8.
- `src/shaders.wgsl`: `vs_video` and `fs_video`, in place of the surface shader that nothing called. They do the same as
  the video shaders of `gpui_renderer_d3d11`: the YCbCr matrix, rounded corners, sharpness, and HDR videos fitted into SDR.
- `src/wgpu_renderer.rs`: the pipeline for it, and the call for `PrimitiveBatch::Surfaces`.
- `src/wgpu_dma_buf.rs`: `DmaBufs`, only on Linux, takes the pictures of a hardware decoder without a copy. The driver is
  asked first whether it can read their layout. The decoder gets a picture back when the graphics card is done with it.
- `src/wgpu_glow.rs`, `src/shaders_glow.wgsl`: `VideoGlow` and `GlowLook`, the light around a video. They do the same as those
  of `gpui_renderer_d3d11`.
- `src/wgpu_sphere.rs`, `src/shaders_sphere.wgsl`: draws `gpui`'s `SphereVideo`, a video that goes all around the person,
  as a map of the globe or on a mesh. They do the same as those of `gpui_renderer_d3d11`. The light around such a video is
  made from a small copy of what shows.
- `src/wgpu_hdr.rs`: HDR videos brighter than white. `set_display_headroom` says how many times as bright as white the
  display gets, which only Android does. Once an HDR video is drawn there, `draw` goes on with a surface in
  `Rgba16Float` and extended sRGB, and with the usual one as soon as no HDR video is left. What was on screen stays until
  the first frame of the new surface. Everything is still drawn with sRGB's curve and white at 1, so it blends in the same
  way and there is no output pass. The pipelines for it are made once, on another thread, while the video still plays in
  SDR. Without headroom the video looks as in SDR, and the glow always does. `HdrParams::above_white` in `gpui` has the
  numbers for it. If the driver has no such surface, or it doesn't work, the window stays in SDR.
- `src/wgpu_backdrop.rs`, `src/shaders_backdrop.wgsl`: what `Window::set_backdrop` and `showing_backdrop` in `gpui` ask for. The
  frame starts with the backdrop. Rectangles that show it are drawn with the opaque ones, which write their color without
  blending. Everything softer has two pipelines whose blend constant is the backdrop. They're made with the first such frame.
- `src/wgpu_blur.rs`: what `VideoSource::blurs_below` asks for. `WgpuRendererCore::blur_below` draws that part of the window a second time,
  only with what lies below, into a texture of that size. It's shrunk to an eighth, blurred in both directions and drawn
  enlarged. `origin` in the shaders' `GlobalParams` says where such a part begins. If an opaque rectangle above covers all of it,
  as a page does that fills the window, nothing of this happens. The shared loop over the batches is `draw_batches`.
- `src/wgpu_renderer.rs`: `WgpuRenderer::can_be_seen_through`. The driver needs a surface with premultiplied alpha, which wgpu has
  with Vulkan and not with OpenGL.
- `src/wgpu_renderer.rs`: `WgpuRenderer::take_lost_surface` says that a surface was lost, for a platform that can make a new
  one. Only Android asks so far.
- `src/wgpu_drawn.rs`: `DrawnFormats` asks the graphics card once which formats the light, its black bars and the copy of a 360-degree
  video can be drawn into. With OpenGL, many drivers can't draw into floats: Mesa's for computers, for example.
- `src/wgpu_corners.rs`: `WgpuRenderer::set_corner_radius` rounds the corners of the whole window.
- `src/wgpu_renderer.rs`: `render_frame_or_less`. wgpu shows an empty window if the driver refuses a frame. One with a video is
  drawn again instead, first with copied pictures, then with 8 bits and no light, and at last without the video. `Without` in
  `src/wgpu_video.rs` has the steps. The next video starts at the second to last one. If the graphics card is lost soon after its
  first video, the new device starts one step further. The log says so once for each step.
- `src/wgpu_renderer.rs`: the name of the driver in `gpu_specs` begins with Vulkan or OpenGL.
- `src/wgpu_context.rs`: logs the first errors of a device, because the last one is often only a consequence.
- `src/wgpu_context.rs`: asks for `TEXTURE_FORMAT_16BIT_NORM` where the graphics card has it.
- `src/wgpu_context.rs`: on Android, `WgpuContext::instance` has either Vulkan or OpenGL, never both, as only one of them can
  have the window.
- `src/android_fonts.rs`: Android's fonts and which one to take for each script, because `cosmic-text` knows neither.
  `src/cosmic_text_system.rs` uses it on Android, and `Cargo.toml` has `sys-locale` and `unicode-script` for it.
- `src/cosmic_text_system.rs`: what Unicode calls an emoji gets the installed font for colored emojis, except on Android,
  whose order of fonts begins with it. `cosmic-text` only takes it for what no other font has, and DejaVu Sans has plain shapes
  for many faces. `EmojiFont` is looked for once, with the first emoji: "Noto Color Emoji", then one whose name says so, then any
  other that draws a face in color. U+FE0E still asks for the plain shape, and what is a plain sign by default, like a heart
  without U+FE0F, keeps its font. `Cargo.toml` has `unicode-properties` for it.
- `src/wgpu_hardware_buffer.rs` and its folder, only for Android: takes the buffers that MediaCodec writes into. wgpu has
  no textures for their formats, so a small Vulkan pass copies the samples, unchanged, into textures for luma and chroma.
  `src/wgpu_context.rs` opens the device with the extensions for it. The `.spv` files are made from the GLSL beside them
  with `glslc --target-env=vulkan1.1 -O`.
- `src/wgpu_read_back.rs`, only for Android: copies such a picture into memory when the app asks for its samples.
- `src/gpui_renderer_wgpu.rs`: declares and exports the new modules.

The benchmarks are left out, with their entries in `Cargo.toml`.
