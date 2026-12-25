//! The window's state and its three pages.

use std::cell::Cell;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use async_channel::{Receiver, Sender};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Decorations, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, Point, Render, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement, Styled, UniformListScrollHandle, Window, div,
    prelude::FluentBuilder, px, transparent_black, uniform_list,
};
use restudio::config::{Config, Panels, Renderer};
use restudio::event::Event;
use restudio::remote::{Package, Release};
use restudio::store::{State, Store};
use restudio::update::{self, Outcome};
use restudio::{desktop, runtime, wine};

use super::bricks::{self, Brick};
use super::theme::{self, Theme};
use super::wheel;
use super::widgets::{button, choice, setting, swatch, switch, tab};
use crate::View;

use super::{Back, Close, Next, ShowLog, ShowSettings, ShowStudio};

const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// About how long Studio takes to show something of its own.
const HANDOVER: Duration = Duration::from_millis(1500);
/// How much of the end of the log is shown.
const LOG_TAIL: u64 = 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    /// Until Studio appears.
    Opening,
    Studio,
    Settings,
    Log,
}

enum Message {
    Progress(Event),
    Updated(Result<Outcome>),
    Repaired(Result<Release>),
    StudioOpened,
    /// Whether it ended well.
    StudioClosed(Result<bool>),
    Changed(Result<&'static str>),
    Seen {
        running: bool,
        state: Option<(State, Vec<Row>)>,
        log: Option<Vec<SharedString>>,
    },
    Background(bool),
}

/// One package in the strip.
struct Row {
    package: Package,
    replaced: bool,
    received: u64,
    placed: bool,
}

pub struct ReStudio {
    store: Arc<Store>,
    config: Config,
    state: State,
    page: Page,
    /// What Studio is asked to open.
    args: Vec<String>,
    /// Whether a download started since this window opened.
    planned: bool,
    rows: Vec<Row>,
    updating: bool,
    opening: bool,
    running: bool,
    step: SharedString,
    /// What went wrong last, until something is tried again.
    pub(super) problem: Option<SharedString>,
    notice: Option<SharedString>,
    background: Option<bool>,
    pointed: Option<usize>,
    strip: Rc<Cell<Bounds<Pixels>>>,
    wheel: Rc<Cell<Bounds<Pixels>>>,
    /// The pointer went down on the colour wheel and is not up yet.
    dragging: bool,
    log: Vec<SharedString>,
    only_problems: bool,
    log_scroll: UniformListScrollHandle,
    mono: SharedString,
    focus: FocusHandle,
    last_check: Option<Instant>,
    state_seen: Option<SystemTime>,
    log_seen: Option<SystemTime>,
    send: Sender<Message>,
}

impl ReStudio {
    pub fn new(store: Store, view: View, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = Arc::new(store);
        let (send, receive) = async_channel::unbounded();
        let (config, mut problem) = match Config::load(&store.paths) {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(format!("{e:#}").into())),
        };
        let state = store.state().unwrap_or_else(|e| {
            problem = Some(format!("{e:#}").into());
            State::default()
        });
        let rows = installed_rows(&store, &state);
        let fonts = cx.text_system().all_font_names();
        let mono = theme::MONO
            .iter()
            .find(|m| fonts.iter().any(|f| f == *m))
            .unwrap_or(&theme::FONT);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // A focused button can leave with its page. Shortcuts need something focused.
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        cx.spawn(async move |this, cx| listen(receive, this, cx).await)
            .detach();
        let opening = matches!(view, View::Opening(_));
        if !opening {
            cx.spawn(async move |this, cx| {
                while this.update(cx, |this, cx| this.look(cx)).is_ok() {
                    cx.background_executor().timer(LOOK_EVERY).await;
                }
            })
            .detach();
        }

