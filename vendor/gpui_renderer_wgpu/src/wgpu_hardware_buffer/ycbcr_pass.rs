// Written for FerrisTube. See PATCHES.md.
use anyhow::{Context as _, Result, ensure};
use ash::vk;
use std::{any::Any, ffi::c_void, io::Cursor, slice, sync::Arc};
use wgpu::hal::api::Vulkan;

const VERTEX: &[u8] = include_bytes!("picture.vert.spv");
const LUMA: &[u8] = include_bytes!("luma.frag.spv");
const CHROMA: &[u8] = include_bytes!("chroma.frag.spv");
/// Some formats need several for one picture.
const DESCRIPTORS: u32 = 8;

/// How the samples of a picture are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourceFormat {
    /// `UNDEFINED` if only the driver knows it.
    pub(crate) format: vk::Format,
    /// What the driver calls it then, or 0.
    pub(crate) external: u64,
    /// Red, green, blue and alpha.
    pub(crate) components: [vk::ComponentSwizzle; 4],
    /// Whether chroma can be read from between two columns of luma.
    pub(crate) is_midpoint: bool,
}

/// A picture on the graphics card that wgpu can't read, and what has to be destroyed after it was read.
pub(crate) struct Source {
    pub(crate) image: vk::Image,
    pub(crate) memory: vk::DeviceMemory,
    pub(crate) format: SourceFormat,
    /// How much of its width and height the video takes.
    pub(crate) used: [f32; 2],
    /// The queue family that it comes from.
    pub(crate) owner: u32,
    /// The layout that it comes in.
    pub(crate) layout: vk::ImageLayout,
    #[expect(dead_code, reason = "it only has to live as long as this")]
    pub(crate) keepalive: Arc<dyn Any + Send + Sync>,
}

/// Copies the samples of such pictures, unchanged, into a texture for luma and one for chroma.
pub(crate) struct YcbcrPass {
    device: ash::Device,
    // The raw one lives as long as this.
    _owner: wgpu::Device,
    queue_family: u32,
    source: SourceFormat,
    targets: [wgpu::TextureFormat; 2],
    conversion: vk::SamplerYcbcrConversion,
    sampler: vk::Sampler,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    render_passes: [vk::RenderPass; 2],
    pipelines: [vk::Pipeline; 2],
}

/// Everything that one copy needs until the graphics card is done with it.
struct Copy {
    pass: Arc<YcbcrPass>,
    source: Source,
    source_view: vk::ImageView,
    pool: vk::DescriptorPool,
    views: [vk::ImageView; 2],
    framebuffers: [vk::Framebuffer; 2],
    _targets: [wgpu::Texture; 2],
}

fn raw_format(format: wgpu::TextureFormat) -> Result<vk::Format> {
    Ok(match format {
        wgpu::TextureFormat::R8Unorm => vk::Format::R8_UNORM,
        wgpu::TextureFormat::Rg8Unorm => vk::Format::R8G8_UNORM,
        wgpu::TextureFormat::Rgb10a2Unorm => vk::Format::A2B10G10R10_UNORM_PACK32,
        other => anyhow::bail!("a video can't be copied into {other:?}"),
    })
}

fn color_range() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1)
}

