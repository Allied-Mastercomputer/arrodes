//! The trial window: plain buttons that try each risky part on a real machine and write down what happened.

mod journal;
mod pick;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use arrodes_core::area::Area;
use arrodes_windows::record::{Plan, Recording};
use arrodes_windows::{clip, input, monitor, still};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Disableable, Selectable, Theme, ThemeMode};
use gpui_kit::{
    div, px, size, AnyWindowHandle, AppContext, Bounds, Context, DisplayId, IntoElement, ParentElement, Render,
    RenderImage, Styled, TaskExt, Window, WindowBounds, WindowKind, WindowOptions,
};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use journal::Journal;
use pick::{Picked, Picker};

/// How often hotkeys and the running recording are looked at.
const TICK: Duration = Duration::from_millis(50);

pub fn run() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        let bounds = Bounds::centered(None, size(px(560.), px(640.)), cx);
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..WindowOptions::default() };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(Trial::new)).detach_and_log_err(cx);
    });
}

/// What a picked area is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Picture,
    Video,
}

struct Trial {
    journal: Journal,
    microphone: bool,
    system_sound: bool,
    keys: bool,
    clicks: bool,
    recording: Option<Recording>,
    picking: Option<Purpose>,
    picked: Rc<RefCell<Picked>>,
    overlays: Vec<AnyWindowHandle>,
    desktop: Option<Arc<still::Shot>>,
    hotkeys: Option<Hotkeys>,
    _tray: Option<TrayIcon>,
}

struct Hotkeys {
    _manager: GlobalHotKeyManager,
    picture: HotKey,
    video: HotKey,
}

impl Hotkeys {
    fn register() -> anyhow::Result<Self> {
        let manager = GlobalHotKeyManager::new()?;
        let picture: HotKey = "ctrl+shift+Digit1".parse()?;
        let video: HotKey = "ctrl+shift+Digit2".parse()?;
        manager.register(picture)?;
        manager.register(video)?;
        Ok(Self { _manager: manager, picture, video })
    }
}

fn tray() -> anyhow::Result<TrayIcon> {
    let red = [217, 32, 39, 255].repeat(16 * 16);
    Ok(TrayIconBuilder::new().with_tooltip("Arrodes").with_icon(Icon::from_rgba(red, 16, 16)?).build()?)
}

