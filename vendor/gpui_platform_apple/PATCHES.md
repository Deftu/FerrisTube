# Patches to `gpui_platform_apple`

A copy of [gpui_platform_apple 0.3.0](https://crates.io/crates/gpui_platform_apple/0.3.0) (Apache-2.0) that draws videos
with their own colors. Upstream draws one kind of buffer: BT.601 with the full range and 8 bits.

- `src/metal_renderer.rs`: `draw_videos` in place of `draw_surfaces`. It asks each video for its `CVPixelBuffer`, with 8 or
  10 bits, once per frame of the window. The format of the buffer says whether the samples use the full range, because
  only the decoder knows. A video that can't be drawn no longer takes the rest of the window with it, and a picture is
  kept until the graphics card has read it. `VideoInputIndex`, `GlowInputIndex` and `SphereInputIndex` number what the
  shaders take.
- `src/metal_renderer.rs`: the pipelines are in a struct, `Pipelines`, because a window in HDR has another format.
- `src/metal_hdr.rs`: HDR videos. `set_display_light` tells the renderer of a layer what its display can show. While an HDR
  video is in the scene, the layer takes extended sRGB in `RGBA16Float`, where 1 is the white of everything else and HDR
  goes on above it. So the window is drawn and blended as before. Without such a display, the video is fitted into SDR.
- `src/metal_hdr.rs`: a layer always has a color space, sRGB if nothing else is asked for. Without one, displays with more
  colors show everything too colorful, and it would change when HDR starts.
- `src/metal_renderer.rs`: `from_layer`, which only iOS uses, allows HDR too, from iOS 16 on.
- `src/metal_glow.rs`: `GlowPipeline`, the same light around a video as in `gpui_renderer_d3d11`. A video source asks for it
  by returning a `VideoGlow` as the `keepalive` of its frame. It's drawn into small textures before the pass for the
  window begins, because that one can't be interrupted without losing its depth buffer.
- `src/metal_sphere.rs`: `SpherePipeline`, for videos that go all around a person, as a map of the globe or on a mesh. It
  draws the part that a person looks at straight from the decoded picture. A video source asks for it with gpui's
  `SphereVideo`, and `VideoGlow::look_into` lets the light come from what shows. A mesh ends behind the person with the
  depth, and at the edges with the scissor rectangle, so it needs no clip distances.
- `src/shaders.metal`: `video_vertex` and `video_fragment` in place of the surface shaders, and the `glow_`, `globe_` and
  `mesh_` shaders. They do the same as those of `gpui_renderer_d3d11`: the YCbCr matrix, rounded corners, sharpness,
  HDR, the light and videos all around the person.
- `src/gpui_platform_apple.rs`: declares the new modules and exports `GlowLook`, `VideoGlow`, `display_light` and
  `set_display_light`.
- `build.rs`: gives `VideoInputIndex`, `GlowInputIndex` and `SphereInputIndex` to the shaders.
- `Cargo.toml`: the feature `MTLArgument`, for index buffers.

The test for drawing a CoreVideo surface is left out, and so are the entries for tests in `Cargo.toml`.
