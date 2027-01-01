use std::ffi::c_void;
use std::mem::MaybeUninit;

use windows::Win32::System::Diagnostics::Debug::{CONTEXT, ReadProcessMemory, RtlLookupFunctionEntry};
use windows::Win32::System::Threading::GetCurrentProcess;

use super::FRAMES;

// More than these frames take nearly always.
pub const STACK: usize = 256 << 10;
const PAGE: usize = 4 << 10;
const RSP: usize = 4;
const CHAINED: u8 = 4;

// The registers of a thread and the top of its stack, from a moment ago. Windows' own walk trusts both, but the thread has
// gone on since, and libraries can have been unloaded. So nothing in here is read without being checked.
struct Past<'a> {
    // By the number that the processor has for each.
    registers: [u64; 16],
    address: u64,
    stack: &'a [u8],
    start: u64,
}

// How a function sets up its stack, which its library knows for each of them.
// https://learn.microsoft.com/cpp/build/exception-handling-x64
#[repr(C)]
#[derive(Clone, Copy)]
struct Function {
    begin: u32,
    end: u32,
    setup: u32,
}

pub fn frames(context: &CONTEXT, stack: &[u8]) -> Vec<usize> {
    let registers = [
        context.Rax,
        context.Rcx,
        context.Rdx,
        context.Rbx,
        context.Rsp,
        context.Rbp,
        context.Rsi,
        context.Rdi,
        context.R8,
        context.R9,
        context.R10,
        context.R11,
        context.R12,
        context.R13,
        context.R14,
        context.R15,
    ];
    let mut past = Past { registers, address: context.Rip, stack, start: context.Rsp };
    let mut frames = Vec::new();
    while frames.len() < FRAMES && past.address != 0 {
        frames.push(past.address as usize);
        if past.leave(frames.len() == 1).is_none() {
            break;
        }
    }
    frames
}

impl Past<'_> {
    // From a function to the one that has called it. Nothing if that can't be told.
    fn leave(&mut self, is_first: bool) -> Option<()> {
        let mut base = 0;
        // SAFETY: it only looks the address up.
        let entry = unsafe { RtlLookupFunctionEntry(self.address, &mut base, None) };
        if entry.is_null() {
            // Only the first one can be a function without an entry, which has nothing but its way back on the stack.
            return is_first.then(|| self.pop()).flatten().map(|address| self.address = address);
        }
        let mut function: Function = value(entry as u64)?;
        let done = self.address.checked_sub(base + u64::from(function.begin))?;
        let mut frame = None;
        // A function can go on with the setup of another one.
        for depth in 0..8 {
            let setup = base + u64::from(function.setup);
            let [about, length, count, register]: [u8; 4] = value(setup)?;
            let mut steps = [0; 512];
            let steps = steps.get_mut(..usize::from(count) * 2)?;
            if read((setup + 4) as usize, steps) < steps.len() {
                return None;
            }
            // Where the function keeps the start of its frame, once it does.
            let (register, above) = (usize::from(register & 15), u64::from(register >> 4) * 16);
            let is_over = depth > 0 || done >= u64::from(length);
            let has_frame = register != 0 && (is_over || has_set(steps, done));
            let frame = *frame.get_or_insert(if has_frame {
                self.registers[register].wrapping_sub(above)
            } else {
                self.registers[RSP]
            });
            if self.undo(steps, if depth > 0 { u64::MAX } else { done }, frame, (register, above))? {
                return Some(());
            }
            if about >> 3 & CHAINED == 0 {
                self.address = self.pop()?;
                return Some(());
            }
            function = value(setup + 4 + u64::from(count).div_ceil(2) * 4)?;
        }
        None
    }

    // Takes back what the setup has `done` so far. True if it was an interruption, which knows itself where it goes on.
    fn undo(&mut self, steps: &[u8], done: u64, frame: u64, (register, above): (usize, u64)) -> Option<bool> {
        let mut index = 0;
        while let Some(&[at, what]) = steps.get(index..index + 2).and_then(|step| step.first_chunk()) {
            let (what, which) = (what & 15, usize::from(what >> 4));
            let operand = |at: usize| {
                let bytes = steps.get(index + at..index + at + 2)?;
                Some(u64::from(u16::from_le_bytes(bytes.try_into().ok()?)))
            };
            let long = || Some(operand(2)? | operand(4)? << 16);
            let is_done = u64::from(at) <= done;
            let mut size = length(what, which)?;
            match what {
                0 if is_done => self.registers[which] = self.pop()?,
                1 if is_done => self.grow(if which == 0 { operand(2)? * 8 } else { long()? }),
                2 if is_done => self.grow(which as u64 * 8 + 8),
                3 if is_done => self.registers[RSP] = self.registers[register].wrapping_sub(above),
                4 if is_done => self.registers[which] = self.word(frame.wrapping_add(operand(2)? * 8))?,
                5 if is_done => self.registers[which] = self.word(frame.wrapping_add(long()?))?,
                10 if is_done => {
                    self.grow(which as u64 * 8);
                    let top = self.registers[RSP];
                    self.address = self.word(top)?;
                    self.registers[RSP] = self.word(top.wrapping_add(24))?;
                    return Some(true);
                }
                _ => {}
            }
            size *= 2;
            index += size;
        }
        Some(false)
    }

    fn grow(&mut self, size: u64) {
        self.registers[RSP] = self.registers[RSP].wrapping_add(size);
    }

    fn pop(&mut self) -> Option<u64> {
        let word = self.word(self.registers[RSP])?;
        self.grow(8);
        Some(word)
    }

    fn word(&self, address: u64) -> Option<u64> {
        let at = usize::try_from(address.checked_sub(self.start)?).ok()?;
        Some(u64::from_le_bytes(self.stack.get(at..at.checked_add(8)?)?.try_into().ok()?))
    }
}

