mod view;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Result;
use ferristube_look::motion::{APPEAR, Entrance, Transition};
use ferristube_setup_sys::{Chapter, Desk, End, Engine, Job, Left, Opening, Problem, Told, Why, set_window_shown};
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Direction, FocusHandle, KeyDownEvent, PathPromptOptions, Pixels, RenderImage, Rgba,
    SharedString, Size, Task, TextSizes, TitlebarOptions, Window, WindowBounds, WindowOptions, px, size,
};

use crate::bar::Bar;
use crate::colors::Colors;
use crate::deed::Deed;
use crate::left::{Asked, Choices, here};
use crate::page::{Page, Stage, problem_text};
use crate::parts::symbol_font;
use crate::words::{ENGLISH, Words, fill, path};

const DOWNLOAD: &str = "https://github.com/Deftu/FerrisTube/releases/latest";

// A window with the shape of a video, and what it gets on top for larger text.
const WIDTH: f32 = 640.0;
const HEIGHT: f32 = 360.0;
const MORE_WIDTH: f32 = 120.0;
const MORE_HEIGHT: f32 = 220.0;

const DIM: f32 = 0.25;
const DIM_TIME: Duration = Duration::from_millis(800);
// The window may not be drawn at all, and then the bar never gets to its end.
const LONGEST_FINISH: Duration = Duration::from_millis(1500);

pub struct SetupWindow {
    engine: Arc<dyn Engine>,
    opening: Opening,
    // What `run` gives back.
    end: Arc<Mutex<End>>,
    words: &'static Words,
    find_desk: fn() -> Desk,
    desk: Desk,
    colors: Colors,
    symbols: &'static str,
    stage: Stage,
    page: Page,
    // Instead of the page's text.
    note: Option<SharedString>,

    folder: PathBuf,
    folder_text: SharedString,
    desktop_shortcut: bool,
    left: Left,
    choices: Choices,
    asked: Asked,
    // Where "Cancel" leads back to.
    before: Option<Stage>,
    is_waiting: bool,
    // Once the program is gone, the window stays grey.
    is_gone: bool,

    bar: Bar,
    chapter: Chapter,
    is_cancelling: bool,
    is_going_back: bool,
    is_hidden: bool,
    // Waits for the bar to get there.
    coming_end: Option<End>,
    // What is below the bar, and what it was made for.
    state: SharedString,
    state_of: Option<(&'static str, u32)>,

    light: Option<Light>,
    strength: Transition,
    entrance: Entrance,
    title: FocusHandle,
    cancel: FocusHandle,
    _work: Option<Task<()>>,
}

struct Light {
    size: Size<Pixels>,
    scale: f32,
    background: Rgba,
    image: Arc<RenderImage>,
}

impl SetupWindow {
    pub fn open(
        engine: Arc<dyn Engine>,
        find_desk: fn() -> Desk,
        end: Arc<Mutex<End>>,
        cx: &mut App,
    ) -> Task<Result<()>> {
        let (desk, opening) = (find_desk(), engine.opening());
        let room = cx.primary_display().map(|display| display.visible_bounds().size);
        let bounds = Bounds::centered(None, window_size(desk.text_scale, room), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("FerrisTube".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            inactive_frame_interval: None,
            is_resizable: false,
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            cx.new(|cx| Self::new(engine, opening, find_desk, desk, end, window, cx))
        });
        cx.spawn(async move |_| opened.await.map(drop))
    }

