// Written for FerrisTube. See PATCHES.md.
use crate::wgpu_video::PlaneFormat;
use anyhow::{Context as _, Result, bail, ensure};
use ash::{ext, vk};
use gpui::{VideoBuffer, VideoBuffers};
use wgpu::hal::{self, MemoryFlags, api::Vulkan};

const fn fourcc(code: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*code)
}

/// Takes pictures of a hardware decoder without copying them.
#[derive(Default)]
pub(crate) struct DmaBufs {
    // What the driver says about a layout: how large a picture with it can be.
    known: Vec<(vk::Format, u64, Option<vk::Extent3D>)>,
    adapter: Option<i64>,
}

impl DmaBufs {
    /// The graphics card's place on the PCI bus as a number, so that a decoder can use the same one:
    /// the function in the lowest 3 bits, then 5 for the device and 8 for the bus. 0 if it has none.
    pub(crate) fn adapter(&mut self, device: &wgpu::Device) -> i64 {
        *self
            .adapter
            .get_or_insert_with(|| place_number(&device.adapter_info().device_pci_bus_id).unwrap_or(0))
    }

    /// Luma and chroma.
    pub(crate) fn textures(
        &mut self,
        device: &wgpu::Device,
        picture: &dyn VideoBuffers,
        format: PlaneFormat,
    ) -> Result<[wgpu::Texture; 2]> {
        let [one, two] = format.samples();
        let PlaneFormat { width, height, ten_bit } = format;
        let luma = picture.plane(0).context("no luma")?;
        let chroma = picture.plane(1).context("no chroma")?;
        // The same pairs have two names, depending on the driver.
        let (known_luma, known_chroma) = if ten_bit {
            (fourcc(b"R16 "), [fourcc(b"GR32"), fourcc(b"RG32")])
        } else {
            (fourcc(b"R8  "), [fourcc(b"GR88"), fourcc(b"RG88")])
        };
        ensure!(
            luma.format == known_luma && known_chroma.contains(&chroma.format),
            "unknown samples: {:#x} and {:#x}",
            luma.format,
            chroma.format
        );
        Ok([
            self.texture(device, "video_luma", &luma, one, (width, height))?,
            self.texture(device, "video_chroma", &chroma, two, (width / 2, height / 2))?,
        ])
    }

    fn texture(
        &mut self,
        device: &wgpu::Device,
        label: &str,
        plane: &VideoBuffer,
        format: wgpu::TextureFormat,
        (width, height): (u32, u32),
    ) -> Result<wgpu::Texture> {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = {
            // SAFETY: the device isn't destroyed through it.
            let vulkan = unsafe { device.as_hal::<Vulkan>() }.context("the window isn't drawn with Vulkan")?;
            let largest = self
                .largest(&vulkan, vulkan_format(format)?, plane.modifier)
                .with_context(|| format!("the driver can't read the layout {:#x}", plane.modifier))?;
            ensure!(
                width <= largest.width && height <= largest.height,
                "{width}x{height} is too large for the layout {:#x}",
                plane.modifier
            );
            let file = plane.file.try_clone_to_owned().context("sharing a buffer")?;
            let description = hal::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUses::RESOURCE,
                memory_flags: MemoryFlags::empty(),
                texture_binding_view_dimension: None,
                view_formats: Vec::new(),
            };
            // SAFETY: the driver was asked about this format and layout above, and the decoder describes
            // its own buffer. The file is a copy that is given away.
            unsafe {
                vulkan.texture_from_dmabuf_fd(file, &description, plane.modifier, plane.pitch, plane.offset)
            }
            .context("the driver doesn't take the buffer")?
        };
        let description = wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        };
        // SAFETY: it was just made on this device with the same description. The decoder is done with the
        // picture, so there is something in it. Vulkan hasn't seen the image yet, which is what the
        // state says. Layouts without compression, which are all that one plane can have, keep what is
        // in them on their way out of it.
        Ok(unsafe {
            device.create_texture_from_hal::<Vulkan>(
                texture,
                &description,
                wgpu::TextureUses::UNINITIALIZED,
                true,
            )
        })
    }

    fn largest(
        &mut self,
        device: &hal::vulkan::Device,
        format: vk::Format,
        modifier: u64,
    ) -> Option<vk::Extent3D> {
        let same = |known: &&(vk::Format, u64, _)| (known.0, known.1) == (format, modifier);
        if let Some(&(.., largest)) = self.known.iter().find(same) {
            return largest;
        }
        let largest = ask(device, format, modifier);
        self.known.push((format, modifier, largest));
        largest
    }
}