// How many places of two bytes a step takes. Nothing for one that doesn't exist.
fn length(what: u8, which: usize) -> Option<usize> {
    Some(match what {
        0 | 2 | 3 | 10 => 1,
        1 if which == 0 => 2,
        4 | 6 | 8 => 2,
        1 | 5 | 7 | 9 => 3,
        _ => return None,
    })
}

// Whether the function has got as far as keeping the start of its frame.
fn has_set(steps: &[u8], done: u64) -> bool {
    let mut index = 0;
    while let Some(&[at, what]) = steps.get(index..index + 2).and_then(|step| step.first_chunk()) {
        if what & 15 == 3 {
            return u64::from(at) <= done;
        }
        let Some(size) = length(what & 15, usize::from(what >> 4)) else { return false };
        index += size * 2;
    }
    false
}

// As much as can be read, page by page: a stack ends somewhere. Returns how much that was.
pub fn read(address: usize, to: &mut [u8]) -> usize {
    let mut read = 0;
    while read < to.len() {
        let from = address.wrapping_add(read);
        let size = (PAGE - from % PAGE).min(to.len() - read);
        let piece = to[read..read + size].as_mut_ptr().cast::<c_void>();
        // SAFETY: `piece` has room for `size`. Windows refuses an address that can't be read.
        if unsafe { ReadProcessMemory(GetCurrentProcess(), from as *const c_void, piece, size, None) }.is_err() {
            break;
        }
        read += size;
    }
    read
}

fn value<T: Copy>(address: u64) -> Option<T> {
    let mut value = MaybeUninit::<T>::uninit();
    let (to, size) = (value.as_mut_ptr().cast::<c_void>(), size_of::<T>());
    // SAFETY: `value` has room for its size, and is only taken if all of it was written. It's only used for whole numbers,
    // which can have any bits.
    unsafe {
        ReadProcessMemory(GetCurrentProcess(), address as *const c_void, to, size, None).ok()?;
        Some(value.assume_init())
    }
}