        let mut this = Self {
            store,
            config,
            state,
            page: match view {
                View::Opening(_) => Page::Opening,
                View::Settings => Page::Settings,
                View::Log => Page::Log,
            },
            args: Vec::new(),
            planned: false,
            rows,
            updating: false,
            opening: false,
            running: false,
            step: SharedString::default(),
            problem,
            notice: None,
            background: None,
            pointed: None,
            strip: Rc::default(),
            wheel: Rc::default(),
            dragging: false,
            log: Vec::new(),
            only_problems: false,
            log_scroll: UniformListScrollHandle::new(),
            mono: SharedString::from(*mono),
            focus,
            last_check: None,
            state_seen: None,
            log_seen: None,
            send,
        };
        match view {
            View::Opening(args) => {
                this.open_studio(args);
                this.work(|_, _| {
                    if let Err(e) = desktop::integrate_once() {
                        eprintln!("restudio: links may not open Studio: {e:#}");
                    }
                });
            }
            View::Settings | View::Log => this.work(|_, send| {
                let _ = send.send_blocking(Message::Background(desktop::background_enabled()));
            }),
        }
        this
    }

    pub(super) fn opening_args(&self) -> Vec<String> {
        self.args.clone()
    }

    pub(super) fn installing(&self) -> bool {
        self.planned
    }

    fn work(&self, job: impl FnOnce(&Store, Sender<Message>) + Send + 'static) {
        let (store, send) = (self.store.clone(), self.send.clone());
        std::thread::spawn(move || job(&store, send));
    }

    fn update(&mut self) {
        if self.updating || self.opening && self.state.current.is_none() {
            return;
        }
        self.updating = true;
        self.last_check = Some(Instant::now());
        self.problem = None;
        self.work(|store, send| {
            let result = update::check(store, &|e| progress(&send, e));
            let _ = send.send_blocking(Message::Updated(result));
        });
    }

    fn repair(&mut self) {
        if self.updating {
            return;
        }
        self.updating = true;
        self.problem = None;
        self.page = Page::Studio;
        self.work(|store, send| {
            let result = update::repair(store, &|e| progress(&send, e));
            let _ = send.send_blocking(Message::Repaired(result));
        });
    }

    pub(super) fn open_studio(&mut self, args: Vec<String>) {
        if self.opening {
            return;
        }
        self.opening = true;
        self.args.clone_from(&args);
        self.problem = None;
        self.step = "Opening Studio".into();
        let config = self.config.clone();
        self.work(move |store, send| {
            let result = runtime::open(store, &config, &args, &|e| progress(&send, e), &|| {
                let _ = send.send_blocking(Message::StudioOpened);
            });
            let _ = send.send_blocking(Message::StudioClosed(result.map(|s| s.success())));
        });
    }

