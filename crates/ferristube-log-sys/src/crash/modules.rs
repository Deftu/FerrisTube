#[cfg(target_vendor = "apple")]
pub use self::apple::{follow, place};
#[cfg(target_os = "linux")]
pub use self::linux::{follow, place};

// The system's list of what is in memory, which needs no lock of the loader.
#[cfg(target_os = "linux")]
mod linux {
    use std::fmt::Write;
    use std::str::from_utf8;

    use crate::line::Line;

    const PART: usize = 512;

    pub fn follow() {}

    // For a signal handler: no memory, no locks.
    pub fn place(line: &mut Line, address: usize) {
        let mut name = Line::new();
        let _ = match find(address, &mut name) {
            Some(offset) => write!(line, "{}+{offset:#x}", from_utf8(name.bytes()).unwrap_or("?")),
            None => write!(line, "{address:#x}"),
        };
    }

    fn find(address: usize, name: &mut Line) -> Option<usize> {
        // SAFETY: a name that ends with a zero, and the file is closed below.
        let file = unsafe { libc::open(c"/proc/self/maps".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC) };
        if file < 0 {
            return None;
        }
        let mut maps = Maps { address, entry: [0; PART], len: 0, path: [0; PART], path_len: 0, base: 0 };
        let mut part = [0_u8; PART];
        let found = 'read: loop {
            // SAFETY: it writes at most as much as fits.
            let count = unsafe { libc::read(file, part.as_mut_ptr().cast(), PART) };
            let Some(part) = usize::try_from(count).ok().filter(|count| *count > 0).and_then(|count| part.get(..count))
            else {
                break None;
            };
            for &byte in part {
                if byte != b'\n' {
                    maps.push(byte);
                } else if let Some(offset) = maps.end() {
                    break 'read Some(offset);
                }
            }
        };
        // SAFETY: it was opened above.
        unsafe { libc::close(file) };
        let path = maps.path.get(..maps.path_len)?;
        let file = path.rsplit(|byte| *byte == b'/').next()?;
        let _ = name.write_str(from_utf8(file).unwrap_or("?"));
        found
    }

    struct Maps {
        address: usize,
        entry: [u8; PART],
        len: usize,
        // The library of the last entries, and where the first of those begins.
        path: [u8; PART],
        path_len: usize,
        base: usize,
    }

    impl Maps {
        fn push(&mut self, byte: u8) {
            if let Some(place) = self.entry.get_mut(self.len) {
                *place = byte;
                self.len += 1;
            }
        }

        // With the offset if the address is in this one.
        fn end(&mut self) -> Option<usize> {
            let entry = &self.entry[..self.len];
            self.len = 0;
            let text = from_utf8(entry).ok()?;
            let (range, rest) = text.split_once(' ')?;
            let (from, to) = range.split_once('-')?;
            let (from, to) = (usize::from_str_radix(from, 16).ok()?, usize::from_str_radix(to, 16).ok()?);
            let path = rest.find('/').and_then(|start| rest.get(start..)).unwrap_or_default().as_bytes();
            if path != &self.path[..self.path_len] {
                self.path[..path.len()].copy_from_slice(path);
                (self.path_len, self.base) = (path.len(), from);
            }
            (from..to).contains(&self.address).then(|| self.address - self.base)
        }
    }
}

// The loader tells about each library once, so that nobody has to ask it after a crash.
#[cfg(target_vendor = "apple")]
mod apple {
    use std::ffi::{CStr, c_char, c_void};
    use std::fmt::Write;
    use std::mem::MaybeUninit;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

    use crate::line::Line;

    // macOS has several hundred libraries in each program with a window.
    const MOST: usize = 2048;

    static BASES: [AtomicUsize; MOST] = [const { AtomicUsize::new(0) }; MOST];
    static NAMES: [AtomicPtr<c_char>; MOST] = [const { AtomicPtr::new(null_mut()) }; MOST];
    static COUNT: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" {
        fn _dyld_register_func_for_add_image(added: extern "C" fn(*const c_void, isize));
    }

    pub fn follow() {
        // SAFETY: the function has the right signature and never goes away.
        unsafe { _dyld_register_func_for_add_image(added) };
    }

    extern "C" fn added(header: *const c_void, _: isize) {
        let mut about = MaybeUninit::<libc::Dl_info>::zeroed();
        // SAFETY: it writes into `about`, whose fields can all be zero.
        let about = unsafe {
            if libc::dladdr(header, about.as_mut_ptr()) == 0 {
                return;
            }
            about.assume_init()
        };
        let index = COUNT.fetch_add(1, Ordering::AcqRel);
        if let (Some(base), Some(name)) = (BASES.get(index), NAMES.get(index)) {
            name.store(about.dli_fname.cast_mut(), Ordering::Release);
            base.store(header as usize, Ordering::Release);
        }
    }

    // For a signal handler: no memory, no locks. Libraries lie beside each other, so it's the closest one before the address.
    pub fn place(line: &mut Line, address: usize) {
        let bases = BASES.iter().take(COUNT.load(Ordering::Acquire)).map(|base| base.load(Ordering::Acquire));
        let closest =
            bases.zip(&NAMES).filter(|(base, _)| *base != 0 && *base <= address).max_by_key(|(base, _)| *base);
        let Some((base, name)) = closest.map(|(base, name)| (base, name.load(Ordering::Acquire))) else {
            let _ = write!(line, "{address:#x}");
            return;
        };
        // SAFETY: a name from the loader, which stays as long as the library does.
        let path = if name.is_null() { c"?" } else { unsafe { CStr::from_ptr(name) } };
        let path = path.to_str().unwrap_or("?");
        let _ = write!(line, "{}+{:#x}", path.rsplit('/').next().unwrap_or(path), address - base);
    }
}