impl YcbcrPass {
    pub(crate) fn new(
        device: &wgpu::Device,
        source: SourceFormat,
        targets: [wgpu::TextureFormat; 2],
    ) -> Result<Arc<Self>> {
        // SAFETY: the raw device is only used while `_owner` keeps it. Everything made from it is destroyed in `drop`,
        // also if a later step fails, where what isn't there yet is null and destroying it does nothing.
        unsafe {
            let hal = device.as_hal::<Vulkan>().context("the window isn't drawn with Vulkan")?;
            let raw = hal.raw_device().clone();
            let mut pass = Self {
                device: raw.clone(),
                _owner: device.clone(),
                queue_family: hal.queue_family_index(),
                source,
                targets,
                conversion: vk::SamplerYcbcrConversion::null(),
                sampler: vk::Sampler::null(),
                set_layout: vk::DescriptorSetLayout::null(),
                layout: vk::PipelineLayout::null(),
                render_passes: [vk::RenderPass::null(); 2],
                pipelines: [vk::Pipeline::null(); 2],
            };
            drop(hal);

            let mut external = vk::ExternalFormatANDROID::default().external_format(source.external);
            let offset =
                if source.is_midpoint { vk::ChromaLocation::MIDPOINT } else { vk::ChromaLocation::COSITED_EVEN };
            let [r, g, b, a] = source.components;
            let mut conversion = vk::SamplerYcbcrConversionCreateInfo::default()
                .format(source.format)
                // The shader for videos knows the matrix and the range, and drivers guess.
                .ycbcr_model(vk::SamplerYcbcrModelConversion::RGB_IDENTITY)
                .ycbcr_range(vk::SamplerYcbcrRange::ITU_FULL)
                .components(vk::ComponentMapping { r, g, b, a })
                .x_chroma_offset(offset)
                .y_chroma_offset(offset)
                .chroma_filter(vk::Filter::NEAREST);
            if source.external != 0 {
                conversion = conversion.push_next(&mut external);
            }
            pass.conversion = raw.create_sampler_ycbcr_conversion(&conversion, None)?;

            let mut with_conversion = vk::SamplerYcbcrConversionInfo::default().conversion(pass.conversion);
            let sampler = vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::NEAREST)
                .min_filter(vk::Filter::NEAREST)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .push_next(&mut with_conversion);
            pass.sampler = raw.create_sampler(&sampler, None)?;

            let samplers = [pass.sampler];
            let binding = vk::DescriptorSetLayoutBinding::default()
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)
                .immutable_samplers(&samplers);
            let set_layout = vk::DescriptorSetLayoutCreateInfo::default().bindings(slice::from_ref(&binding));
            pass.set_layout = raw.create_descriptor_set_layout(&set_layout, None)?;
            let numbers = vk::PushConstantRange::default()
                .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
                .size(size_of::<[f32; 3]>() as u32);
            let layout = vk::PipelineLayoutCreateInfo::default()
                .set_layouts(slice::from_ref(&pass.set_layout))
                .push_constant_ranges(slice::from_ref(&numbers));
            pass.layout = raw.create_pipeline_layout(&layout, None)?;

            for (index, shader) in [LUMA, CHROMA].into_iter().enumerate() {
                pass.render_passes[index] = pass.render_pass(raw_format(targets[index])?)?;
                pass.pipelines[index] = pass.pipeline(pass.render_passes[index], shader)?;
            }
            Ok(Arc::new(pass))
        }
    }

    pub(crate) fn fits(&self, device: &wgpu::Device, source: SourceFormat, targets: [wgpu::TextureFormat; 2]) -> bool {
        self._owner == *device && self.source == source && self.targets == targets
    }

    unsafe fn render_pass(&self, format: vk::Format) -> Result<vk::RenderPass> {
        let attachment = vk::AttachmentDescription::default()
            .format(format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::DONT_CARE)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            // Where wgpu leaves a texture that was drawn into, and where it takes it from.
            .initial_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
        let reference =
            vk::AttachmentReference::default().attachment(0).layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
        let subpass = vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(slice::from_ref(&reference));
        let write = vk::AccessFlags::COLOR_ATTACHMENT_WRITE;
        let stage = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT;
        let after_wgpu = vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(stage)
            .dst_stage_mask(stage)
            .src_access_mask(write)
            .dst_access_mask(write);
        let info = vk::RenderPassCreateInfo::default()
            .attachments(slice::from_ref(&attachment))
            .subpasses(slice::from_ref(&subpass))
            .dependencies(slice::from_ref(&after_wgpu));
        // SAFETY: the description is complete, and the caller destroys the result.
        Ok(unsafe { self.device.create_render_pass(&info, None) }?)
    }

    unsafe fn pipeline(&self, render_pass: vk::RenderPass, fragment: &[u8]) -> Result<vk::Pipeline> {
        let module = |code: &[u8]| -> Result<vk::ShaderModule> {
            let code = ash::util::read_spv(&mut Cursor::new(code))?;
            let info = vk::ShaderModuleCreateInfo::default().code(&code);
            // SAFETY: the code was checked when it was compiled.
            Ok(unsafe { self.device.create_shader_module(&info, None) }?)
        };
        let vertex = module(VERTEX)?;
        // SAFETY: the modules are only needed until the pipeline is there, and everything else is complete.
        unsafe {
            let fragment = module(fragment).inspect_err(|_| self.device.destroy_shader_module(vertex, None))?;
            let stage =
                |stage, module| vk::PipelineShaderStageCreateInfo::default().stage(stage).module(module).name(c"main");
            let stages = [stage(vk::ShaderStageFlags::VERTEX, vertex), stage(vk::ShaderStageFlags::FRAGMENT, fragment)];
            let no_vertices = vk::PipelineVertexInputStateCreateInfo::default();
            let triangles =
                vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
            let viewport = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
            let faces = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                .cull_mode(vk::CullModeFlags::NONE)
                .line_width(1.0);
            let samples =
                vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
            let all = vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA);
            let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(slice::from_ref(&all));
            let changing = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let changing = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&changing);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages)
                .vertex_input_state(&no_vertices)
                .input_assembly_state(&triangles)
                .viewport_state(&viewport)
                .rasterization_state(&faces)
                .multisample_state(&samples)
                .color_blend_state(&blend)
                .dynamic_state(&changing)
                .layout(self.layout)
                .render_pass(render_pass);
            let made = self.device.create_graphics_pipelines(vk::PipelineCache::null(), slice::from_ref(&info), None);
            self.device.destroy_shader_module(vertex, None);
            self.device.destroy_shader_module(fragment, None);
            let pipelines = made.map_err(|(_, error)| error)?;
            pipelines.first().copied().context("no pipeline")
        }
    }

    /// Copies the picture on the queue. `scale` is what each sample is multiplied by. The targets need the usage
    /// `RENDER_ATTACHMENT`, and the second one is half as large.
    pub(crate) fn copy(
        self: &Arc<Self>,
        queue: &wgpu::Queue,
        source: Source,
        targets: &[wgpu::Texture; 2],
        scale: f32,
    ) -> Result<()> {
        ensure!(source.format == self.source, "the picture has another format");
        // Tells wgpu that the textures have something in them, and brings them into the layout for drawing.
        let mut first = self._owner.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        for target in targets {
            let view = target.create_view(&wgpu::TextureViewDescriptor::default());
            first.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("video_target"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        }
        let copy = Copy::new(self.clone(), source, targets)?;
        // wgpu doesn't look at what this one does, so it can't share it with commands of its own.
        let mut second = self._owner.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        // SAFETY: the commands only use what `copy` keeps until the graphics card is done with them.
        unsafe {
            second.as_hal_mut::<Vulkan, _, _>(|encoder| -> Result<()> {
                let encoder = encoder.context("the window isn't drawn with Vulkan")?;
                copy.record(encoder.raw_handle(), scale);
                Ok(())
            })?;
        }
        queue.submit([first.finish(), second.finish()]);
        queue.on_submitted_work_done(move || drop(copy));
        Ok(())
    }
}

