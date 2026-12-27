#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desktop;
mod frame;
mod input;
mod model;
mod ui;
mod update;

use input::{Hook, HookMode};
use model::{CONFIG_NAME, Config, Playback, Recording};
use std::{
    path::PathBuf,
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
use tray_icon::{
    Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};
use winit::{event_loop::EventLoopProxy, window::Window};

// The title bar paints its own background. Windows uses the complete badge
// embedded by winresource::set_icon in build.rs.
const CURSOR_MARK: &[u8] = include_bytes!("../assets/cursor.ico");
const WINDOWS_ICON_ID: u16 = 1;
const DAY: Duration = Duration::from_secs(86_400);

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Scripts,
    Settings,
    Help,
}

enum Event {
    Show,
    StopRecord,
    StopPlay,
    Quit,
    Recorded(Recording),
    Round(u64, u64),
    Played(std::io::Result<()>),
    Checked(Result<Option<update::Release>, String>, bool),
    Downloaded(Result<update::PreparedUpdate, String>),
}

enum Mode {
    Idle,
    Recording(Hook),
    Playing(mpsc::Sender<()>),
}

#[derive(Clone)]
struct Events(EventLoopProxy<Event>);

impl Events {
    fn send(&self, event: Event) {
        let _ = self.0.send_event(event);
    }
}

struct App {
    config_path: PathBuf,
    config: Config,
    saved: Config,
    actions: Arc<Recording>,
    active_path: Option<PathBuf>,
    brand_icon: egui::TextureHandle,
    mode: Mode,
    tab: Tab,
    tx: Events,
    window: Rc<Window>,
    tray: TrayIcon,
    stop_record: MenuItem,
    stop_play: MenuItem,
    hidden: bool,
    quitting: bool,
    status: String,
    error: bool,
    next_check: Instant,
    checking: bool,
    pending_release: Option<update::Release>,
    downloading: bool,
    prepared: Option<update::PreparedUpdate>,
}

