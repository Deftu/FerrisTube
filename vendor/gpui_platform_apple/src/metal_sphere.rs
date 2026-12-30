// Written for FerrisTube. See PATCHES.md.
use std::{mem, ptr, sync::Arc};

use anyhow::{Context, Result};
use gpui::{
    DevicePixels, Size, SphereLook, SphereParams, SphereSurface, SphereView, VideoFrame,
    VideoParams, size, sphere_copy_size,
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLDevice, MTLIndexType,
    MTLLibrary, MTLLoadAction, MTLPixelFormat, MTLPrimitiveType, MTLRenderCommandEncoder,
    MTLRenderPassDescriptor, MTLRenderPipelineDescriptor, MTLRenderPipelineState,
    MTLResourceOptions, MTLScissorRect, MTLStoreAction,
};

use crate::metal_glow::{Planes, Texture, new_target};
use crate::metal_renderer::{GlobalInputIndex, SphereInputIndex, VideoInputIndex};

type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;

/// For one kind of target.
pub(crate) struct SpherePrograms {
    globe: Pipeline,
    mesh: Pipeline,
}

/// What is drawn into, and its size.
pub(crate) struct Target<'a> {
    pub encoder: &'a ProtocolObject<dyn MTLRenderCommandEncoder>,
    pub size: Size<DevicePixels>,
}

struct MeshBuffers {
    // Another mesh can't get the same address while this is held.
    made_of: Arc<[[f32; 5]]>,
    corners: Buffer,
    indices: Buffer,
    count: usize,
}

/// What shows of a frame, small and still in the frame's own colors.
struct ViewCopy {
    size: [u32; 2],
    luma: Texture,
    chroma: Texture,
    of: Option<(u64, SphereView)>,
}

#[derive(Default)]
pub(crate) struct SpherePipeline {
    meshes: Vec<MeshBuffers>,
    copy_programs: Option<SpherePrograms>,
    copy: Option<ViewCopy>,
}

impl SpherePrograms {
    /// Blends like an ordinary video.
    pub(crate) fn for_window(
        device: &ProtocolObject<dyn MTLDevice>,
        library: &ProtocolObject<dyn MTLLibrary>,
        format: MTLPixelFormat,
    ) -> Result<Self> {
        let depth = MTLPixelFormat::Depth32Float;
        let new = |functions| build(device, library, functions, &[format], depth, true);
        Ok(Self {
            globe: new(["video_vertex", "globe_fragment"])?,
            mesh: new(["mesh_vertex", "mesh_fragment"])?,
        })
    }

    fn for_copy(
        device: &ProtocolObject<dyn MTLDevice>,
        library: &ProtocolObject<dyn MTLLibrary>,
    ) -> Result<Self> {
        let formats = [MTLPixelFormat::R16Unorm, MTLPixelFormat::RG16Unorm];
        let depth = MTLPixelFormat::Invalid;
        let new = |functions| build(device, library, functions, &formats, depth, false);
        Ok(Self {
            globe: new(["video_vertex", "globe_copy_fragment"])?,
            mesh: new(["mesh_vertex", "mesh_copy_fragment"])?,
        })
    }
}

impl SpherePipeline {
    /// Has everything ready for these views, and lets go of meshes that none of them has.
    pub(crate) fn prepare(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        looks: impl Iterator<Item = SphereLook>,
    ) -> Result<()> {
        let mut used = 0;
        for look in looks {
            let SphereSurface::Mesh { corners, indices } = &look.surface else {
                continue;
            };
            match self.meshes.iter().position(|mesh| Arc::ptr_eq(&mesh.made_of, corners)) {
                Some(at) if at < used => {}
                Some(at) => {
                    self.meshes.swap(at, used);
                    used += 1;
                }
                None => {
                    self.meshes.insert(used, MeshBuffers::new(device, corners, indices)?);
                    used += 1;
                }
            }
        }
        self.meshes.truncate(used);
        Ok(())
    }

