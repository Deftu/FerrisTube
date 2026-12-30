// Written for FerrisTube. See PATCHES.md.
use anyhow::{Context as _, Result, bail, ensure};
use ash::{android::external_memory_android_hardware_buffer as hardware_buffer, ext::queue_family_foreign, vk};
use std::{any::Any, ffi::CStr, ffi::c_void, ptr::NonNull, sync::Arc};
use wgpu::hal::api::Vulkan;

use super::ycbcr_pass::{Source, SourceFormat, allow_conversion};
use crate::wgpu_video::PlaneFormat;

const EXTENSIONS: [&CStr; 2] = [hardware_buffer::NAME, queue_family_foreign::NAME];

/// The first fields of `AHardwareBuffer_Desc`, and room for the rest.
#[repr(C)]
#[derive(Default)]
struct Description {
    width: u32,
    height: u32,
    layers: u32,
    format: u32,
    usage: u64,
    stride: u32,
    reserved: u32,
    more_reserved: u64,
}

#[link(name = "nativewindow")]
unsafe extern "C" {
    fn AHardwareBuffer_describe(buffer: *const c_void, description: *mut Description);
}

/// Opens the device with what importing needs, or nothing if the phone can't do that.
pub(crate) fn open_device(
    adapter: &wgpu::Adapter,
    description: &wgpu::DeviceDescriptor<'_>,
) -> Option<(wgpu::Device, wgpu::Queue)> {
    // SAFETY: the raw device is made from this adapter, with everything that wgpu itself asks for and a little more, and
    // wgpu takes it over.
    unsafe {
        let hal = adapter.as_hal::<Vulkan>()?;
        let capabilities = hal.physical_device_capabilities();
        let features = description.required_features;
        let mut extensions = hal.required_device_extensions(features);
        let has_all = EXTENSIONS.iter().all(|extension| capabilities.supports_extension(extension));
        let is_new_enough = capabilities.properties().api_version >= vk::API_VERSION_1_1;
        if !has_all || !is_new_enough {
            log::warn!("this phone's Vulkan can't take pictures from decoders");
            return None;
        }
        extensions.extend(EXTENSIONS);

        let instance = hal.shared_instance().raw_instance();
        let mut conversion = vk::PhysicalDeviceSamplerYcbcrConversionFeatures::default();
        let mut known = vk::PhysicalDeviceFeatures2::default().push_next(&mut conversion);
        instance.get_physical_device_features2(hal.raw_physical_device(), &mut known);
        if conversion.sampler_ycbcr_conversion == vk::FALSE {
            log::warn!("this phone's Vulkan can't read the colors of videos");
            return None;
        }

        // The same as wgpu's own `open`.
        const FAMILY: u32 = 0;
        let queue = [vk::DeviceQueueCreateInfo::default().queue_family_index(FAMILY).queue_priorities(&[1.0])];
        let names: Vec<_> = extensions.iter().map(|extension| extension.as_ptr()).collect();
        let info = vk::DeviceCreateInfo::default().queue_create_infos(&queue).enabled_extension_names(&names);
        let mut enabled = hal.physical_device_features(&extensions, features);
        let mut allowed = vk::PhysicalDeviceSamplerYcbcrConversionFeatures::default().sampler_ycbcr_conversion(true);
        let info = allow_conversion(enabled.add_to_device_create(info), &mut allowed);
        let raw = instance
            .create_device(hal.raw_physical_device(), &info, None)
            .inspect_err(|error| log::warn!("no device that takes pictures from decoders: {error}"))
            .ok()?;
        let opened = hal
            .device_from_raw(
                raw,
                None,
                &extensions,
                features,
                &description.required_limits,
                &description.memory_hints,
                FAMILY,
                0,
            )
            .inspect_err(|error| log::warn!("wgpu didn't take the device: {error}"))
            .ok()?;
        drop(hal);
        adapter
            .create_device_from_hal(opened, description)
            .inspect_err(|error| log::warn!("wgpu didn't take the device: {error}"))
            .ok()
    }
}

/// Makes images from the buffers that decoders write into.
pub(crate) struct Importer {
    owner: wgpu::Device,
    device: ash::Device,
    buffers: hardware_buffer::Device,
}