impl Copy {
    fn new(pass: Arc<YcbcrPass>, source: Source, targets: &[wgpu::Texture; 2]) -> Result<Self> {
        let mut copy = Self {
            source_view: vk::ImageView::null(),
            pool: vk::DescriptorPool::null(),
            views: [vk::ImageView::null(); 2],
            framebuffers: [vk::Framebuffer::null(); 2],
            _targets: targets.clone(),
            pass,
            source,
        };
        let device = copy.pass.device.clone();
        // SAFETY: all of it belongs to this device, and is destroyed in `drop`, as above.
        unsafe {
            let mut conversion = vk::SamplerYcbcrConversionInfo::default().conversion(copy.pass.conversion);
            let view = vk::ImageViewCreateInfo::default()
                .image(copy.source.image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(copy.source.format.format)
                .subresource_range(color_range())
                .push_next(&mut conversion);
            copy.source_view = device.create_image_view(&view, None)?;
            let size = vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(DESCRIPTORS);
            let pool = vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(slice::from_ref(&size));
            copy.pool = device.create_descriptor_pool(&pool, None)?;
            for (index, target) in targets.iter().enumerate() {
                let image = target.as_hal::<Vulkan>().context("the texture isn't Vulkan's")?.raw_handle();
                let format = raw_format(target.format())?;
                let view = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format)
                    .subresource_range(color_range());
                copy.views[index] = device.create_image_view(&view, None)?;
                let framebuffer = vk::FramebufferCreateInfo::default()
                    .render_pass(copy.pass.render_passes[index])
                    .attachments(slice::from_ref(&copy.views[index]))
                    .width(target.width())
                    .height(target.height())
                    .layers(1);
                copy.framebuffers[index] = device.create_framebuffer(&framebuffer, None)?;
            }
        }
        Ok(copy)
    }