    /// Fills the bounds in `video`. A mesh goes onto black, because it can leave places out.
    pub(crate) fn draw(
        &self,
        target: &Target,
        programs: &SpherePrograms,
        look: &SphereLook,
        video: &VideoParams,
        sphere: &SphereParams,
        planes: Planes,
    ) {
        let encoder = target.encoder;
        encoder.setRenderPipelineState(&programs.globe);
        // SAFETY: Metal copies the parameters, whose layouts match the shaders', and both planes match their slots.
        unsafe {
            for (bytes, index) in [
                (video.as_bytes(), VideoInputIndex::Params as usize),
                (sphere.as_bytes(), SphereInputIndex::Params as usize),
            ] {
                let start = ptr::NonNull::from(bytes).cast();
                encoder.setVertexBytes_length_atIndex(start, bytes.len(), index);
                encoder.setFragmentBytes_length_atIndex(start, bytes.len(), index);
            }
            encoder.setFragmentTexture_atIndex(
                Some(planes.luma),
                VideoInputIndex::LumaTexture as usize,
            );
            encoder.setFragmentTexture_atIndex(
                Some(planes.chroma),
                VideoInputIndex::ChromaTexture as usize,
            );
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
        }

        let SphereSurface::Mesh { corners, .. } = &look.surface else {
            return;
        };
        let mesh = self.meshes.iter().find(|mesh| Arc::ptr_eq(&mesh.made_of, corners));
        let (Some(mesh), Some(room)) = (mesh, room(video, target.size)) else {
            return;
        };
        encoder.setRenderPipelineState(&programs.mesh);
        encoder.setScissorRect(room);
        // SAFETY: the corners have the shader's layout, the numbers were checked against how many there are, and the
        // buffer has `count` of them.
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(
                Some(&mesh.corners),
                0,
                SphereInputIndex::Corners as usize,
            );
            encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(
                MTLPrimitiveType::Triangle,
                mesh.count,
                MTLIndexType::UInt32,
                &mesh.indices,
                0,
            );
        }
        encoder.setScissorRect(MTLScissorRect {
            x: 0,
            y: 0,
            width: target.size.width.0 as usize,
            height: target.size.height.0 as usize,
        });
    }

    /// Copies what shows into small textures for the light around it.
    #[expect(clippy::too_many_arguments, reason = "they are all needed, and only one place calls it")]
    pub(crate) fn copy(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        library: &ProtocolObject<dyn MTLLibrary>,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        look: &SphereLook,
        frame: &VideoFrame,
        aspect: f32,
        planes: Planes,
    ) -> Result<Planes<'_>> {
        let wanted = sphere_copy_size(aspect);
        let mut copy = match self.copy.take().filter(|copy| copy.size == wanted) {
            Some(copy) => copy,
            None => ViewCopy {
                size: wanted,
                luma: new_target(device, wanted, MTLPixelFormat::R16Unorm)?,
                chroma: new_target(device, wanted, MTLPixelFormat::RG16Unorm)?,
                of: None,
            },
        };
        let of = Some((frame.id, look.view));
        if copy.of != of {
            let programs = match self.copy_programs.take() {
                Some(programs) => programs,
                None => SpherePrograms::for_copy(device, library)?,
            };
            let encoder = begin(commands, &copy)?;
            let sides = wanted.map(|side| DevicePixels(side as i32));
            let target = Target {
                encoder: &encoder,
                size: size(sides[0], sides[1]),
            };
            // SAFETY: Metal copies the size, which matches the shaders'.
            unsafe {
                encoder.setVertexBytes_length_atIndex(
                    ptr::NonNull::from(&target.size).cast(),
                    mem::size_of::<Size<DevicePixels>>(),
                    GlobalInputIndex::ViewportSize as usize,
                );
            }
            let all = [0.0, 0.0, wanted[0] as f32, wanted[1] as f32];
            let video = VideoParams {
                bounds: all,
                content_mask: all,
                corner_radii: [0.0; 4],
                rows: [[0.0; 4]; 3],
                hdr: [[0.0; 4]; 3],
                options: [0.0; 4],
            };
            let sphere = SphereParams::new(look, frame, aspect);
            self.draw(&target, &programs, look, &video, &sphere, planes);
            encoder.endEncoding();
            self.copy_programs = Some(programs);
            copy.of = of;
        }
        let copy = self.copy.insert(copy);
        Ok(Planes {
            luma: &copy.luma,
            chroma: &copy.chroma,
        })
    }
}