impl Importer {
    pub(crate) fn new(device: &wgpu::Device) -> Result<Self> {
        // SAFETY: the raw device is only used while `owner` keeps it.
        unsafe {
            let hal = device.as_hal::<Vulkan>().context("the window isn't drawn with Vulkan")?;
            ensure!(
                hal.enabled_device_extensions().contains(&hardware_buffer::NAME),
                "the graphics driver can't take pictures from decoders"
            );
            let raw = hal.raw_device().clone();
            let buffers = hardware_buffer::Device::new(hal.shared_instance().raw_instance(), &raw);
            Ok(Self { owner: device.clone(), device: raw, buffers })
        }
    }

    pub(crate) fn fits(&self, device: &wgpu::Device) -> bool {
        self.owner == *device
    }

    /// `keepalive` keeps the buffer.
    pub(crate) fn import(
        &self,
        buffer: NonNull<c_void>,
        video: PlaneFormat,
        keepalive: &Arc<dyn Any + Send + Sync>,
    ) -> Result<Source> {
        let mut size = Description::default();
        let mut format = vk::AndroidHardwareBufferFormatPropertiesANDROID::default();
        let mut properties = vk::AndroidHardwareBufferPropertiesANDROID::default().push_next(&mut format);
        // SAFETY: the buffer is alive, and both descriptions outlive the calls.
        unsafe {
            AHardwareBuffer_describe(buffer.as_ptr(), &mut size);
            self.buffers
                .get_android_hardware_buffer_properties(buffer.as_ptr().cast(), &mut properties)
                .context("asking about the decoder's buffer")?;
        }
        let (bytes, memory_types) = (properties.allocation_size, properties.memory_type_bits);
        ensure!(size.width >= video.width && size.height >= video.height, "the decoder's buffer is too small");
        let midpoint = vk::FormatFeatureFlags::MIDPOINT_CHROMA_SAMPLES;
        let components = format.sampler_ycbcr_conversion_components;
        let source_format = SourceFormat {
            // Vulkan only takes one of the two.
            format: if format.external_format == 0 { format.format } else { vk::Format::UNDEFINED },
            external: format.external_format,
            components: [components.r, components.g, components.b, components.a],
            is_midpoint: format.format_features.contains(midpoint),
        };
        if source_format.external == 0 && source_format.format == vk::Format::UNDEFINED {
            bail!("the driver doesn't know the decoder's format");
        }

        let mut external = vk::ExternalFormatANDROID::default().external_format(source_format.external);
        let mut outside = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::ANDROID_HARDWARE_BUFFER_ANDROID);
        let image = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(source_format.format)
            .extent(vk::Extent3D { width: size.width, height: size.height, depth: 1 })
            .mip_levels(1)
            .array_layers(size.layers.max(1))
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .push_next(&mut external)
            .push_next(&mut outside);
        // SAFETY: the image and its memory go to the source, or are destroyed here if a step fails.
        unsafe {
            let image = self.device.create_image(&image, None).context("an image for the decoder's buffer")?;
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
            let mut import = vk::ImportAndroidHardwareBufferInfoANDROID::default().buffer(buffer.as_ptr().cast());
            let allocation = vk::MemoryAllocateInfo::default()
                .allocation_size(bytes)
                .memory_type_index(memory_types.trailing_zeros())
                .push_next(&mut import)
                .push_next(&mut dedicated);
            let memory = match self.device.allocate_memory(&allocation, None) {
                Ok(memory) => memory,
                Err(error) => {
                    self.device.destroy_image(image, None);
                    return Err(error).context("taking the decoder's buffer");
                }
            };
            if let Err(error) = self.device.bind_image_memory(image, memory, 0) {
                self.device.destroy_image(image, None);
                self.device.free_memory(memory, None);
                return Err(error).context("using the decoder's buffer");
            }
            Ok(Source {
                image,
                memory,
                format: source_format,
                used: [video.width as f32 / size.width as f32, video.height as f32 / size.height as f32],
                owner: vk::QUEUE_FAMILY_FOREIGN_EXT,
                // The decoder's picture is kept anyway, as Android's own renderer does it.
                layout: vk::ImageLayout::UNDEFINED,
                keepalive: keepalive.clone(),
            })
        }
    }
}
