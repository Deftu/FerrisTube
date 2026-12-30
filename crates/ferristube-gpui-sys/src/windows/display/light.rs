use anyhow::Result;
use gpui::DisplayLight;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::core::Interface;

// In nits, for displays that don't say.
const USUAL_WHITE: f32 = 200.0;
const USUAL_PEAK: f32 = 1000.0;
// What 1000 stands for in Windows' setting.
const WHITE_UNIT: f32 = 80.0;

// Of the displays in HDR mode.
pub fn lights() -> Result<Vec<(HMONITOR, DisplayLight)>> {
    let mut lights = Vec::new();
    // SAFETY: every interface is owned by a local. A factory only knows the displays from when it was made.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for adapter in (0..).map_while(|index| factory.EnumAdapters1(index).ok()) {
            for output in (0..).map_while(|index| adapter.EnumOutputs(index).ok()) {
                // Windows didn't have HDR before this interface.
                let Ok(output) = output.cast::<IDXGIOutput6>() else { continue };
                let desc = output.GetDesc1()?;
                if desc.ColorSpace != DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 {
                    continue;
                }
                let white = white(&desc.DeviceName).unwrap_or(USUAL_WHITE);
                let peak = if desc.MaxLuminance > 0.0 { desc.MaxLuminance } else { USUAL_PEAK };
                lights.push((desc.Monitor, DisplayLight { white, peak: peak.max(white) }));
            }
        }
    }
    Ok(lights)
}

// How bright SDR is on the display with this name, as it's set in Windows.
fn white(display: &[u16; 32]) -> Option<f32> {
    let (mut path_count, mut mode_count) = (0, 0);
    // SAFETY: both numbers outlive the calls, and say how many entries the lists have room for.
    let paths = unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count).ok().ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        let (paths_to, modes_to) = (paths.as_mut_ptr(), modes.as_mut_ptr());
        QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut path_count, paths_to, &mut mode_count, modes_to, None)
            .ok()
            .ok()?;
        paths.truncate(path_count as usize);
        paths
    };
    paths.iter().find_map(|path| {
        let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        let (adapter, id) = (path.sourceInfo.adapterId, path.sourceInfo.id);
        name.header =
            header::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, adapter, id);
        // SAFETY: the header says what the answer is and how large it can be.
        let answer = unsafe { DisplayConfigGetDeviceInfo(&mut name.header) };
        if answer != 0 || name.viewGdiDeviceName != *display {
            return None;
        }
        let mut level = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
        let (adapter, id) = (path.targetInfo.adapterId, path.targetInfo.id);
        level.header =
            header::<DISPLAYCONFIG_SDR_WHITE_LEVEL>(DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, adapter, id);
        // SAFETY: as above.
        let answer = unsafe { DisplayConfigGetDeviceInfo(&mut level.header) };
        (answer == 0 && level.SDRWhiteLevel > 0).then_some(level.SDRWhiteLevel as f32 / 1000.0 * WHITE_UNIT)
    })
}

fn header<T>(kind: DISPLAYCONFIG_DEVICE_INFO_TYPE, adapter: LUID, id: u32) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: kind, size: size_of::<T>() as u32, adapterId: adapter, id }
}