    /// Leaves the screen to Studio, unless it fails at once.
    fn make_way(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HANDOVER).await;
            let _ = this.update(cx, |this, cx| {
                if this.problem.is_some() {
                    return;
                }
                if let Err(e) = runtime::start_watching() {
                    eprintln!("restudio: updates wait until the next start: {e:#}");
                }
                cx.quit();
            });
        })
        .detach();
    }

    fn roll_back(&mut self) {
        self.problem = None;
        self.work(|store, send| {
            let result = store.change(|s| s.roll_back());
            let _ = send.send_blocking(Message::Changed(result.map(|_| "")));
        });
    }

    fn set_background(&mut self, on: bool) {
        self.background = Some(on);
        self.problem = None;
        self.work(move |_, send| {
            let result = desktop::set_background(on);
            let _ = send.send_blocking(Message::Background(desktop::background_enabled()));
            if let Err(e) = result {
                let _ = send.send_blocking(Message::Changed(Err(e)));
            }
        });
    }

    fn integrate(&mut self) {
        self.work(|_, send| {
            let result = desktop::integrate();
            let _ = send
                .send_blocking(Message::Changed(result.map(
                    |()| "ROBLOX ReStudio is in your menu and opens Studio links and files.",
                )));
        });
    }

    fn set_renderer(&mut self, renderer: Renderer) {
        self.config.renderer = renderer;
        self.save_config();
    }

    /// While dragging, only this window changes. The file waits for the end.
    fn pick(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.config.accent = wheel::pointed(self.wheel.get(), at);
        cx.notify();
    }

    fn drop_colour(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.dragging) {
            self.save_config();
            cx.notify();
        }
    }

    fn save_config(&mut self) {
        // Keep edits made to the file by hand since the window opened.
        let saved = Config::load(&self.store.paths).and_then(|mut on_disk| {
            on_disk.renderer = self.config.renderer;
            on_disk.accent = self.config.accent;
            on_disk.panels = self.config.panels;
            on_disk.save(&self.store.paths)?;
            Ok(on_disk)
        });
        match saved {
            Ok(c) => (self.config, self.problem) = (c, None),
            Err(e) => self.problem = Some(format!("{e:#}").into()),
        }
    }

    /// Notices what other programs did: Studio itself, the timer, the terminal.
    fn look(&mut self, cx: &mut Context<Self>) {
        if self.state.current.is_some()
            && self.last_check.is_none_or(|t| t.elapsed() >= CHECK_EVERY)
        {
            self.update();
            cx.notify();
        }
        let state_now = modified(&self.store.paths.state());
        let read_state = !self.updating && state_now != self.state_seen;
        if read_state {
            self.state_seen = state_now;
        }
        let log_now = modified(&self.store.paths.log());
        let read_log = self.page == Page::Log && log_now != self.log_seen;
        if read_log {
            self.log_seen = log_now;
        }
        self.work(move |store, send| {
            let state = read_state
                .then(|| store.state().ok())
                .flatten()
                .map(|s| (s.clone(), installed_rows(store, &s)));
            let _ = send.send_blocking(Message::Seen {
                running: wine::studio_running(&store.paths.prefix()),
                state,
                log: read_log.then(|| read_tail(&store.paths.log())),
            });
        });
    }

    fn receive(&mut self, message: Message) {
        match message {
            Message::Progress(Event::Step(text)) => self.step = text.into(),
            Message::Progress(Event::Plan { packages, .. }) => {
                self.pointed = None;
                self.planned = true;
                self.rows = packages
                    .into_iter()
                    .map(|(package, replaced)| Row {
                        package,
                        replaced,
                        received: 0,
                        placed: false,
                    })
                    .collect();
            }
            Message::Progress(Event::Received { md5, bytes }) => {
                if let Some(r) = self.rows.iter_mut().find(|r| r.package.md5 == md5) {
                    r.received = bytes;
                }
            }
            Message::Progress(Event::Placed { md5 }) => {
                if let Some(r) = self.rows.iter_mut().find(|r| r.package.md5 == md5) {
                    r.placed = true;
                }
            }
            Message::Updated(result) => {
                self.updating = false;
                self.state_seen = None;
                if let Err(e) = result {
                    self.fail(e);
                }
            }
            Message::Repaired(result) => {
                self.updating = false;
                self.state_seen = None;
                match result {
                    Ok(_) => self.notice = Some("Studio was downloaded again.".into()),
                    Err(e) => self.fail(e),
                }
            }
            Message::StudioOpened => {
                self.opening = false;
                self.running = true;
                self.state_seen = None;
            }
            Message::StudioClosed(result) => {
                self.opening = false;
                self.running = false;
                match result {
                    Ok(true) => {}
                    Ok(false) => self.fail(anyhow::anyhow!(
                        "Studio closed right after it started. Its log may say why."
                    )),
                    Err(e) => self.fail(e),
                }
            }
            Message::Changed(Ok(text)) => {
                self.state_seen = None;
                self.notice = (!text.is_empty()).then(|| text.into());
            }
            Message::Changed(Err(e)) => self.fail(e),
            Message::Background(on) => self.background = Some(on),
            Message::Seen {
                running,
                state,
                log,
            } => {
                if !self.opening {
                    self.running = running;
                }
                if let Some((state, rows)) = state.filter(|_| !self.updating) {
                    self.state = state;
                    self.rows = rows;
                    self.pointed = None;
                }
                if let Some(log) = log {
                    // Follow new lines only for someone already reading the end.
                    let at_end = {
                        let list = &self.log_scroll.0.borrow().base_handle;
                        list.max_offset().y + list.offset().y < px(30.)
                    };
                    self.log = log;
                    if at_end {
                        self.log_scroll
                            .scroll_to_item(usize::MAX, ScrollStrategy::Bottom);
                    }
                }
            }
        }
    }

    fn fail(&mut self, e: anyhow::Error) {
        self.problem = Some(format!("{e:#}").into());
        // The strip goes back to what is really installed.
        self.rows = installed_rows(&self.store, &self.state);
    }

    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page == Page::Opening {
            return;
        }
        self.page = page;
        self.notice = None;
        self.log_seen = None;
        if page == Page::Log {
            self.look(cx);
        }
        cx.notify();
    }
}