impl Trial {
    fn new(cx: &mut Context<'_, Self>) -> Self {
        let mut journal = Journal::open();
        journal.say(format!("Arrodes {}", env!("CARGO_PKG_VERSION")));
        for (i, m) in monitor::all().iter().enumerate() {
            let (a, primary) = (m.area, if m.primary { ", chính" } else { "" });
            journal.say(format!(
                "Màn {}: {} × {} tại ({}, {}), {:.0}%{primary}",
                i + 1,
                a.width,
                a.height,
                a.left,
                a.top,
                m.scale * 100.
            ));
        }
        let hotkeys = journal.check("phím tắt", Hotkeys::register());
        let tray = journal.check("biểu tượng ở khay", tray());
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(TICK).await;
            if this.update(cx, |trial, cx| trial.tick(cx)).is_err() {
                break;
            }
        })
        .detach();
        Self {
            journal,
            microphone: true,
            system_sound: true,
            keys: true,
            clicks: true,
            recording: None,
            picking: None,
            picked: Rc::default(),
            overlays: Vec::new(),
            desktop: None,
            hotkeys,
            _tray: tray,
        }
    }

    fn tick(&mut self, cx: &mut Context<'_, Self>) {
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            let Some(hotkeys) = self.hotkeys.as_ref().filter(|_| event.state == HotKeyState::Pressed) else { continue };
            if event.id == hotkeys.picture.id() {
                self.pick(Purpose::Picture, cx);
            } else if event.id == hotkeys.video.id() {
                if self.recording.is_some() {
                    self.stop(cx);
                } else {
                    self.pick(Purpose::Video, cx);
                }
            }
        }
        if self.picking.is_some() && input::escape_is_down() {
            *self.picked.borrow_mut() = Picked::Cancelled;
        }
        let picked = std::mem::take(&mut *self.picked.borrow_mut());
        match picked {
            Picked::Nothing => {}
            Picked::Cancelled => {
                self.close_overlays(cx);
                self.journal.say("Đã hủy chọn vùng");
            }
            Picked::Area(area) => {
                let purpose = self.picking;
                let desktop = self.desktop.take();
                self.close_overlays(cx);
                match purpose {
                    Some(Purpose::Picture) => self.keep_picture(desktop.as_deref(), area),
                    Some(Purpose::Video) => self.record(area),
                    None => {}
                }
            }
        }
        if self.recording.as_ref().is_some_and(Recording::has_ended) {
            self.journal.say("Quay tự dừng (rút màn hình hoặc lỗi), đang giữ phần đã quay");
            self.stop(cx);
        }
        cx.notify();
    }

    /// Freezes every monitor and lets the person drag an area on any of them.
    fn pick(&mut self, purpose: Purpose, cx: &mut Context<'_, Self>) {
        if self.picking.is_some() || self.recording.is_some() {
            return;
        }
        let monitors = monitor::all();
        let Some(desktop) = monitor::desktop(&monitors) else { return };
        let taken = still::capture(desktop, purpose == Purpose::Picture);
        let Some(shot) = self.journal.check("chụp toàn bộ màn hình", taken) else { return };
        self.picking = Some(purpose);
        for m in monitors {
            let Some(part) = self.journal.check("cắt ảnh theo màn hình", shot.crop(m.area)) else { continue };
            let Some(pixels) = image::RgbaImage::from_raw(m.area.width, m.area.height, part.bgra) else { continue };
            let picture = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
            let id = DisplayId::new(m.handle.cast_unsigned() as u64);
            let Some(bounds) = cx.displays().iter().find(|d| d.id() == id).map(|d| d.bounds()) else {
                self.journal.say(format!("GPUI không thấy màn hình tại ({}, {})", m.area.left, m.area.top));
                continue;
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                display_id: Some(id),
                titlebar: None,
                kind: WindowKind::PopUp,
                is_movable: false,
                is_resizable: false,
                ..WindowOptions::default()
            };
            let answer = self.picked.clone();
            let opening = gpui_kit::open_window(options, cx, move |window, cx| {
                let scale = window.scale_factor();
                cx.new(|_| Picker::new(m, scale, picture, answer))
            });
            cx.spawn(async move |this, cx| {
                let opened = opening.await;
                this.update(cx, |trial, cx| match opened {
                    Ok((window, _)) if trial.picking.is_some() => trial.overlays.push(window),
                    Ok((window, _)) => close(window, cx),
                    Err(error) => trial.journal.say(format!("LỖI mở lớp chọn vùng: {error}")),
                })
            })
            .detach_and_log_err(cx);
        }
        self.desktop = Some(Arc::new(shot));
    }

    fn close_overlays(&mut self, cx: &mut Context<'_, Self>) {
        self.picking = None;
        self.desktop = None;
        for window in self.overlays.drain(..) {
            close(window, cx);
        }
    }

    fn keep_picture(&mut self, desktop: Option<&still::Shot>, area: Area) {
        let Some(shot) = desktop.and_then(|d| self.journal.check("cắt ảnh", d.crop(area))) else { return };
        if self.journal.check("chép ảnh", clip::picture(&shot)).is_some() {
            let Area { left, top, width, height } = shot.area;
            self.journal.say(format!("Đã chép ảnh {width} × {height} tại ({left}, {top}). Ctrl + V để dán"));
        }
        let path = self.journal.file("png");
        if self.journal.check("lưu ảnh", shot.save(&path)).is_some() {
            self.journal.say(format!("Đã lưu {}", path.display()));
        }
    }

    fn record(&mut self, area: Area) {
        let middle = (area.left + area.width.cast_signed() / 2, area.top + area.height.cast_signed() / 2);
        let point = Area { left: middle.0, top: middle.1, width: 1, height: 1 };
        let Some(monitor) = monitor::all().into_iter().find(|m| point.within(m.area).is_some()) else { return };
        let plan = Plan {
            monitor,
            area,
            path: self.journal.file("mp4"),
            fps: 30,
            video_bps: 4_000_000,
            microphone: self.microphone,
            system_sound: self.system_sound,
            keys: self.keys,
            clicks: self.clicks,
        };
        self.recording = self.journal.check("bắt đầu quay", Recording::start(plan));
        if self.recording.is_some() {
            self.journal.say("Đang quay. Bấm Dừng hoặc Ctrl + Shift + 2");
        }
    }

    fn stop(&mut self, cx: &mut Context<'_, Self>) {
        let Some(recording) = self.recording.take() else { return };
        self.journal.say("Đang đóng file video…");
        let closing = cx.background_executor().spawn(async move { recording.stop() });
        cx.spawn(async move |this, cx| {
            let ended = closing.await;
            this.update(cx, |trial, _| {
                let Some(report) = trial.journal.check("đóng file video", ended) else { return };
                let megabytes = std::fs::metadata(&report.path).map_or(0, |file| file.len() / 100_000);
                trial.journal.say(format!(
                    "Đã quay {:.1} giây, {} hình, {},{} MB: {}",
                    report.length.as_secs_f32(),
                    report.frames,
                    megabytes / 10,
                    megabytes % 10,
                    report.path.display()
                ));
                for problem in report.problems {
                    trial.journal.say(format!("LỖI khi quay: {problem}"));
                }
                if trial.journal.check("chép file video", clip::file(&report.path)).is_some() {
                    trial.journal.say("Đã chép video. Ctrl + V vào Discord để gửi");
                }
            })
        })
        .detach_and_log_err(cx);
    }
}