/// The pixels whose middle is inside of both the video and what it's cut to. Nothing if there are none.
fn room(video: &VideoParams, target: Size<DevicePixels>) -> Option<MTLScissorRect> {
    let side = |at: usize, end: i32| {
        let [bounds, mask] = [video.bounds, video.content_mask].map(|area| [area[at], area[at] + area[at + 2]]);
        let pixel = |edge: f32| (edge - 0.5).ceil().clamp(0.0, end as f32) as usize;
        let start = pixel(bounds[0].max(mask[0]));
        let length = pixel(bounds[1].min(mask[1])).checked_sub(start)?;
        (length > 0).then_some((start, length))
    };
    let ((x, width), (y, height)) = (side(0, target.width.0)?, side(1, target.height.0)?);
    Some(MTLScissorRect {
        x,
        y,
        width,
        height,
    })
}

impl MeshBuffers {
    fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        corners: &Arc<[[f32; 5]]>,
        indices: &Arc<[u32]>,
    ) -> Result<Self> {
        Ok(Self {
            made_of: corners.clone(),
            corners: buffer(device, corners)?,
            indices: buffer(device, indices)?,
            count: indices.len(),
        })
    }
}

fn buffer<T: Copy>(device: &ProtocolObject<dyn MTLDevice>, content: &[T]) -> Result<Buffer> {
    // SAFETY: `content` has this many bytes, and is copied during the call.
    let buffer = unsafe {
        device.newBufferWithBytes_length_options(
            ptr::NonNull::from(content).cast(),
            mem::size_of_val(content),
            MTLResourceOptions::StorageModeShared,
        )
    };
    buffer.context("allocating a buffer for a mesh")
}

fn begin(
    commands: &ProtocolObject<dyn MTLCommandBuffer>,
    copy: &ViewCopy,
) -> Result<Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>> {
    let pass = MTLRenderPassDescriptor::new();
    for (index, texture) in [&copy.luma, &copy.chroma].into_iter().enumerate() {
        // SAFETY: a pass has eight color attachments.
        let color = unsafe { pass.colorAttachments().objectAtIndexedSubscript(index) };
        color.setTexture(Some(texture));
        color.setLoadAction(MTLLoadAction::DontCare);
        color.setStoreAction(MTLStoreAction::Store);
    }
    commands
        .renderCommandEncoderWithDescriptor(&pass)
        .context("creating a render command encoder for what shows of a video")
}

fn build(
    device: &ProtocolObject<dyn MTLDevice>,
    library: &ProtocolObject<dyn MTLLibrary>,
    functions: [&str; 2],
    formats: &[MTLPixelFormat],
    depth: MTLPixelFormat,
    blends: bool,
) -> Result<Pipeline> {
    let function = |name: &str| {
        library
            .newFunctionWithName(&NSString::from_str(name))
            .with_context(|| format!("locating the shader {name}"))
    };
    let [vertex, fragment] = functions;
    let (vertex, shader) = (function(vertex)?, function(fragment)?);
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setLabel(Some(&NSString::from_str(fragment)));
    descriptor.setVertexFunction(Some(&vertex));
    descriptor.setFragmentFunction(Some(&shader));
    descriptor.setDepthAttachmentPixelFormat(depth);
    for (index, format) in formats.iter().enumerate() {
        // SAFETY: a pipeline has eight color attachments.
        let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(index) };
        color.setPixelFormat(*format);
        color.setBlendingEnabled(blends);
        if blends {
            color.setSourceRGBBlendFactor(MTLBlendFactor::SourceAlpha);
            color.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            color.setSourceAlphaBlendFactor(MTLBlendFactor::One);
            color.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        }
    }
    device
        .newRenderPipelineStateWithDescriptor_error(&descriptor)
        .with_context(|| format!("creating the pipeline for {fragment}"))
}
