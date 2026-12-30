// Changed for FerrisTube. See PATCHES.md.
//! Decides whether a surface from the host view can just be resized or must be
//! attached to the renderer as a new surface.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Attach {
    /// The renderer's surface is live for this window: reconfigure its size.
    Resize,
    /// Create a new renderer surface for this window.
    Replace,
}

/// Tracks whether the renderer's surface is live.
#[derive(Debug, Default)]
pub(crate) struct SurfaceState(Renderer);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Renderer {
    /// Drawing into the host view's current surface.
    #[default]
    Live,
    /// Android destroyed the surface; there is nothing to attach until it sends a
    /// new one, even if that is the same `ANativeWindow`.
    Gone,
    /// Android's surface exists, but attaching it to the renderer failed.
    Failed,
}

impl SurfaceState {
    /// Android destroyed the surface; the renderer has unconfigured it.
    pub(crate) fn lost(&mut self) {
        self.0 = Renderer::Gone;
    }

    pub(crate) fn attach(&self, same_window: bool) -> Attach {
        if same_window && self.0 == Renderer::Live { Attach::Resize } else { Attach::Replace }
    }

    /// Whether the window has a live surface. Without one, its `ANativeWindow` may
    /// already be released, so no window handle may be handed out.
    pub(crate) fn is_live(&self) -> bool {
        self.0 == Renderer::Live
    }

    /// Whether Android has a surface for the window, attached or not.
    pub(crate) fn has_surface(&self) -> bool {
        self.0 != Renderer::Gone
    }

    /// Whether to try attaching the current surface again without waiting for
    /// Android: it may not send another surface change until the app is rotated
    /// or backgrounded.
    pub(crate) fn needs_retry(&self) -> bool {
        self.0 == Renderer::Failed
    }

    /// Records the outcome of an [`Attach::Replace`].
    pub(crate) fn replaced(&mut self, succeeded: bool) {
        self.0 = if succeeded { Renderer::Live } else { Renderer::Failed };
    }
}

/// Which host view's surface the window draws into, among the views that have a
/// live surface. Several can (an older activity instance, the other side of split
/// screen); the one that most recently reported a surface owns the window. Android
/// can report a view's surface destroyed after another view's surface is already
/// live (a second activity starts before the first one stops); that late report
/// must not tear down the live surface. When the owner's surface goes, the window
/// moves to the most recent remaining view, which Android will not report again.
#[derive(Debug)]
pub(crate) struct SurfaceOwner<S> {
    /// Views with a live surface, oldest first; the last owns the window.
    live: Vec<(ViewId, S)>,
}

impl<S> Default for SurfaceOwner<S> {
    fn default() -> Self {
        Self { live: Vec::new() }
    }
}

/// What a view losing its surface means for the window.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Destroyed<S> {
    /// The view did not own the window, which is unaffected.
    NotOwner,
    /// The window lost its surface; `next` is the view to take it over, if any.
    Owner { next: Option<(ViewId, S)> },
}

/// Identifies a `GpuiView` instance; assigned by the Java host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ViewId(pub(crate) i32);

impl<S: Clone> SurfaceOwner<S> {
    /// `view` has a surface; it becomes the one the window draws into.
    pub(crate) fn changed(&mut self, view: ViewId, surface: S) {
        self.live.retain(|(live, _)| *live != view);
        self.live.push((view, surface));
    }

    /// Whether `view` owns the window: only its frames and touches reach it. Another
    /// live view is showing a surface the window no longer draws into.
    pub(crate) fn owns(&self, view: ViewId) -> bool {
        self.live.last().is_some_and(|(owner, _)| *owner == view)
    }

    /// The surface the window draws into, if any view has one.
    pub(crate) fn current(&self) -> Option<&S> {
        self.live.last().map(|(_, surface)| surface)
    }

    /// `view`'s surface is gone.
    pub(crate) fn destroyed(&mut self, view: ViewId) -> Destroyed<S> {
        let was_owner = self.owns(view);
        self.live.retain(|(live, _)| *live != view);
        if was_owner { Destroyed::Owner { next: self.live.last().cloned() } } else { Destroyed::NotOwner }
    }
}
