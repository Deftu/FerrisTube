use ferristube_setup_sys::{Job, Left, Opening, Problem, Why};
use gpui::SharedString;

use crate::deed::Deed;
use crate::left::{Asked, after, here, question};
use crate::words::{Words, fill};

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Install,
    Older { from: String, to: String },
    Newer { installed: String },
    Again { has_files: bool },
    Remove,
    Working { job: Job, version: Option<String>, can_cancel: bool },
    Done { job: Job, version: Option<String>, has_files: bool },
    WentBack { failed: String, kept: String },
    Removed { left: Left, asked: Asked },
    // How many bytes of each, if it's about them at all.
    AskToDelete { settings: Option<u64>, videos: Option<u64> },
    Failed { job: Option<Job>, problem: Problem },
}

// What a stage looks like.
pub struct Page {
    pub title: SharedString,
    pub text: Option<SharedString>,
    pub lines: Vec<SharedString>,
    pub deeds: Vec<Deed>,
    // A bar that is full before anything happens stands for a FerrisTube that is there.
    pub bar: f32,
    pub is_dim: bool,
    pub is_gone: bool,
}

impl Page {
    // What Enter does. Nobody should stop the work by accident.
    pub fn main(&self) -> Option<Deed> {
        self.deeds.last().copied().filter(|deed| *deed != Deed::Cancel)
    }
}

impl Stage {
    // Before something that can't be undone, Enter means "Cancel" until somebody moves on.
    pub fn is_question(&self) -> bool {
        matches!(self, Self::Remove | Self::AskToDelete { .. })
    }

    pub fn first(opening: &Opening) -> Self {
        let working = |job: &Job, version: Option<&String>| Self::Working {
            job: job.clone(),
            version: version.cloned(),
            can_cancel: matches!(opening, Opening::AtOnce(_)),
        };
        match opening {
            Opening::Install { .. } => Self::Install,
            Opening::Again { has_files, .. } => Self::Again { has_files: *has_files },
            Opening::Older { from, to } => Self::Older { from: from.clone(), to: to.clone() },
            Opening::Newer { installed } => Self::Newer { installed: installed.clone() },
            Opening::Update { to } => working(&Job::Update, Some(to)),
            Opening::Remove => Self::Remove,
            Opening::AtOnce(job) => working(job, None),
            Opening::Cannot(problem) => Self::Failed { job: None, problem: *problem },
        }
    }