impl App {
    fn new(
        ctx: &egui::Context,
        window: Rc<Window>,
        rgba: image::RgbaImage,
        proxy: EventLoopProxy<Event>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        ui::configure_style(ctx);
        let brand_icon = ctx.load_texture(
            "AutoClickTool icon",
            egui::ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        let tx = Events(proxy);
        let menu = Menu::new();
        let show = MenuItem::with_id("show", "Hiển thị", true, None);
        let stop_record = MenuItem::with_id("stop-record", "Dừng ghi (F12)", false, None);
        let stop_play = MenuItem::with_id("stop-play", "Dừng chạy (F11)", false, None);
        let quit = MenuItem::with_id("quit", "Thoát", true, None);
        menu.append_items(&[&show, &stop_record, &stop_play, &quit])?;
        let side = (16.0 * window.scale_factor()).round() as u32;
        let icon = Icon::from_resource(WINDOWS_ICON_ID, Some((side, side)))?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_icon(icon)
            .with_tooltip("AutoClickTool")
            .with_menu_on_left_click(false)
            .build()?;
        tray.set_visible(false)?;

        let events = tx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = match event.id.0.as_str() {
                "show" => Event::Show,
                "stop-record" => Event::StopRecord,
                "stop-play" => Event::StopPlay,
                "quit" => Event::Quit,
                _ => return,
            };
            events.send(action);
        }));
        let events = tx.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if matches!(
                event,
                TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            ) {
                events.send(Event::Show);
            }
        }));
        let config_path = std::env::current_exe()?.with_file_name(CONFIG_NAME);
        let (config, status, error) = match Config::load(&config_path) {
            Ok(config) => (config, "Sẵn sàng".to_owned(), false),
            Err(error) => (
                Config::default(),
                format!("Không đọc được cấu hình: {error}"),
                true,
            ),
        };
        Ok(Self {
            config_path,
            saved: config.clone(),
            config,
            actions: Arc::new(Recording::default()),
            active_path: None,
            brand_icon,
            mode: Mode::Idle,
            tab: Tab::Scripts,
            tx,
            window,
            tray,
            stop_record,
            stop_play,
            hidden: false,
            quitting: false,
            status,
            error,
            next_check: Instant::now() + Duration::from_secs(10),
            checking: false,
            pending_release: None,
            downloading: false,
            prepared: None,
        })
    }

    fn status(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.error = error;
    }

    fn save_config(&mut self) {
        if self.config == self.saved {
            return;
        }
        match self.config.save(&self.config_path) {
            Ok(()) => self.saved = self.config.clone(),
            Err(error) => self.status(format!("Không lưu được cấu hình: {error}"), true),
        }
    }

    fn hide(&mut self) -> bool {
        if let Err(error) = self.tray.set_visible(true) {
            self.status(format!("Không mở được biểu tượng khay: {error}"), true);
            return false;
        }
        self.hidden = true;
        self.window.set_visible(false);
        true
    }

    fn show(&mut self) {
        self.hidden = false;
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.focus_window();
        if matches!(self.mode, Mode::Idle) {
            let _ = self.tray.set_visible(false);
        }
    }

    fn record(&mut self) {
        let mode = HookMode::Record {
            moves: self.config.record_move,
            scroll: self.config.record_scroll,
        };
        if !self.hide() {
            return;
        }
        let events = self.tx.clone();
        match Hook::start(mode, move |actions| events.send(Event::Recorded(actions))) {
            Ok(hook) => {
                self.mode = Mode::Recording(hook);
                self.stop_record.set_enabled(true);
                self.status("Đang ghi · F12 để dừng", false);
            }
            Err(error) => {
                self.status(format!("Không bắt đầu ghi được: {error}"), true);
                self.show();
            }
        }
    }

    fn play(&mut self) {
        let settings = match Playback::try_from(&self.config) {
            Ok(settings) => settings,
            Err(error) => return self.status(error, true),
        };
        if !self.hide() {
            return;
        }
        let (cancel, stop) = mpsc::channel();
        let hook = match Hook::start(HookMode::Play(cancel.clone()), |_| {}) {
            Ok(hook) => hook,
            Err(error) => {
                self.status(format!("Không đăng ký được F11: {error}"), true);
                self.show();
                return;
            }
        };
        self.mode = Mode::Playing(cancel);
        self.stop_play.set_enabled(true);
        let count = settings.loops;
        self.status(
            format!(
                "Sẽ chạy sau {} giây · F11 để dừng",
                settings.pre_delay.as_secs_f64()
            ),
            false,
        );
        let actions = self.actions.clone();
        let events = self.tx.clone();
        thread::spawn(move || {
            let mut last_report = None;
            let result = input::play(actions, settings, stop, |round| {
                let now = Instant::now();
                if last_report.is_none_or(|last| now - last >= Duration::from_millis(200)) {
                    last_report = Some(now);
                    events.send(Event::Round(round, count));
                }
            });
            hook.stop();
            events.send(Event::Played(result));
        });
    }

    fn stop_active(&self) {
        match &self.mode {
            Mode::Recording(hook) => hook.stop(),
            Mode::Playing(cancel) => {
                let _ = cancel.send(());
            }
            Mode::Idle => {}
        }
    }

    fn check_updates(&mut self, manual: bool) {
        if self.checking
            || self.downloading
            || self.pending_release.is_some()
            || self.prepared.is_some()
        {
            return;
        }
        self.checking = true;
        self.next_check = Instant::now() + DAY;
        if manual {
            self.status("Đang kiểm tra cập nhật…", false);
        }
        let tx = self.tx.clone();
        thread::spawn(move || {
            tx.send(Event::Checked(
                update::check().map_err(|error| error.to_string()),
                manual,
            ))
        });
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Show => self.show(),
            Event::StopRecord if matches!(self.mode, Mode::Recording(_)) => self.stop_active(),
            Event::StopPlay if matches!(self.mode, Mode::Playing(_)) => self.stop_active(),
            Event::Quit => {
                self.quitting = true;
                self.stop_active();
            }
            Event::Recorded(actions) => {
                if !actions.is_empty() {
                    self.status(format!("Đã ghi {} hành động", actions.len()), false);
                    self.actions = Arc::new(actions);
                    self.active_path = None;
                } else {
                    self.status("Phiên ghi chưa có thao tác.", false);
                }
                self.mode = Mode::Idle;
                self.stop_record.set_enabled(false);
                if !self.quitting {
                    self.show();
                }
            }
            Event::Round(round, count) => {
                let total = if count == 0 {
                    "vô hạn".into()
                } else {
                    count.to_string()
                };
                self.status(
                    format!("Đang chạy vòng {round}/{total} · F11 để dừng"),
                    false,
                );
            }
            Event::Played(result) => {
                self.mode = Mode::Idle;
                self.stop_play.set_enabled(false);
                match result {
                    Ok(()) => self.status("Đã kết thúc phát kịch bản.", false),
                    Err(error) => self.status(format!("Đã dừng phát: {error}"), true),
                }
                if !self.quitting {
                    self.show();
                }
            }
            Event::Checked(result, manual) => {
                self.checking = false;
                match result {
                    Ok(Some(release)) => {
                        self.status(format!("Có phiên bản {}.", release.tag_name), false);
                        self.pending_release = Some(release);
                    }
                    Ok(None) if manual => self.status(
                        format!("Bạn đang dùng bản mới nhất ({})", update::VERSION),
                        false,
                    ),
                    Err(error) if manual => {
                        self.status(format!("Kiểm tra cập nhật thất bại: {error}"), true)
                    }
                    _ => {}
                }
            }
            Event::Downloaded(result) => {
                self.downloading = false;
                match result {
                    Ok(update) => self.prepared = Some(update),
                    Err(error) => self.status(format!("Không tải được bản mới: {error}"), true),
                }
            }
            _ => {}
        }
    }

    fn offer_update(&mut self, ctx: &egui::Context) {
        let Some(release) = &self.pending_release else {
            return;
        };
        if !matches!(self.mode, Mode::Idle) || self.hidden {
            return;
        }
        let mut choice = None;
        egui::Window::new("Có bản cập nhật")
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .title_bar(false)
            .frame(
                egui::Frame::window(&ctx.style())
                    .inner_margin(20)
                    .corner_radius(12),
            )
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_width(264.0);
                ui.vertical_centered(|ui| {
                    ui.heading("Có bản cập nhật");
                    ui.weak(format!("AutoClickTool {} đã sẵn sàng.", release.tag_name));
                });
                ui.add_space(8.0);
                ui.columns_const(|[install, later]| {
                    if install
                        .add_sized(
                            [install.available_width(), 34.0],
                            ui::secondary("Tải và cài đặt"),
                        )
                        .clicked()
                    {
                        choice = Some(true);
                    }
                    if later
                        .add_sized([later.available_width(), 34.0], ui::secondary("Để sau"))
                        .clicked()
                    {
                        choice = Some(false);
                    }
                });
            });
        if let Some(choice) = choice {
            let release = self.pending_release.take().unwrap();
            if choice {
                self.status(format!("Đang tải {}…", release.tag_name), false);
                self.downloading = true;
                let tx = self.tx.clone();
                thread::spawn(move || tx.send(Event::Downloaded(update::download(&release))));
            }
        }
    }
}