fn progress(send: &Sender<Message>, event: Event) {
    let _ = send.send_blocking(Message::Progress(event));
}

async fn listen(
    receive: Receiver<Message>,
    this: gpui::WeakEntity<ReStudio>,
    cx: &mut gpui::AsyncApp,
) {
    while let Ok(first) = receive.recv().await {
        let done = this.update(cx, |this, cx| {
            let mut opened = matches!(first, Message::StudioOpened);
            this.receive(first);
            // Downloads report often. One redraw covers everything waiting.
            while let Ok(next) = receive.try_recv() {
                opened |= matches!(next, Message::StudioOpened);
                this.receive(next);
            }
            if opened && this.page == Page::Opening {
                this.make_way(cx);
            }
            cx.notify();
        });
        if done.is_err() {
            return;
        }
    }
}

fn modified(path: &std::path::Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn installed_rows(store: &Store, state: &State) -> Vec<Row> {
    let shown = state.ready.as_ref().or(state.current.as_ref());
    let Some(build) = shown.and_then(|r| store.build(&r.guid)) else {
        return Vec::new();
    };
    build
        .contents
        .into_iter()
        .map(|package| Row {
            replaced: build.fetched.contains(&package.md5),
            received: package.download,
            placed: true,
            package,
        })
        .collect()
}

fn read_tail(path: &std::path::Path) -> Vec<SharedString> {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut f = fs::File::open(path)?;
        let from = f.metadata()?.len().saturating_sub(LOG_TAIL);
        f.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        f.take(LOG_TAIL).read_to_end(&mut bytes)?;
        if from > 0 {
            // The first line is probably cut.
            let cut = bytes.iter().position(|&b| b == b'\n').map_or(0, |i| i + 1);
            bytes.drain(..cut);
        }
        Ok(bytes)
    };
    String::from_utf8_lossy(&read().unwrap_or_default())
        .lines()
        .filter_map(runtime::clean_line)
        .map(SharedString::from)
        .collect()
}

fn is_problem(line: &str) -> bool {
    ["Warning: ", "Error: ", "Critical: "]
        .iter()
        .any(|p| line.starts_with(p))
        || line.contains(":err:")
}

fn amount(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{} KB", bytes / 1_000),
        1_000_000..100_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{} MB", bytes / 1_000_000),
    }
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "just now".into(),
        60..120 => "a minute ago".into(),
        120..3_600 => format!("{} minutes ago", seconds / 60),
        3_600..7_200 => "an hour ago".into(),
        7_200..86_400 => format!("{} hours ago", seconds / 3_600),
        86_400..172_800 => "yesterday".into(),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

/// "0.751.0.7511605" reads best as "0.751" with the build number beside it.
fn split_version(version: &str) -> (&str, &str) {
    match version.match_indices('.').nth(1) {
        Some((i, _)) => version.split_at(i),
        None => (version, ""),
    }
}

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