    pub fn page(&self, words: &Words) -> Page {
        let page = |title: SharedString, text: Option<SharedString>, deeds: &[Deed]| Page {
            title,
            text,
            lines: Vec::new(),
            deeds: deeds.to_vec(),
            bar: 0.0,
            is_dim: false,
            is_gone: false,
        };
        let filled = |text: &str, version: &str| SharedString::from(fill(text, "version", version));
        match self {
            Self::Install => page(words.install.into(), Some(words.install_text.into()), &[Deed::Install]),
            Self::Older { from, to } => {
                let text = fill(&fill(words.older_text, "from", from), "to", to);
                page(words.older.into(), Some(text.into()), &[Deed::Close, Deed::Update])
            }
            Self::Newer { installed } => {
                let text = filled(words.newer_text, installed);
                Page { bar: 1.0, ..page(words.newer.into(), Some(text), &[Deed::Close]) }
            }
            Self::Again { has_files } => {
                let text = if *has_files { words.repair_text } else { words.check_text };
                let deeds = [Deed::AskToRemove, Deed::Close, Deed::Repair];
                Page { bar: 1.0, ..page(words.already_installed.into(), Some(text.into()), &deeds) }
            }
            Self::Remove => {
                let deeds = [Deed::Cancel, Deed::Remove];
                Page { bar: 1.0, ..page(words.remove.into(), Some(words.remove_text.into()), &deeds) }
            }
            Self::Working { job, version, can_cancel } => {
                let (title, text) = match (job, version) {
                    (Job::Install { .. }, _) => (words.installing.into(), None),
                    (Job::Update, Some(version)) => (filled(words.updating, version), Some(words.updating_text.into())),
                    (Job::Update, None) => (words.updating_any.into(), None),
                    (Job::Repair, _) => (words.repairing.into(), None),
                    (Job::Remove { .. }, _) => (words.removing.into(), None),
                    (Job::DeleteData { .. }, _) => (words.deleting.into(), None),
                };
                page(title, text, if *can_cancel { &[Deed::Cancel] } else { &[] })
            }
            Self::Done { job, version, has_files } => {
                let (title, text) = match (job, version) {
                    (Job::Update, Some(version)) => (words.updated, Some(filled(words.updated_text, version))),
                    (Job::Update, None) => (words.updated, None),
                    (Job::Repair, _) => {
                        let title = if *has_files { words.repaired } else { words.nothing_broken };
                        (title, Some(words.repaired_text.into()))
                    }
                    _ => (words.installed, Some(words.installed_text.into())),
                };
                Page { bar: 1.0, ..page(title.into(), text, &[Deed::Close, Deed::OpenApp]) }
            }
            Self::WentBack { failed, kept } => {
                let (title, text) = (filled(words.didnt_start, failed), filled(words.went_back_text, kept));
                Page { is_dim: true, ..page(title, Some(text), &[Deed::ShowLog, Deed::OpenApp]) }
            }
            Self::Removed { left, asked } => {
                let (text, lines) = after(left, *asked, words);
                let page = page(words.removed.into(), text, &deeds_left(left));
                Page { lines, is_dim: true, is_gone: true, ..page }
            }
            Self::AskToDelete { settings, videos } => {
                let text = question(*settings, *videos, words);
                page(words.ask_delete.into(), Some(text), &[Deed::Cancel, Deed::Delete])
            }
            Self::Failed { job, problem } => {
                let title = match job {
                    Some(Job::Install { .. }) => words.install_failed,
                    Some(Job::Update) => words.update_failed,
                    Some(Job::Repair) => words.repair_failed,
                    Some(Job::Remove { .. }) => words.remove_failed,
                    Some(Job::DeleteData { .. }) => words.delete_failed,
                    None if *problem == Problem::OldWindows => words.cant_install,
                    None => words.install_failed,
                };
                // It's still there then.
                let bar = if matches!(job, Some(Job::Remove { .. } | Job::Repair)) { 1.0 } else { 0.0 };
                let text = match (job, problem) {
                    // What is deleted doesn't come back.
                    (Some(Job::DeleteData { .. }), Problem::Other) => words.delete_problem.into(),
                    _ => problem_text(*problem, words),
                };
                Page { bar, is_dim: true, ..page(title.into(), Some(text), deeds_after(*problem, job.is_some())) }
            }
        }
    }
}

fn deeds_left(left: &Left) -> Vec<Deed> {
    let mut deeds = Vec::new();
    if left.firewall {
        deeds.push(Deed::RemoveRule);
    }
    if left.stuck.is_empty() {
        if left.settings.is_some() || here(left).is_some() {
            deeds.push(Deed::AskToDelete);
        }
        deeds.push(Deed::Close);
    } else {
        if left.stuck.iter().any(|stuck| stuck.why != Why::DriveMissing) {
            deeds.push(Deed::ShowFolder);
        }
        deeds.extend([Deed::Close, Deed::TryAgain]);
    }
    deeds
}

fn deeds_after(problem: Problem, can_try_again: bool) -> &'static [Deed] {
    match problem {
        Problem::NoRoom { .. } | Problem::FolderRefused | Problem::FolderNotEmpty | Problem::StillRunning
            if can_try_again =>
        {
            &[Deed::Close, Deed::TryAgain]
        }
        Problem::Other if can_try_again => &[Deed::ShowLog, Deed::Close, Deed::TryAgain],
        Problem::Other | Problem::Blocked | Problem::Crashed => &[Deed::ShowLog, Deed::Close],
        Problem::Damaged | Problem::NeedsFullSetup => &[Deed::Close, Deed::Download],
        _ => &[Deed::Close],
    }
}

pub fn problem_text(problem: Problem, words: &Words) -> SharedString {
    match problem {
        Problem::OldWindows => words.old_windows.into(),
        Problem::NoRoom { needed } => fill(words.no_room, "size", &words.size(needed)).into(),
        Problem::FolderRefused => words.folder_refused.into(),
        Problem::FolderNotEmpty => words.folder_not_empty.into(),
        Problem::StillRunning => words.still_running.into(),
        Problem::OtherSetup => words.other_setup.into(),
        Problem::Blocked => words.blocked.into(),
        Problem::Damaged => words.damaged.into(),
        Problem::NeedsFullSetup => words.needs_full_setup.into(),
        Problem::AfterRestart => words.after_restart.into(),
        Problem::Crashed => words.crashed.into(),
        Problem::Other => words.other_problem.into(),
    }
}
