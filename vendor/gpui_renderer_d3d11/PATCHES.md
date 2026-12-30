# Patches to `gpui_renderer_d3d11`

A copy of [gpui_renderer_d3d11 0.3.0](https://crates.io/crates/gpui_renderer_d3d11/0.3.0)
(Apache-2.0) that also draws videos, in SDR and HDR, and a glow around them. These are the changes:

- `src/directx_video.rs`: `VideoPipeline`, which opens shared NV12 and P010 textures and draws them. The chroma
  texture is at slot 4, because paths leave their buffers bound at slots 2 and 3 for the whole scene.
  It cuts off black bars in the picture that a glow covers.
- `src/directx_glow.rs`: `GlowPipeline`, which spreads the edges of a picture outwards on small
  textures, blurs them and draws them enlarged. A video source asks for a glow by returning a
  `VideoGlow` as the `keepalive` of its frame, which needs no change to gpui.
- `src/directx_sphere.rs`: `SpherePipeline`, for videos that go all around a person, as a map of the globe or
  on a mesh. It draws the part that a `SphereView` looks at straight from the decoded texture. A video source
  asks for it by returning a `SphereVideo` as the `keepalive` of its frame. `VideoGlow::look_into` lets the glow
  come from what shows, through a small copy of it. Its shaders are created when they're first needed.
- `src/directx_filter.rs`: `FilteredVideo`, a video with a `gpui::VideoFilter`: its brightness, contrast, saturation
  and sharpness. The first three are worked into the YCbCr to RGB matrix, which also reaches the glow, and
  cost the shader nothing. Sharpness has a shader of its own (`sharp_video`), created when it's first
  needed, so a video without a filter is drawn by the usual one. A video source
  asks for a filter by returning a `FilteredVideo` as the `keepalive` of its frame.
- `src/directx_last_frame.rs`: `LastFrame`, a copy of one frame of a window, made on the GPU and only when
  asked for: of the next one presented, or of one that is drawn with a size of its own and never shown. A
  video source draws it by returning it as the `keepalive` of its frame. Its shader is created when it's
  first needed. `LastFrame::see_through` keeps the frame twice, once on black and once on white. `SeeThrough`
  works out from both what is see-through, also for subpixel text, and draws the frame over something else.
- `src/directx_curtain.rs`: `Curtain`, another window that shows the content of one, because Windows can't
  change the size of a window together with its content. `draw` moves the content between the two in one
  commit of DirectComposition. A window that is resized behind its curtain gets a new swap chain, and the
  curtain goes on showing the old one until the new one is ready.
- `src/directx_hdr.rs`: HDR videos, in PQ and HLG. `set_display_light` tells the renderer about a display in
  HDR mode. Once an HDR video is drawn there, `draw` goes on with a swap chain for linear colors that can be
  brighter than white (`R16G16B16A16_FLOAT`), and with the usual one as soon as no HDR video is left. The
  old swap chain stays on screen until the new one has the same scene. The window is still drawn as before,
  with sRGB's curve and white at 1, into a texture of its own, so that everything over the video blends in
  the same way, and `hdr_output` turns it into light. Without such a display, or without DirectComposition,
  the video is fitted into SDR with the curve of ITU-R BT.2390, and so is the glow everywhere. Without an
  HDR video, nothing of this exists.
- `src/shaders.hlsl`, `build.rs`: the `video`, `sharp_video`, `last_frame`, `glow_bars`, `glow_spread`, `glow_blur`,
  `glow`, `see_through`, `hdr_video`, `hdr_glow_spread`, `hdr_output`, `sphere_video`, `hdr_sphere_video`,
  `sphere_copy`, `mesh_video`, `hdr_mesh_video` and `mesh_copy` shader modules.
- `src/directx_renderer.rs`: `draw_surfaces` uses the pipeline, and `render` lets go of its textures
  once no video is on screen, and of the glow's once no glow is. A few helpers are `pub(crate)`.
- `src/gpui_renderer_d3d11.rs`: declares the new modules and exports `GlowLook`, `VideoGlow`,
  `FilteredVideo`, `SphereVideo`, `SphereLook`, `SphereSurface`, `SphereView`, `LastFrame`, `SeeThrough`,
  `Curtain`, `ShownIn`, `display_light` and `set_display_light`.