    fn new(
        engine: Arc<dyn Engine>,
        opening: Opening,
        find_desk: fn() -> Desk,
        desk: Desk,
        end: Arc<Mutex<End>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let words = &ENGLISH;
        let stage = Stage::first(&opening);
        let page = stage.page(words);
        let folder = match &opening {
            Opening::Install { folder } => folder.clone(),
            _ => PathBuf::new(),
        };
        let mut this = Self {
            colors: Colors::new(&desk, cx),
            symbols: symbol_font(cx),
            folder_text: path(&folder).into(),
            folder,
            bar: Bar::at(page.bar),
            strength: Transition::at(strength(&page)),
            choices: Choices::unknown(words),
            engine,
            opening,
            end,
            words,
            find_desk,
            desk,
            stage,
            page,
            note: None,
            desktop_shortcut: false,
            left: Left::default(),
            asked: Asked::default(),
            before: None,
            is_waiting: false,
            is_gone: false,
            chapter: Chapter::Copying,
            is_cancelling: false,
            is_going_back: false,
            is_hidden: false,
            coming_end: None,
            state: SharedString::default(),
            state_of: None,
            light: None,
            entrance: Entrance::default(),
            title: cx.focus_handle(),
            cancel: cx.focus_handle().tab_index(0).tab_stop(true),
            _work: None,
        };
        this.follow_desk(window, cx);
        cx.observe_window_appearance(window, |this, window, cx| this.look_again(window, cx)).detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.look_again(window, cx);
            }
        })
        .detach();
        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            view.update(cx, |this, cx| this.may_close(window, cx)).unwrap_or(true)
        });
        this.arrive(window, cx);
        if let Stage::Working { job, .. } = &this.stage {
            this.start(job.clone(), window, cx);
        }
        this
    }

    // Whatever somebody has changed in Windows' settings meanwhile.
    fn look_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let desk = (self.find_desk)();
        if desk != self.desk {
            self.desk = desk;
            self.colors = Colors::new(&desk, cx);
            self.follow_desk(window, cx);
            window.resize(window_size(desk.text_scale, room(window, cx)));
        }
        cx.notify();
    }

    fn follow_desk(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.set_text_sizes(TextSizes::linear(self.desk.text_scale));
        cx.set_reduce_motion(!self.desk.has_motion);
        cx.set_direction(if self.desk.is_right_to_left { Direction::RightToLeft } else { Direction::LeftToRight });
    }

    fn go_to(&mut self, stage: Stage, window: &mut Window, cx: &mut Context<Self>) {
        self.page = stage.page(self.words);
        self.stage = stage;
        self.is_gone |= self.page.is_gone;
        (self.page.is_gone, self.page.is_dim) = (self.is_gone, self.page.is_dim || self.is_gone);
        self.note = None;
        self.entrance = Entrance::now();
        self.strength.go(strength(&self.page), DIM_TIME, APPEAR);
        self.arrive(window, cx);
        cx.notify();
    }

    // A screen reader reads what gets the focus, so that is the new title. Only before something is deleted, Enter has
    // to mean "Cancel".
    fn arrive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.set_window_title(&self.page.title);
        let focus = if self.stage.is_question() { &self.cancel } else { &self.title };
        window.focus(focus, cx);
        if matches!(self.stage, Stage::Install | Stage::Remove) {
            self.ask_what_is_left(window, cx);
        }
    }

    fn ask_what_is_left(&self, window: &Window, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        let left = cx.background_spawn(async move { engine.left() });
        cx.spawn_in(window, async move |this, cx| {
            let left = left.await;
            let _ = this.update(cx, |this, cx| this.set_left(left, cx));
        })
        .detach();
    }

    fn set_left(&mut self, left: Left, cx: &mut Context<Self>) {
        self.choices = Choices::new(&left, self.words);
        // Nobody can take back a tick in a box that is gone.
        self.asked.settings &= self.choices.settings.is_some();
        self.asked.videos &= self.choices.videos.is_some();
        if self.stage == Stage::Remove && left.settings.is_none() && left.videos.is_none() {
            self.page.text = Some(self.words.remove_only_program.into());
        }
        self.left = left;
        cx.notify();
    }

    fn remove_rule(&mut self, window: &Window, cx: &mut Context<Self>) {
        // Windows' own question is already on the screen.
        if self.is_waiting {
            return;
        }
        self.is_waiting = true;
        let engine = self.engine.clone();
        let removed = cx.background_spawn(async move { engine.remove_firewall_rule() });
        cx.spawn_in(window, async move |this, cx| {
            let removed = removed.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.is_waiting = false;
                let Stage::Removed { mut left, asked } = this.stage.clone() else { return };
                if removed.is_ok() {
                    left.firewall = false;
                    this.go_to(Stage::Removed { left, asked }, window, cx);
                } else {
                    this.tell(this.words.rule_stayed.into(), window, cx);
                }
            });
        })
        .detach();
    }

    fn start(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let version = match &self.opening {
            Opening::Update { to } | Opening::Older { to, .. } => Some(to.clone()),
            _ => None,
        };
        let can_cancel = !matches!((&self.opening, &job), (Opening::Update { .. }, _) | (_, Job::DeleteData { .. }));
        let stage = Stage::Working { job: job.clone(), version, can_cancel };
        if stage != self.stage {
            self.go_to(stage, window, cx);
        }
        self.bar.begin(matches!(job, Job::Remove { .. }));
        self.chapter = Chapter::Copying;
        (self.is_cancelling, self.is_going_back) = (false, false);

        let (sender, mut told) = unbounded();
        self.engine.start(job, sender);
        self._work = Some(cx.spawn_in(window, async move |this, cx| {
            let mut end = None;
            while let Some(news) = told.next().await {
                if let Told::Ended(last) = news {
                    end = Some(last);
                    break;
                }
                if this.update_in(cx, |this, window, cx| this.hear(news, window, cx)).is_err() {
                    return;
                }
            }
            // An engine that says nothing more has crashed, and nobody knows how far it came.
            let end = end.unwrap_or(End::Failed(Problem::Crashed));
            if this.update_in(cx, |this, window, cx| this.finish(end, window, cx)).is_err() {
                return;
            }
            cx.background_executor().timer(LONGEST_FINISH).await;
            let _ = this.update_in(cx, |this, window, cx| this.end_now(window, cx));
        }));
        cx.notify();
    }

    fn hear(&mut self, news: Told, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            Told::Progress { chapter, done } if !self.is_going_back => {
                self.chapter = self.chapter.max(chapter);
                self.bar.report(chapter, done);
            }
            Told::Progress { .. } | Told::Ended(_) => {}
            Told::TooLate => self.forbid_cancel(window, cx),
            Told::AppIsThere => self.set_shown(false, window),
            Told::GoingBack => {
                self.forbid_cancel(window, cx);
                self.is_going_back = true;
                self.bar.go_to(0.0);
                self.strength.go(DIM, DIM_TIME, APPEAR);
                self.note = Some(self.words.going_back_text.into());
                self.set_shown(true, window);
            }
        }
        cx.notify();
    }

    fn forbid_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Stage::Working { can_cancel, .. } = &mut self.stage {
            *can_cancel = false;
        }
        self.is_cancelling = false;
        if !self.page.deeds.is_empty() {
            self.page.deeds.clear();
            window.focus(&self.title, cx);
        }
    }

    fn set_shown(&mut self, is_shown: bool, window: &Window) {
        if self.is_hidden == is_shown {
            self.is_hidden = !is_shown;
            set_window_shown(window, is_shown);
        }
    }

    fn finish(&mut self, end: End, window: &mut Window, cx: &mut Context<Self>) {
        let waits = matches!(end, End::Done | End::Removed(_));
        if waits {
            self.bar.finish();
        }
        self.coming_end = Some(end);
        if !waits || self.is_hidden {
            self.end_now(window, cx);
        }
        cx.notify();
    }

    fn end_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(end) = self.coming_end.take() else { return };
        *self.end.lock().unwrap_or_else(PoisonError::into_inner) = end.clone();
        let closes = match (&self.opening, &end) {
            (Opening::AtOnce(_), _) | (_, End::Cancelled) => true,
            (Opening::Update { .. }, end) => *end == End::Done,
            _ => false,
        };
        if closes {
            cx.quit();
            return;
        }
        let Stage::Working { job, version, .. } = self.stage.clone() else { return };
        let is_stuck = matches!(&end, End::Removed(left) if !left.stuck.is_empty());
        let stage = match end {
            End::Done | End::Cancelled => {
                let has_files = !matches!(self.opening, Opening::Again { has_files: false, .. });
                Stage::Done { job, version, has_files }
            }
            End::Removed(left) => {
                if matches!((&self.opening, &job), (Opening::Install { .. }, Job::DeleteData { .. })) {
                    Stage::Install
                } else {
                    let asked = match job {
                        Job::Remove { settings, videos } | Job::DeleteData { settings, videos } => {
                            Asked { settings, videos }
                        }
                        _ => Asked::default(),
                    };
                    Stage::Removed { left, asked }
                }
            }
            End::WentBack { failed, kept } => Stage::WentBack { failed, kept },
            End::Failed(problem) => Stage::Failed { job: Some(job), problem },
        };
        self.go_to(stage, window, cx);
        if is_stuck && self.stage == Stage::Install {
            self.note = Some(self.words.partly_deleted.into());
        }
        self.bar.go_to(self.page.bar);
        self.set_shown(true, window);
    }

    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.stage {
            Stage::Working { can_cancel: true, .. } => {
                self.act(Deed::Cancel, window, cx);
                false
            }
            Stage::Working { .. } => false,
            _ => true,
        }
    }

    fn act(&mut self, deed: Deed, window: &mut Window, cx: &mut Context<Self>) {
        match deed {
            Deed::Install => {
                let job = Job::Install { folder: self.folder.clone(), desktop_shortcut: self.desktop_shortcut };
                self.start(job, window, cx);
            }
            Deed::Update => self.start(Job::Update, window, cx),
            Deed::Repair => self.start(Job::Repair, window, cx),
            Deed::AskToRemove => self.go_to(Stage::Remove, window, cx),
            Deed::Remove => {
                let Asked { settings, videos } = self.asked;
                self.start(Job::Remove { settings, videos }, window, cx);
            }
            Deed::AskToDelete => {
                let left = if let Stage::Removed { left, .. } = &self.stage { left } else { &self.left };
                let question = Stage::AskToDelete { settings: left.settings, videos: here(left) };
                self.before = Some(self.stage.clone());
                self.go_to(question, window, cx);
            }
            Deed::Delete => {
                if let Stage::AskToDelete { settings, videos } = self.stage {
                    let job = Job::DeleteData { settings: settings.is_some(), videos: videos.is_some() };
                    self.start(job, window, cx);
                }
            }
            Deed::ShowFolder => {
                if let Stage::Removed { left, .. } = &self.stage
                    && let Some(stuck) = left.stuck.iter().find(|stuck| stuck.why != Why::DriveMissing)
                {
                    self.engine.show_folder(&stuck.place);
                }
            }
            Deed::RemoveRule => self.remove_rule(window, cx),
            Deed::Cancel => match (&self.stage, &self.opening) {
                (Stage::Working { can_cancel: true, .. }, _) if !self.is_cancelling => {
                    self.engine.cancel();
                    self.is_cancelling = true;
                    self.page.deeds.clear();
                    window.focus(&self.title, cx);
                }
                (Stage::Working { .. }, _) => {}
                (Stage::AskToDelete { .. }, _) => {
                    if let Some(before) = self.before.take() {
                        self.go_to(before, window, cx);
                    }
                }
                (_, Opening::Again { has_files, .. }) => {
                    self.go_to(Stage::Again { has_files: *has_files }, window, cx);
                }
                _ => cx.quit(),
            },
            Deed::Close => cx.quit(),
            Deed::OpenApp => self.open_app(window, cx),
            Deed::ShowLog => self.engine.show_log(),
            Deed::TryAgain => match self.stage.clone() {
                Stage::Failed { job: Some(Job::Install { .. }), .. } => self.go_to(Stage::Install, window, cx),
                Stage::Failed { job: Some(job), .. } => self.start(job, window, cx),
                Stage::Removed { asked: Asked { settings, videos }, .. } => {
                    self.start(Job::DeleteData { settings, videos }, window, cx);
                }
                _ => {}
            },
            Deed::Download => cx.open_url(DOWNLOAD),
        }
        cx.notify();
    }

    fn open_app(&self, window: &Window, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        let opened = cx.background_spawn(async move { engine.open_app() });
        cx.spawn_in(window, async move |this, cx| match opened.await {
            Ok(()) => {
                let _ = cx.update(|_, cx| cx.quit());
            }
            Err(problem) => {
                let _ = this.update_in(cx, |this, window, cx| this.tell(problem_text(problem, this.words), window, cx));
            }
        })
        .detach();
    }

    fn tell(&mut self, note: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.note = Some(note);
        // So that a screen reader reads it.
        window.focus(&self.title, cx);
        cx.notify();
    }

    fn choose_folder(&self, window: &Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.words.choose_folder.into()),
        });
        let engine = self.engine.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(folders))) = chosen.await else { return };
            let Some(folder) = folders.into_iter().next() else { return };
            let checked = cx.background_spawn(async move { engine.check_folder(&folder) }).await;
            let _ = this.update_in(cx, |this, window, cx| match checked {
                Ok(folder) => {
                    this.folder_text = path(&folder).into();
                    this.folder = folder;
                    this.note = None;
                    cx.notify();
                }
                Err(problem) => this.tell(problem_text(problem, this.words), window, cx),
            });
        })
        .detach();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let has = |deed| self.page.deeds.contains(&deed);
        match event.keystroke.key.as_str() {
            "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" if has(Deed::Cancel) => self.act(Deed::Cancel, window, cx),
            "escape" if !matches!(self.stage, Stage::Working { .. }) => cx.quit(),
            // A key that is still down from the last screen, or from opening this file, agrees to nothing.
            "enter" if !event.is_held && self.title.is_focused(window) => {
                if let Some(deed) = self.page.main() {
                    self.act(deed, window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    // What goes on by itself from one frame to the next.
    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.bar.step(cx.reduce_motion());
        if self.bar.is_there() {
            self.bar.rest();
            if self.coming_end.is_some() {
                cx.defer_in(window, |this, window, cx| this.end_now(window, cx));
            }
        } else {
            window.request_animation_frame();
        }
        self.tell_state();
    }

    fn tell_state(&mut self) {
        let Stage::Working { job, .. } = &self.stage else {
            self.state = SharedString::default();
            self.state_of = None;
            return;
        };
        let (words, percent) = (self.words, self.bar.percent());
        let (text, percent) = match (job, self.chapter) {
            _ if self.is_going_back => (words.going_back, 0),
            _ if self.is_cancelling => (words.cancelling, 0),
            (Job::Remove { .. }, _) => (words.removing_percent, percent),
            (Job::DeleteData { .. }, _) => (words.deleting_percent, percent),
            (Job::Repair, _) if matches!(self.opening, Opening::Again { has_files: false, .. }) => {
                (words.checking_percent, percent)
            }
            (_, Chapter::Copying) => (words.copying_percent, percent),
            (_, Chapter::SettingUp) => (words.setting_up_percent, percent),
            (Job::Update, Chapter::Starting) => (words.starting_percent, percent),
            (_, Chapter::Starting) => (words.finishing_percent, percent),
        };
        if self.state_of != Some((text, percent)) {
            self.state_of = Some((text, percent));
            self.state = fill(text, "percent", &percent.to_string()).into();
        }
    }
}

fn strength(page: &Page) -> f32 {
    if page.is_dim { DIM } else { 1.0 }
}

fn room(window: &Window, cx: &App) -> Option<Size<Pixels>> {
    window.display(cx).map(|display| display.visible_bounds().size)
}

fn window_size(scale: f32, room: Option<Size<Pixels>>) -> Size<Pixels> {
    let more = scale - 1.0;
    fitting(size(px(WIDTH + more * MORE_WIDTH), px(HEIGHT + more * MORE_HEIGHT)), room)
}

fn fitting(wanted: Size<Pixels>, room: Option<Size<Pixels>>) -> Size<Pixels> {
    room.map_or(wanted, |room| wanted.min(&room))
}