impl App {
    fn background(&mut self) -> bool {
        if matches!(self.mode, Mode::Idle) {
            if let Some(update) = self.prepared.take() {
                self.save_config();
                match update.launch() {
                    Ok(()) => self.quitting = true,
                    Err(error) => self.status(format!("Không cài được bản mới: {error}"), true),
                }
            }
            if self.quitting {
                self.save_config();
                return false;
            }
        }
        if self
            .update_deadline()
            .is_some_and(|time| Instant::now() >= time)
        {
            self.check_updates(false);
        }
        true
    }

    fn update_deadline(&self) -> Option<Instant> {
        (self.config.auto_update
            && !self.checking
            && !self.downloading
            && self.pending_release.is_none()
            && self.prepared.is_none())
        .then_some(self.next_check)
    }

    fn render(&mut self, ctx: &egui::Context) {
        self.draw(ctx);
        self.offer_update(ctx);
        if !ctx.wants_keyboard_input() {
            self.save_config();
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.stop_active();
    }
}

fn main() {
    let result = image::load_from_memory_with_format(CURSOR_MARK, image::ImageFormat::Ico)
        .map_err(Into::into)
        .and_then(|image| desktop::run(image.into_rgba8()));
    if let Err(error) = result {
        rfd::MessageDialog::new()
            .set_title("AutoClickTool")
            .set_description(format!("Không mở được ứng dụng: {error}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}
