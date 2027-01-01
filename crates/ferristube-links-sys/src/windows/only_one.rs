use std::fs::{OpenOptions, read_dir};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{JoinHandle, sleep, spawn};
use std::time::{Duration, Instant};
use std::{io, result};

use anyhow::{Context, Result, bail, ensure};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use interprocess::os::windows::named_pipe::{PipeListenerOptions, PipeStream, pipe_mode};
use interprocess::os::windows::security_descriptor::SecurityDescriptor;
use widestring::U16CString;
use windows::Win32::Foundation::{ERROR_PIPE_BUSY, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::{Owned, PWSTR};

use crate::Start;

// Longer than the longest command line.
const LONGEST_LINK: usize = 64 << 10;
// A program that is closing can take a few seconds to save everything.
const PATIENCE: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_millis(20);
const LETTING_GO: Duration = Duration::from_secs(2);
const RECEIVED: u8 = 1;
const PIPES: &str = r"\\.\pipe\";
const LARGEST_USER: usize = 128;

// Being the one running program. Dropping it changes nothing.
pub struct Claim {
    pipe: String,
    is_over: Arc<AtomicBool>,
    listener: JoinHandle<()>,
}

impl Claim {
    // Before the end of the program, for another start that mustn't wait for that.
    pub fn let_go(self) {
        self.is_over.store(true, Ordering::Relaxed);
        let start = Instant::now();
        while !self.listener.is_finished() && start.elapsed() < LETTING_GO {
            // It only looks up when somebody comes.
            drop(
                OpenOptions::new()
                    .read(true)
                    .write(true)
                    .security_qos_flags(SECURITY_IDENTIFICATION.0)
                    .open(&self.pipe),
            );
            sleep(RETRY);
        }
        if !self.listener.is_finished() {
            log::warn!("another start of the program has to wait for the end of this one");
        }
    }
}

// Makes this the one running program of the user with this data folder, or passes the link to the one there is.
pub fn claim(data: &Path, link: &str) -> Result<Start> {
    let user = user_of(process::id())?;
    let pipe = format!("{PIPES}{}{}", names_start()?, name_end(&user, data));

    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        match pass_on(&pipe, &user, link)? {
            Answer::Received => return Ok(Start::PassedOn),
            Answer::NotRunning => match listen(&pipe, &user) {
                Ok((links, claim)) => return Ok(Start::First(links, claim)),
                // Another start was faster.
                Err(error) if error.kind() == ErrorKind::PermissionDenied => {}
                Err(error) => return Err(error).context("listening for links"),
            },
            Answer::Busy => {}
        }
        sleep(RETRY);
    }
    bail!("the running program doesn't answer")
}

// Whether the user also runs a copy with other data, such as a portable one.
pub fn others_run(data: &Path) -> Result<bool> {
    let (start, own) = (names_start()?, name_end(&user_of(process::id())?, data));
    let pipes = read_dir(PIPES).context("looking for other copies of the program")?;
    Ok(pipes
        .flatten()
        .any(|pipe| pipe.file_name().to_str().and_then(|name| name.strip_prefix(&start)).is_some_and(|end| end != own)))
}

// Of the pipes of all copies that the user runs.
fn names_start() -> Result<String> {
    let mut session = 0;
    // SAFETY: the number outlives the call.
    unsafe { ProcessIdToSessionId(process::id(), &mut session)? };
    Ok(format!("ferristube-{session}-"))
}

fn name_end(user: &str, data: &Path) -> String {
    let mut hasher = DefaultHasher::new();
    (user, data.to_string_lossy().to_lowercase()).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

enum Answer {
    Received,
    NotRunning,
    Busy,
}

fn pass_on(pipe: &str, user: &str, link: &str) -> Result<Answer> {
    // Without this, whoever owns the pipe could act as this user.
    let options = OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(pipe);
    let mut pipe = match options {
        Ok(pipe) => pipe,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Answer::NotRunning),
        Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => return Ok(Answer::Busy),
        Err(error) => return Err(error).context("reaching the running program"),
    };
    let mut running = 0;
    // SAFETY: the pipe is open, and the number outlives the call.
    unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut running)? };
    ensure!(user_of(running).is_ok_and(|owner| owner == user), "another user has taken this program's place");
    // Windows only lets the program that the user just started come to the front.
    // SAFETY: it has no conditions.
    let _ = unsafe { AllowSetForegroundWindow(running) };
    let mut exchange = || -> io::Result<u8> {
        pipe.write_all(&(link.len() as u32).to_le_bytes())?;
        pipe.write_all(link.as_bytes())?;
        let mut answer = [0];
        pipe.read_exact(&mut answer)?;
        Ok(answer[0])
    };
    Ok(match exchange() {
        Ok(RECEIVED) => Answer::Received,
        // It's closing.
        _ => Answer::Busy,
    })
}

type Pipe = PipeStream<pipe_mode::Bytes, pipe_mode::Bytes>;

fn listen(pipe: &str, user: &str) -> io::Result<(UnboundedReceiver<String>, Claim)> {
    let wide = |text: &str| U16CString::from_str(text).map_err(io::Error::other);
    let only_user = SecurityDescriptor::deserialize(&wide(&format!("D:P(A;;GA;;;{user})"))?)?;
    let listener = PipeListenerOptions::new()
        .path(wide(pipe)?)
        .security_descriptor(Some(only_user))
        .create_duplex::<pipe_mode::Bytes>()?;
    let (sender, receiver) = unbounded();
    let is_over = Arc::new(AtomicBool::new(false));
    let is_ending = is_over.clone();
    let listener = spawn(move || {
        for connection in listener.incoming() {
            if is_ending.load(Ordering::Relaxed) {
                return;
            }
            match connection {
                Ok(connection) => {
                    let sender = sender.clone();
                    // One that never sends anything must not keep the others waiting.
                    spawn(move || receive(connection, &sender));
                }
                Err(error) => {
                    log::warn!("a link didn't arrive: {error}");
                    sleep(RETRY);
                }
            }
        }
    });
    Ok((receiver, Claim { pipe: pipe.to_owned(), is_over, listener }))
}

fn receive(mut connection: Pipe, sender: &UnboundedSender<String>) {
    let mut read = || -> io::Result<String> {
        let mut length = [0; 4];
        connection.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length) as usize;
        if length > LONGEST_LINK {
            return Err(io::Error::other("it's too long"));
        }
        let mut link = vec![0; length];
        connection.read_exact(&mut link)?;
        String::from_utf8(link).map_err(io::Error::other)
    };
    match read() {
        Ok(link) => {
            if sender.unbounded_send(link).is_ok() {
                let _ = connection.write_all(&[RECEIVED]);
            }
        }
        Err(error) => log::warn!("a link didn't arrive: {error}"),
    }
}

fn user_of(process: u32) -> result::Result<String, windows::core::Error> {
    // Aligned for the structure at its start, which the user's id follows.
    let mut buffer = [0_u64; LARGEST_USER / size_of::<u64>()];
    let mut length = 0;
    let mut text = PWSTR::null();
    // SAFETY: both handles are closed once, the buffer is as large as stated and outlives the id inside it, and the
    // text is copied before it is freed.
    unsafe {
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process)?);
        let mut token = HANDLE::default();
        OpenProcessToken(*process, TOKEN_QUERY, &mut token)?;
        let token = Owned::new(token);
        let size = size_of_val(&buffer) as u32;
        GetTokenInformation(*token, TokenUser, Some(buffer.as_mut_ptr().cast()), size, &mut length)?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let copy = String::from_utf16_lossy(text.as_wide());
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(copy)
    }
}