fn close<T>(window: AnyWindowHandle, cx: &mut Context<'_, T>) {
    let _ = cx.update_window(window, |_, window, _| window.remove_window());
}

impl Render for Trial {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let length = self.recording.as_ref().map(|r| r.length().as_secs());
        let label = length.map_or_else(|| "Quay vùng".to_owned(), |s| format!("Dừng  {:02}:{:02}", s / 60, s % 60));
        let busy = length.is_some();
        let switches = div()
            .flex()
            .gap_2()
            .child(switch("mic", "Micro", self.microphone, busy, cx, |t| &mut t.microphone))
            .child(switch("sound", "Tiếng máy", self.system_sound, busy, cx, |t| &mut t.system_sound))
            .child(switch("keys", "Phím", self.keys, busy, cx, |t| &mut t.keys))
            .child(switch("clicks", "Click", self.clicks, busy, cx, |t| &mut t.clicks));
        let actions = div()
            .flex()
            .gap_2()
            .child(
                Button::new("picture")
                    .label("Chụp vùng")
                    .disabled(busy)
                    .on_click(cx.listener(|t, _, _, cx| t.pick(Purpose::Picture, cx))),
            )
            .child(Button::new("video").danger().label(label).on_click(cx.listener(|t, _, _, cx| {
                if t.recording.is_some() {
                    t.stop(cx);
                } else {
                    t.pick(Purpose::Video, cx);
                }
            })));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child("Bản thử. Ctrl + Shift + 1: chụp, Ctrl + Shift + 2: quay và dừng, Esc: hủy")
            .child(switches)
            .child(actions)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_sm()
                    .children(self.journal.recent().map(|line| div().child(line.to_owned())).collect::<Vec<_>>()),
            )
    }
}

fn switch(
    id: &'static str,
    label: &'static str,
    on: bool,
    locked: bool,
    cx: &mut Context<'_, Trial>,
    field: fn(&mut Trial) -> &mut bool,
) -> Button {
    Button::new(id).label(label).selected(on).disabled(locked).on_click(cx.listener(move |trial, _, _, cx| {
        let value = field(trial);
        *value = !*value;
        cx.notify();
    }))
}

/// The folder the trial writes to, on the person's desktop so it is easy to find and send.
fn folder() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map_or_else(std::env::temp_dir, PathBuf::from);
    let desktop = home.join("Desktop");
    if desktop.is_dir() { desktop } else { home }.join("Arrodes")
}
