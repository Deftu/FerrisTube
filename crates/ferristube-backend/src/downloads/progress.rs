use ferristube_downloads::{Item, ProblemKind, State};

// Also what only the connection has stopped, which can be the whole list.
pub fn can_resume(item: &Item) -> bool {
    match &item.state {
        State::Paused(_) => true,
        State::Failed(problem) => problem.kind == ProblemKind::Network,
        _ => false,
    }
}

// Nothing until the size is known.
pub fn fraction(item: &Item) -> Option<f32> {
    let size = item.size.filter(|size| *size > 0)?;
    Some((item.saved as f64 / size as f64).min(1.0) as f32)
}

// Never 100 before it's done.
pub fn percent(item: &Item) -> u32 {
    fraction(item).map_or(0, |fraction| ((fraction * 100.0) as u32).min(99))
}