    unsafe fn record(&self, commands: vk::CommandBuffer, scale: f32) {
        let Self { pass, source, .. } = self;
        let device = &pass.device;
        // SAFETY: the buffer is being recorded, and everything here is alive.
        unsafe {
            let layouts = [pass.set_layout];
            let sets = vk::DescriptorSetAllocateInfo::default().descriptor_pool(self.pool).set_layouts(&layouts);
            let set = match device.allocate_descriptor_sets(&sets) {
                Ok(sets) if !sets.is_empty() => sets[0],
                Ok(_) => return,
                Err(error) => {
                    log::error!("a video has no descriptor: {error}");
                    return;
                }
            };
            let image = vk::DescriptorImageInfo::default()
                .image_view(self.source_view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
            let write = vk::WriteDescriptorSet::default()
                .dst_set(set)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(slice::from_ref(&image));
            device.update_descriptor_sets(slice::from_ref(&write), &[]);

            let barrier = vk::ImageMemoryBarrier::default().image(source.image).subresource_range(color_range());
            let taken = barrier
                .old_layout(source.layout)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_queue_family_index(source.owner)
                .dst_queue_family_index(pass.queue_family)
                .dst_access_mask(vk::AccessFlags::SHADER_READ);
            device.cmd_pipeline_barrier(
                commands,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                slice::from_ref(&taken),
            );
            let numbers = [source.used[0], source.used[1], scale];
            let numbers = slice::from_raw_parts(numbers.as_ptr().cast::<u8>(), size_of_val(&numbers));
            for (index, target) in self._targets.iter().enumerate() {
                let area =
                    vk::Rect2D::default().extent(vk::Extent2D { width: target.width(), height: target.height() });
                let begin = vk::RenderPassBeginInfo::default()
                    .render_pass(pass.render_passes[index])
                    .framebuffer(self.framebuffers[index])
                    .render_area(area);
                device.cmd_begin_render_pass(commands, &begin, vk::SubpassContents::INLINE);
                device.cmd_bind_pipeline(commands, vk::PipelineBindPoint::GRAPHICS, pass.pipelines[index]);
                let viewport = vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: target.width() as f32,
                    height: target.height() as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                };
                device.cmd_set_viewport(commands, 0, slice::from_ref(&viewport));
                device.cmd_set_scissor(commands, 0, slice::from_ref(&area));
                device.cmd_bind_descriptor_sets(
                    commands,
                    vk::PipelineBindPoint::GRAPHICS,
                    pass.layout,
                    0,
                    slice::from_ref(&set),
                    &[],
                );
                let stages = vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT;
                device.cmd_push_constants(commands, pass.layout, stages, 0, numbers);
                device.cmd_draw(commands, 3, 1, 0, 0);
                device.cmd_end_render_pass(commands);
            }
            let given_back = barrier
                .old_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .new_layout(vk::ImageLayout::GENERAL)
                .src_queue_family_index(pass.queue_family)
                .dst_queue_family_index(source.owner);
            device.cmd_pipeline_barrier(
                commands,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                slice::from_ref(&given_back),
            );
        }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let device = &self.pass.device;
        // SAFETY: the graphics card is done with all of it, or never got it. Nothing happens for what is null.
        unsafe {
            for index in 0..2 {
                device.destroy_framebuffer(self.framebuffers[index], None);
                device.destroy_image_view(self.views[index], None);
            }
            device.destroy_descriptor_pool(self.pool, None);
            device.destroy_image_view(self.source_view, None);
            device.destroy_image(self.source.image, None);
            device.free_memory(self.source.memory, None);
        }
    }
}

impl Drop for YcbcrPass {
    fn drop(&mut self) {
        let device = &self.device;
        // SAFETY: each copy keeps the pass, so the graphics card is done with it.
        unsafe {
            for index in 0..2 {
                device.destroy_pipeline(self.pipelines[index], None);
                device.destroy_render_pass(self.render_passes[index], None);
            }
            device.destroy_pipeline_layout(self.layout, None);
            device.destroy_descriptor_set_layout(self.set_layout, None);
            device.destroy_sampler(self.sampler, None);
            device.destroy_sampler_ycbcr_conversion(self.conversion, None);
        }
    }
}

/// Turns on the Vulkan feature that this needs. wgpu 31 leaves it out, but Vulkan refuses to hear about it twice.
pub(crate) fn allow_conversion<'a>(
    info: vk::DeviceCreateInfo<'a>,
    allowed: &'a mut vk::PhysicalDeviceSamplerYcbcrConversionFeatures<'_>,
) -> vk::DeviceCreateInfo<'a> {
    let mut next = info.p_next.cast_mut();
    while !next.is_null() {
        // SAFETY: every struct in the chain starts with its type and the next one, and they all belong to the caller,
        // who doesn't look at them in the meantime.
        unsafe {
            let base = next.cast::<vk::BaseOutStructure<'_>>();
            if (*base).s_type == vk::StructureType::PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES {
                (*next.cast::<vk::PhysicalDeviceSamplerYcbcrConversionFeatures<'_>>()).sampler_ycbcr_conversion =
                    vk::TRUE;
                return info;
            }
            next = (*base).p_next.cast::<c_void>();
        }
    }
    info.push_next(allowed)
}
