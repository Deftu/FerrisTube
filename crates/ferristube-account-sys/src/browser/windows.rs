use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::process::{Command, Stdio, id};
use std::sync::OnceLock;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use ferristube_links_sys::Program;
use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, HWND, LPARAM, SetHandleInformation, TRUE, WPARAM};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_PROCESS_ID_LIST,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};
use windows::core::BOOL;

const MOST_PROCESSES: usize = 1000;
const LOOK_EVERY: Duration = Duration::from_millis(100);
const LAST_MOMENT: Duration = Duration::from_secs(3);
// One window can close before the next one opens.
const WITHOUT_WINDOW: Duration = Duration::from_secs(3);

// This process is in it too, and with it everything it starts. Windows ends them all when this process is gone, even in
// a crash.
static JOB: OnceLock<OwnedHandle> = OnceLock::new();

#[repr(C)]
struct ProcessIds {
    head: JOBOBJECT_BASIC_PROCESS_ID_LIST,
    more: [usize; MOST_PROCESSES],
}

pub struct Running {
    had_window: bool,
    without_window: Option<Instant>,
}

impl Running {
    pub fn start(program: &Program, arguments: &[String], _: &Path) -> Result<Self> {
        join_job()?;
        let mut browser = Command::new(&program.path);
        browser.args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        browser.spawn().context("starting the browser")?;
        Ok(Self { had_window: false, without_window: None })
    }

    // Some browsers go on without a window, so it counts as closed then too.
    pub fn is_open(&mut self) -> bool {
        let processes = processes();
        if processes.is_empty() {
            return false;
        }
        if !windows_of(&processes).is_empty() {
            self.had_window = true;
            self.without_window = None;
            return true;
        }
        let since = *self.without_window.get_or_insert_with(Instant::now);
        !self.had_window || since.elapsed() < WITHOUT_WINDOW
    }

    // As if the person had closed it, so that it writes down what it knows.
    pub fn close(&mut self, patience: Duration) {
        for window in windows_of(&processes()) {
            // SAFETY: a window that is gone by now only makes the call fail.
            let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
        wait_until_gone(patience);
        end_all();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        end_all();
    }
}

fn join_job() -> Result<()> {
    if JOB.get().is_some() {
        return Ok(());
    }
    // SAFETY: the new handle is ours alone, and the limits outlive the call that reads them.
    let job = unsafe {
        let job = CreateJobObjectW(None, None).context("making a group for the browser")?;
        let owner = OwnedHandle::from_raw_handle(job.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of_val(&limits) as u32;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)?;
        AssignProcessToJobObject(job, GetCurrentProcess()).context("joining the browser's group")?;
        owner
    };
    let _ = JOB.set(job);
    Ok(())
}

// All of the browser's, but not this one.
fn processes() -> Vec<u32> {
    let Some(job) = JOB.get() else { return Vec::new() };
    let mut ids = ProcessIds { head: JOBOBJECT_BASIC_PROCESS_ID_LIST::default(), more: [0; MOST_PROCESSES] };
    // SAFETY: the size is the one of the whole buffer.
    let read = unsafe {
        let (buffer, size) = ((&raw mut ids).cast::<c_void>(), size_of::<ProcessIds>() as u32);
        QueryInformationJobObject(Some(HANDLE(job.as_raw_handle())), JobObjectBasicProcessIdList, buffer, size, None)
    };
    if read.is_err() {
        return Vec::new();
    }
    let count = ids.head.NumberOfProcessIdsInList as usize;
    let all = ids.head.ProcessIdList.iter().chain(&ids.more).take(count).map(|id| *id as u32);
    all.filter(|process| *process != id()).collect()
}

fn windows_of(processes: &[u32]) -> Vec<HWND> {
    struct Search<'a> {
        processes: &'a [u32],
        found: Vec<HWND>,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: Windows passes on the pointer from below, which lives until the search ends.
        unsafe {
            let search = &mut *(search.0 as *mut Search);
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            if search.processes.contains(&process) && IsWindowVisible(window).as_bool() {
                search.found.push(window);
            }
        }
        TRUE
    }
    let mut search = Search { processes, found: Vec::new() };
    // SAFETY: the search outlives the call, and nothing else uses it meanwhile.
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&raw mut search as isize)) };
    search.found
}

fn wait_until_gone(patience: Duration) {
    let start = Instant::now();
    while !processes().is_empty() && start.elapsed() < patience {
        sleep(LOOK_EVERY);
    }
}

fn end_all() {
    let start = Instant::now();
    // A new one can start while the others end.
    loop {
        let left = processes();
        if left.is_empty() || start.elapsed() > LAST_MOMENT {
            return;
        }
        for process in left {
            // SAFETY: the handle is ours to close.
            unsafe {
                if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, process) {
                    let process = OwnedHandle::from_raw_handle(process.0);
                    let _ = TerminateProcess(HANDLE(process.as_raw_handle()), 1);
                }
            }
        }
        sleep(LOOK_EVERY);
    }
}

pub fn command(program: &Program, _: &Path) -> Result<Command> {
    ensure!(program.path.is_file(), "the browser is gone");
    Ok(Command::new(&program.path))
}

pub fn pass_pipes(browser: &mut Command, input: &impl AsRawHandle, output: &impl AsRawHandle) -> Result<()> {
    let handles = [input.as_raw_handle(), output.as_raw_handle()];
    for handle in handles {
        // SAFETY: both are open as long as they're borrowed.
        unsafe { SetHandleInformation(HANDLE(handle), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }?;
    }
    let [input, output] = handles.map(|handle| handle as usize);
    browser.arg(format!("--remote-debugging-io-pipes={input},{output}"));
    Ok(())
}
