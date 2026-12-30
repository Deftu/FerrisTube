// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::env::{current_exe, var_os};
use std::ffi::OsString;
use std::fs::{canonicalize, read_dir};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use anyhow::Result;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify,
    SHGetKnownFolderPath, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface, PCWSTR};

const PINNED: &str = r"Microsoft\Internet Explorer\Quick Launch\User Pinned";
const DEPTH: usize = 2;
const LONGEST_PATH: usize = 1024;

struct Com;

impl Com {
    fn start() -> Result<Self> {
        // SAFETY: paired with the call in `drop`, on the same thread because `Com` never leaves it.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: `start` succeeded, and every object made since is gone.
        unsafe { CoUninitialize() };
    }
}

// Blocks. Gives the user's own shortcuts to this program the icon with this number inside it. Pinned to the
// taskbar, a shortcut's icon is shown in place of the window's.
pub fn set_shortcut_icons(icon: u16) -> Result<()> {
    let program = current_exe()?;
    let _com = Com::start()?;
    let mut shortcuts = Vec::new();
    for folder in [&FOLDERID_Programs, &FOLDERID_Desktop].into_iter().filter_map(known_folder) {
        collect(&folder, DEPTH, &mut shortcuts);
    }
    if let Some(folder) = var_os("APPDATA") {
        collect(&Path::new(&folder).join(PINNED), DEPTH, &mut shortcuts);
    }
    for shortcut in shortcuts {
        if let Err(error) = set_icon(&shortcut, &program, icon) {
            log::warn!("a shortcut kept its icon: {error:#}");
        }
    }
    Ok(())
}

fn set_icon(shortcut: &Path, program: &Path, icon: u16) -> Result<()> {
    let name = HSTRING::from(shortcut.as_os_str());
    let mut buffer = [0; LONGEST_PATH];
    // Windows takes the number of a resource as a negative one.
    let wanted = -i32::from(icon);
    // SAFETY: COM runs on this thread, and the strings and the buffer outlive the calls that use them.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        file.Load(&name, STGM_READ)?;
        link.GetPath(&mut buffer, null_mut(), 0)?;
        if !is_same(&path(&buffer), program) {
            return Ok(());
        }
        let mut current = 0;
        link.GetIconLocation(&mut buffer, &mut current)?;
        if current == wanted && is_same(&path(&buffer), program) {
            return Ok(());
        }
        link.SetIconLocation(&HSTRING::from(program.as_os_str()), wanted)?;
        file.Save(PCWSTR::null(), true)?;
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(name.as_ptr().cast()), None);
    }
    Ok(())
}

fn collect(folder: &Path, depth: usize, shortcuts: &mut Vec<PathBuf>) {
    let Ok(entries) = read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("lnk")) {
            shortcuts.push(path);
        } else if depth > 1 && path.is_dir() {
            collect(&path, depth - 1, shortcuts);
        }
    }
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: the string is copied before it is freed, once.
    unsafe {
        let name = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = OsString::from_wide(name.as_wide()).into();
        CoTaskMemFree(Some(name.0.cast()));
        Some(path)
    }
}

fn path(buffer: &[u16]) -> PathBuf {
    let end = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
    OsString::from_wide(&buffer[..end]).into()
}

fn is_same(path: &Path, program: &Path) -> bool {
    path == program || canonicalize(path).is_ok_and(|path| canonicalize(program).is_ok_and(|program| path == program))
}