fn vulkan_format(format: wgpu::TextureFormat) -> Result<vk::Format> {
    Ok(match format {
        wgpu::TextureFormat::R8Unorm => vk::Format::R8_UNORM,
        wgpu::TextureFormat::Rg8Unorm => vk::Format::R8G8_UNORM,
        wgpu::TextureFormat::R16Unorm => vk::Format::R16_UNORM,
        wgpu::TextureFormat::Rg16Unorm => vk::Format::R16G16_UNORM,
        other => bail!("{other:?} isn't a plane of a video"),
    })
}

// Whether shaders can read images with this layout that come from another program, and how large they
// can be.
fn ask(device: &hal::vulkan::Device, format: vk::Format, modifier: u64) -> Option<vk::Extent3D> {
    let shared = device.shared_instance();
    let extensions = device.enabled_device_extensions();
    let needed = [ext::external_memory_dma_buf::NAME, ext::image_drm_format_modifier::NAME];
    if shared.instance_api_version() < vk::API_VERSION_1_1 || !needed.iter().all(|name| extensions.contains(name)) {
        return None;
    }
    let (instance, card) = (shared.raw_instance(), device.raw_physical_device());

    let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
    let mut properties = vk::FormatProperties2::default().push_next(&mut list);
    // SAFETY: the card belongs to the instance, and without a place for them only their number is given.
    unsafe { instance.get_physical_device_format_properties2(card, format, &mut properties) };
    let mut layouts =
        vec![vk::DrmFormatModifierPropertiesEXT::default(); list.drm_format_modifier_count as usize];
    let mut list = vk::DrmFormatModifierPropertiesListEXT::default().drm_format_modifier_properties(&mut layouts);
    let mut properties = vk::FormatProperties2::default().push_next(&mut list);
    // SAFETY: as above, with room for as many as there are.
    unsafe { instance.get_physical_device_format_properties2(card, format, &mut properties) };
    let layout = layouts.iter().find(|layout| layout.drm_format_modifier == modifier)?;
    let sampled = vk::FormatFeatureFlags::SAMPLED_IMAGE | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR;
    // More planes hold how the picture is compressed, which can't be passed on.
    if layout.drm_format_modifier_plane_count != 1 || !layout.drm_format_modifier_tiling_features.contains(sampled) {
        return None;
    }

    let mut layout = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
        .drm_format_modifier(modifier)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);
    let mut from = vk::PhysicalDeviceExternalImageFormatInfo::default()
        .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
    let image = vk::PhysicalDeviceImageFormatInfo2::default()
        .format(format)
        .ty(vk::ImageType::TYPE_2D)
        .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
        .usage(vk::ImageUsageFlags::SAMPLED)
        .push_next(&mut layout)
        .push_next(&mut from);
    let mut sharing = vk::ExternalImageFormatProperties::default();
    let mut properties = vk::ImageFormatProperties2::default().push_next(&mut sharing);
    // SAFETY: the card belongs to the instance, which knows both extensions' structures.
    unsafe { instance.get_physical_device_image_format_properties2(card, &image, &mut properties) }.ok()?;
    let largest = properties.image_format_properties.max_extent;
    let features = sharing.external_memory_properties.external_memory_features;
    features.contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE).then_some(largest)
}

// From "0000:01:00.0".
fn place_number(place: &str) -> Option<i64> {
    let (domain, rest) = place.split_once(':')?;
    let (bus, rest) = rest.split_once(':')?;
    let (device, function) = rest.split_once('.')?;
    let number = |text| i64::from_str_radix(text, 16).ok();
    Some(number(domain)? << 16 | number(bus)? << 8 | number(device)? << 3 | number(function)?)
}