impl ReStudio {
    fn click(
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Handler {
        Box::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
            f(this, window, cx);
            cx.notify();
        }))
    }

    pub(super) fn status(&self) -> SharedString {
        if self.updating || self.opening {
            let changed = self.rows.iter().filter(|r| r.replaced);
            let total: u64 = changed.clone().map(|r| r.package.download).sum();
            let here: u64 = changed
                .map(|r| {
                    if r.placed {
                        r.package.download
                    } else {
                        r.received
                    }
                })
                .sum();
            let assembling = self.rows.iter().any(|r| !r.placed);
            return if assembling && total > 0 {
                format!("{}, {} of {}", self.step, amount(here), amount(total)).into()
            } else {
                self.step.clone()
            };
        }
        let Some(current) = &self.state.current else {
            return "Studio is not installed yet. The first download is about 600 MB.".into();
        };
        if let Some(ready) = &self.state.ready {
            return if self.running {
                format!(
                    "{} is installed. It opens after you close Studio.",
                    ready.version
                )
            } else {
                format!("{} is installed and opens next.", ready.version)
            }
            .into();
        }
        if self.running {
            return "Studio is open.".into();
        }
        if self.state.held.as_ref().is_some_and(|h| *h != current.guid) {
            return "You went back to this version. ReStudio is waiting for the next one.".into();
        }
        match self.state.checked {
            Some(t) => format!(
                "Up to date, checked {}.",
                ago(update::now().saturating_sub(t))
            )
            .into(),
            None => "Installed.".into(),
        }
    }

    fn caption(&self) -> SharedString {
        if let Some(row) = self.pointed.and_then(|i| self.rows.get(i)) {
            let name = row.package.name.trim_end_matches(".zip");
            let size = amount(row.package.download);
            let fate = match (row.replaced, row.placed) {
                (true, true) => "new in this version".to_owned(),
                (false, _) => "unchanged".to_owned(),
                (true, false) if row.received == 0 => "waiting".to_owned(),
                (true, false) => format!("{} received", amount(row.received)),
            };
            return format!("{name}, {size}, {fate}").into();
        }
        let sum = |f: &dyn Fn(&&Row) -> bool| -> (usize, u64) {
            self.rows
                .iter()
                .filter(f)
                .fold((0, 0), |(n, b), r| (n + 1, b + r.package.download))
        };
        let (count, bytes) = sum(&|_| true);
        let (new, new_bytes) = sum(&|r| r.replaced);
        if new == count {
            format!("{count} packages, {}", amount(bytes)).into()
        } else {
            format!(
                "{new} of {count} packages changed, {} of {}",
                amount(new_bytes),
                amount(bytes)
            )
            .into()
        }
    }

    fn bar(&self, window: &Window, t: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let own_frame = matches!(window.window_decorations(), Decorations::Client { .. });
        let mut tabs = div().flex().gap(px(4.)).role_tabs();
        for (id, label, page) in [
            ("tab-settings", "Settings", Page::Settings),
            ("tab-studio", "Versions", Page::Studio),
            ("tab-log", "Log", Page::Log),
        ] {
            let click = Self::click(cx, move |this, _, cx| this.show(page, cx));
            tabs = tabs.child(tab(id, label, self.page == page, t, click));
        }
        div()
            .id("bar")
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(theme::BAR)
            // Lines the first tab's text up with the page.
            .pl(theme::GUTTER - px(14.))
            .pr(px(8.))
            .border_b_1()
            .border_color(t.line)
            .child(tabs)
            .when(own_frame, |bar| {
                bar.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .child(
                        div()
                            .flex()
                            .gap(px(4.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(button(
                                "minimize",
                                "Minimize",
                                t,
                                true,
                                Box::new(|_, w, _| w.minimize_window()),
                            ))
                            .child(button(
                                "close",
                                "Close",
                                t,
                                true,
                                Box::new(|_, w, _| w.remove_window()),
                            )),
                    )
            })
    }

    fn studio_page(&mut self, t: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let version = self.state.current.as_ref().map(|r| r.version.clone());
        let (major, build) = version
            .as_deref()
            .map_or((restudio::NAME, ""), split_version);

        div()
            .id("studio-page")
            .size_full()
            .overflow_y_scroll()
            .p(theme::GUTTER)
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(24.))
                    .child(
                        div()
                            .id("version")
                            .role(Role::Heading)
                            .aria_level(1)
                            .aria_label(format!("Studio {}", version.clone().unwrap_or_default()))
                            .flex()
                            .items_end()
                            .line_height(theme::VERSION)
                            .child(
                                div()
                                    .text_size(theme::VERSION)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(major.to_owned()),
                            )
                            .child(
                                div()
                                    .text_size(theme::BUILD)
                                    .line_height(theme::BUILD_LINE)
                                    .text_color(t.quiet)
                                    .child(build.to_owned()),
                            ),
                    ),
            )
            .child(div().mt(px(10.)).text_color(t.quiet).child(self.status()))
            .children(self.trouble(t, cx))
            .when(!self.rows.is_empty(), |page| page.child(self.strip(t, cx)))
            .child(self.versions(t, cx))
    }

    fn trouble(&self, t: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let problem = self.problem.clone()?;
        let retry = Self::click(cx, |this, _, _| {
            this.problem = None;
            if this.state.current.is_some() {
                this.update();
            }
        });
        let label = if self.state.current.is_some() {
            "Check again"
        } else {
            "Dismiss"
        };
        Some(
            div()
                .id("problem")
                .role(Role::Alert)
                .mt(px(16.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(24.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(t.problem)
                        .child(problem),
                )
                .child(button("retry", label, t, true, retry))
                .into_any_element(),
        )
    }

    pub(super) fn strip(&self, t: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // In a finished first install everything is new, so nothing stands out.
        let compares = self.rows.iter().any(|r| !r.replaced || !r.placed);
        let bricks: Vec<Brick> = self
            .rows
            .iter()
            .map(|r| Brick {
                weight: r.package.download,
                replaced: r.replaced && compares,
                filled: if r.placed {
                    1.
                } else {
                    // The last bit appears once the package is unpacked.
                    r.received as f32 / r.package.download.max(1) as f32 * 0.98
                },
            })
            .collect();
        let bounds = self.strip.clone();
        let caption = self.caption();
        div()
            .mt(px(36.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .id("strip")
                    .role(Role::Image)
                    .aria_label(caption.clone())
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                        let b = this.strip.get();
                        let weights: Vec<Brick> = this
                            .rows
                            .iter()
                            .map(|r| Brick {
                                weight: r.package.download,
                                replaced: false,
                                filled: 1.,
                            })
                            .collect();
                        let x = (e.position.x - b.origin.x).into();
                        let at = bricks::index_at(&bricks::edges(&weights, b.size.width), x);
                        // Gaps keep the last brick, so the caption does not flicker.
                        if at.is_some() && at != this.pointed {
                            this.pointed = at;
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                        if !inside {
                            this.pointed = None;
                            cx.notify();
                        }
                    }))
                    .child(bricks::strip(bricks, self.pointed, t, move |b| {
                        bounds.set(b)
                    })),
            )
            .child(
                div()
                    .text_size(theme::SMALL)
                    .text_color(t.quiet)
                    .child(caption),
            )
    }

    fn versions(&self, t: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut list = div().mt(px(28.)).flex().flex_col();
        let row = |release: &Release, role: &'static str| {
            div()
                .flex()
                .items_center()
                .h(px(52.))
                .border_t_1()
                .border_color(t.line)
                .child(div().w(px(180.)).flex_none().child(release.version.clone()))
                .child(div().flex_1().text_color(t.quiet).child(role))
        };
        if let Some(r) = &self.state.ready {
            list = list.child(row(r, "Opens next"));
        }
        if let Some(r) = self.state.current.as_ref().filter(|_| {
            self.rows.is_empty() || self.state.previous.is_some() || self.state.ready.is_some()
        }) {
            list = list.child(row(r, "In use"));
        }
        if let Some(r) = &self.state.previous {
            let back = Self::click(cx, |this, _, _| this.roll_back());
            list = list.child(row(r, "Used before").child(button(
                "roll-back",
                "Use this version",
                t,
                true,
                back,
            )));
        }
        list
    }

    fn settings_page(&self, t: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut graphics = div().flex().gap(px(4.));
        for (id, label, renderer) in [
            ("dxvk", "DXVK", Renderer::Dxvk),
            ("sarek", "DXVK Sarek", Renderer::DxvkSarek),
            ("vulkan", "Vulkan", Renderer::Vulkan),
            ("opengl", "OpenGL", Renderer::Opengl),
        ] {
            let on = self.config.renderer == renderer;
            let click = Self::click(cx, move |this, _, _| this.set_renderer(renderer));
            graphics = graphics.child(choice(id, label, on, t, click));
        }
        let mut accents = div().flex().gap(px(2.));
        for (name, colour) in theme::ACCENTS {
            let on = self.config.accent == colour;
            let click = Self::click(cx, move |this, _, _| {
                this.config.accent = colour;
                this.save_config();
            });
            accents = accents.child(swatch(name, colour, on, t, click));
        }
        let accent = match theme::ACCENTS
            .iter()
            .find(|(_, c)| *c == self.config.accent)
        {
            Some((name, _)) => (*name).to_owned(),
            None => self.config.accent.to_string(),
        };
        let bounds = self.wheel.clone();
        let wheel = div()
            .id("wheel")
            .focusable()
            .tab_stop(true)
            .role(Role::ColorWell)
            .aria_label(format!("Colour of Studio: {accent}. Arrow keys change it."))
            .flex_none()
            .rounded_full()
            .border_2()
            .border_color(transparent_black())
            .focus_visible(move |s| s.border_color(t.focus))
            .cursor_crosshair()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.dragging = true;
                    this.pick(e.position, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.drop_colour(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.drop_colour(cx)),
            )
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                let (around, outwards) = match e.keystroke.key.as_str() {
                    "right" => (0.02, 0.),
                    "left" => (-0.02, 0.),
                    "up" => (0., 0.05),
                    "down" => (0., -0.05),
                    _ => return,
                };
                this.config.accent = wheel::nudged(this.config.accent, around, outwards);
                this.save_config();
                cx.stop_propagation();
                cx.notify();
            }))
            .child(wheel::wheel(self.config.accent, move |b| bounds.set(b)));
        let colour = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .pb(px(16.))
            .border_b_1()
            .border_color(t.line)
            .child(
                setting(
                    "Studio's colour",
                    format!("{accent}. Studio takes it the next time it opens."),
                    t,
                )
                .border_0()
                .pb(px(0.))
                .child(accents),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(wheel)
                    .child(wheel::preview(self.config.accent, self.config.panels, t)),
            );
        let mut panels = div().flex().gap(px(4.));
        for (id, label, kind) in [
            ("grey", "Grey", Panels::Grey),
            ("tinted", "Tinted", Panels::Tinted),
            ("black", "Black", Panels::Black),
        ] {
            let on = self.config.panels == kind;
            let click = Self::click(cx, move |this, _, _| {
                this.config.panels = kind;
                this.save_config();
            });
            panels = panels.child(choice(id, label, on, t, click));
        }
        let detail = match self.config.renderer {
            Renderer::Dxvk => "DXVK is the fastest on current graphics cards.",
            Renderer::DxvkSarek => "DXVK Sarek is for older cards that DXVK no longer supports.",
            Renderer::Vulkan => "Studio draws with Vulkan itself. Experimental.",
            Renderer::Opengl => "OpenGL is slower. Use it if Studio's 3D view stays black.",
        };
        let on = self.background == Some(true);
        let flip = Self::click(cx, move |this, _, _| this.set_background(!on));
        let menu = Self::click(cx, |this, _, _| this.integrate());
        let edit = Self::click(cx, |this, _, cx| {
            if !this.store.paths.config_file().exists() {
                this.save_config();
            }
            cx.open_with_system(&this.store.paths.config_file());
        });
        let repair = Self::click(cx, |this, _, _| this.repair());
        let can_repair =
            self.state.current.is_some() && !self.updating && !self.running && !self.opening;

        div()
            .id("settings-page")
            // Here and not on the wheel, so a drag goes on outside it.
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.dragging {
                    this.pick(e.position, cx);
                }
            }))
            .size_full()
            .overflow_y_scroll()
            .px(theme::GUTTER)
            .py(px(16.))
            .flex()
            .flex_col()
            .children(self.trouble(t, cx))
            .children(self.notice.clone().map(|n| div().py(px(12.)).child(n)))
            .child(colour)
            .child(
                setting(
                    "Studio's panels",
                    "For Studio's dark theme. Shows the next time Studio opens.",
                    t,
                )
                .child(panels),
            )
            .child(setting("Graphics", detail, t).child(graphics))
            .child(
                setting(
                    "Update in the background",
                    "Looks for a new Studio every ten minutes, even while this window is closed.",
                    t,
                )
                .child(switch(
                    "background",
                    "Update in the background",
                    on,
                    t,
                    flip,
                )),
            )
            .child(
                setting(
                    "Studio links and files",
                    "Done on the first start. Use this if links open something else.",
                    t,
                )
                .child(button("integrate", "Repair", t, true, menu)),
            )
            .child(
                setting(
                    "Download Studio again",
                    "Use this if Studio is damaged. Your places and settings are kept.",
                    t,
                )
                .child(button("repair", "Download", t, can_repair, repair)),
            )
            .child(
                setting(
                    "More settings",
                    "Fast flags, environment variables, launcher command and your own Wine.",
                    t,
                )
                .child(button("edit", "Edit file", t, true, edit)),
            )
    }

    fn log_page(&self, t: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let lines: Vec<SharedString> = self
            .log
            .iter()
            .filter(|l| !self.only_problems || is_problem(l))
            .cloned()
            .collect();
        let count = lines.len();
        let mono = self.mono.clone();
        let filter = Self::click(cx, |this, _, _| this.only_problems = !this.only_problems);
        let file = Self::click(cx, |this, _, cx| {
            cx.open_with_system(&this.store.paths.log())
        });
        let empty = match (self.log.is_empty(), self.only_problems) {
            (true, _) => "Studio's log appears here once Studio has been opened.",
            _ => "No warnings or errors.",
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .px(theme::GUTTER)
                    .h(px(60.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(switch(
                                "only-problems",
                                "Only warnings and errors",
                                self.only_problems,
                                t,
                                filter,
                            ))
                            .child("Only warnings and errors"),
                    )
                    .child(button(
                        "open-log",
                        "Open file",
                        t,
                        !self.log.is_empty(),
                        file,
                    )),
            )
            .map(|page| {
                if count == 0 {
                    return page.child(div().px(theme::GUTTER).text_color(t.quiet).child(empty));
                }
                page.child(
                    uniform_list("log", count, move |range, _, _| {
                        range
                            .map(|i| {
                                let line = lines[i].clone();
                                div()
                                    .px(theme::GUTTER)
                                    .whitespace_nowrap()
                                    .when(is_problem(&line), |d| d.text_color(t.problem))
                                    .child(line)
                            })
                            .collect()
                    })
                    .track_scroll(&self.log_scroll)
                    .flex_1()
                    .pb(px(16.))
                    .font_family(mono)
                    .text_size(theme::SMALL)
                    .line_height(px(20.)),
                )
            })
    }
}

