// Changed for FerrisTube. See PATCHES.md.
//! Maps Android pointer ids to GPUI touch ids.
//!
//! Android reuses a pointer id as soon as its finger lifts, but GPUI tracks each
//! touch by id from start to end, so every new touch gets a fresh, never-reused id.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

impl Phase {
    /// Decodes the phase codes `GpuiView.java` sends. Unknown codes cancel, so a
    /// host/library mismatch never leaves a touch stuck down.
    pub(crate) fn from_code(code: i32) -> Self {
        match code {
            0 => Self::Started,
            1 => Self::Moved,
            2 => Self::Ended,
            _ => Self::Cancelled,
        }
    }
}

/// A position in the host view's physical pixels.
pub(crate) type Position = (f32, f32);

#[derive(Debug)]
pub(crate) struct TouchIds {
    /// Active touches by Android pointer id: the GPUI id and the last position.
    active: HashMap<i32, (u64, Position)>,
    next: u64,
}

impl Default for TouchIds {
    fn default() -> Self {
        Self { active: HashMap::new(), next: 1 }
    }
}

/// The GPUI touch ids for one pointer event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Resolved {
    pub(crate) id: u64,
    /// A touch this event replaced without it ending, at its last position:
    /// Android dropped its UP, for example when a gesture was stolen. GPUI must
    /// see it cancelled first, or pressed elements and gesture tracking keep a
    /// touch that never ends.
    pub(crate) displaced: Option<(u64, Position)>,
}

impl TouchIds {
    /// The GPUI ids for this pointer event, or `None` for a move or end of a
    /// pointer that never started (the event should be dropped).
    pub(crate) fn resolve(&mut self, phase: Phase, pointer_id: i32, position: Position) -> Option<Resolved> {
        match phase {
            Phase::Started => {
                let id = self.next;
                self.next += 1;
                let displaced = self.active.insert(pointer_id, (id, position));
                Some(Resolved { id, displaced })
            }
            Phase::Moved => self.active.get_mut(&pointer_id).map(|touch| {
                touch.1 = position;
                Resolved { id: touch.0, displaced: None }
            }),
            Phase::Ended | Phase::Cancelled => {
                self.active.remove(&pointer_id).map(|(id, _)| Resolved { id, displaced: None })
            }
        }
    }

    /// Ends every active touch, returning each with its last position, oldest
    /// first: they are to be cancelled, since their view no longer drives the
    /// window and its later events will not arrive.
    pub(crate) fn cancel_all(&mut self) -> Vec<(u64, Position)> {
        let mut touches: Vec<_> = self.active.drain().map(|(_, touch)| touch).collect();
        touches.sort_by_key(|(id, _)| *id);
        touches
    }
}