trait TabList {
    fn role_tabs(self) -> gpui::Stateful<gpui::Div>;
}

impl TabList for gpui::Div {
    fn role_tabs(self) -> gpui::Stateful<gpui::Div> {
        self.id("tabs").role(Role::TabList)
    }
}

impl Render for ReStudio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::new();
        let page = match self.page {
            Page::Opening => self.opening_page(t, window, cx).into_any_element(),
            Page::Studio => self.studio_page(t, cx).into_any_element(),
            Page::Settings => self.settings_page(t, cx).into_any_element(),
            Page::Log => self.log_page(t, cx).into_any_element(),
        };
        div()
            .id("restudio")
            .role(Role::Application)
            .track_focus(&self.focus)
            .on_action(|_: &Next, window, cx| window.focus_next(cx))
            .on_action(|_: &Back, window, cx| window.focus_prev(cx))
            .on_action(|_: &Close, window, _| window.remove_window())
            .on_action(cx.listener(|this, _: &ShowStudio, _, cx| this.show(Page::Studio, cx)))
            .on_action(cx.listener(|this, _: &ShowSettings, _, cx| this.show(Page::Settings, cx)))
            .on_action(cx.listener(|this, _: &ShowLog, _, cx| this.show(Page::Log, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(t.ground)
            .text_color(t.text)
            .font_family(theme::FONT)
            .text_size(theme::TEXT)
            .line_height(px(22.))
            .when(self.page != Page::Opening, |d| {
                d.child(self.bar(window, t, cx))
            })
            .child(div().flex_1().min_h_0().child(page))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_split_after_the_part_people_know() {
        assert_eq!(split_version("0.751.0.7511605"), ("0.751", ".0.7511605"));
        assert_eq!(split_version("1"), ("1", ""));
    }

    #[test]
    fn amounts_and_ages_read_naturally() {
        assert_eq!(amount(407), "407 B");
        assert_eq!(amount(17_907_713), "17.9 MB");
        assert_eq!(amount(470_000_000), "470 MB");
        assert_eq!(ago(30), "just now");
        assert_eq!(ago(300), "5 minutes ago");
    }

    #[test]
    fn only_real_problems_count_as_problems() {
        assert!(is_problem("Error: [FLog::X] y"));
        assert!(is_problem("0024:err:vulkan:init failed"));
        assert!(!is_problem("[FLog::X] no Error: here"));
    }
}
