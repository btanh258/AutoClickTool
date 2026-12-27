use crate::{App, Mode, Tab, frame, model, update};
use egui::{
    self, Align, Button, Color32, FontId, Frame, Label, Layout, Margin, RichText, Stroke, TextEdit,
    TextStyle, Theme, Ui, Vec2, Visuals, vec2,
};
use std::{path::Path, sync::Arc};

#[derive(Clone, Copy)]
struct Palette {
    canvas: Color32,
    surface: Color32,
    field: Color32,
    ink: Color32,
    muted: Color32,
    line: Color32,
    hover: Color32,
    selection: Color32,
    accent: Color32,
    primary: Color32,
    primary_hover: Color32,
    on_primary: Color32,
    icon_bg: Color32,
    chrome: Color32,
}

impl Palette {
    fn new(dark: bool) -> Self {
        let hex = |rgb: u32| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        let [
            canvas,
            surface,
            field,
            ink,
            muted,
            line,
            hover,
            selection,
            accent,
            primary,
            primary_hover,
        ] = if dark {
            [
                0x1b1b1d, 0x252527, 0x1a1a1c, 0xf4f4f5, 0xbababc, 0x414144, 0x333335, 0x424245,
                0xf0f0f1, 0xededee, 0xffffff,
            ]
        } else {
            [
                0xf3f6f5, 0xffffff, 0xf7f9f8, 0x142724, 0x4b625e, 0xd7e3df, 0xeaf2ef, 0xddeee8,
                0x105847, 0x145d4b, 0x0e4d3d,
            ]
        }
        .map(hex);
        Self {
            canvas,
            surface,
            field,
            ink,
            muted,
            line,
            hover,
            selection,
            accent,
            primary,
            primary_hover,
            on_primary: if dark { canvas } else { Color32::WHITE },
            icon_bg: if dark { primary } else { hex(0xdceee8) },
            chrome: if dark { canvas } else { surface },
        }
    }

    fn card(self) -> Frame {
        Frame::new()
            .fill(self.surface)
            .stroke(Stroke::new(1.0_f32, self.line))
            .corner_radius(12)
            .inner_margin(Margin::same(16))
    }
}

pub fn configure_style(ctx: &egui::Context) {
    if let Some(windows) = std::env::var_os("WINDIR") {
        let fonts_dir = Path::new(&windows).join("Fonts");
        let mut fonts = egui::FontDefinitions::default();
        if let Ok(bytes) = std::fs::read(fonts_dir.join("segoeui.ttf")) {
            fonts.font_data.insert(
                "Segoe UI".into(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "Segoe UI".into());
        }
        let mut semibold = fonts.families[&egui::FontFamily::Proportional].clone();
        if let Ok(bytes) = std::fs::read(fonts_dir.join("seguisb.ttf")) {
            fonts.font_data.insert(
                "Segoe UI Semibold".into(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            semibold.insert(0, "Segoe UI Semibold".into());
        }
        fonts
            .families
            .insert(egui::FontFamily::Name("Semibold".into()), semibold);
        ctx.set_fonts(fonts);
    }

    for theme in [Theme::Light, Theme::Dark] {
        let dark = theme == Theme::Dark;
        let p = Palette::new(dark);
        let mut style = (*ctx.style_of(theme)).clone();
        let mut visuals = if dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = p.canvas;
        visuals.window_fill = p.surface;
        visuals.extreme_bg_color = p.field;
        visuals.text_edit_bg_color = Some(p.field);
        visuals.weak_text_color = Some(p.muted);
        visuals.hyperlink_color = p.accent;
        visuals.selection.bg_fill = p.selection;
        visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
        if dark {
            visuals.text_cursor.stroke.color = p.ink;
            visuals.window_stroke.color = p.line;
            visuals.error_fg_color = Color32::from_rgb(255, 145, 140);
        }
        for widget in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::same(7);
            widget.bg_fill = p.surface;
            widget.weak_bg_fill = p.surface;
            widget.bg_stroke = Stroke::new(1.0_f32, p.line);
            widget.fg_stroke.color = p.ink;
        }
        visuals.widgets.hovered.bg_fill = p.hover;
        visuals.widgets.hovered.weak_bg_fill = p.hover;
        visuals.widgets.active.weak_bg_fill = p.selection;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
        visuals.widgets.open.weak_bg_fill = p.selection;
        style.visuals = visuals;
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 5.0);
        style.spacing.interact_size.y = 30.0;
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(22.0));
        ctx.set_style_of(theme, style);
    }
}

const ROW_HEIGHT: f32 = 34.0;
const FIELD_PADDING: i8 = 12;

pub(crate) fn secondary(text: &str) -> Button<'_> {
    Button::new(text).min_size(vec2(0.0, ROW_HEIGHT))
}

fn input_field(value: &mut String) -> TextEdit<'_> {
    TextEdit::singleline(value)
        .desired_width(f32::INFINITY)
        .margin(Margin::symmetric(FIELD_PADDING, 5))
        .vertical_align(Align::Center)
}

fn script_name(ui: &mut Ui, name: &mut String, width: f32) {
    let id = ui.make_persistent_id("name");
    let mut preview = |ui: &Ui, text: &dyn egui::TextBuffer, width: f32| {
        egui::WidgetText::from(text.as_str()).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            width,
            TextStyle::Body,
        )
    };
    let mut field = input_field(name).id(id).hint_text("Tên ô");
    // Keep the native scrolling editor and its full cursor range while typing.
    if !ui.memory(|memory| memory.has_focus(id)) {
        field = field.layouter(&mut preview);
    }
    ui.add_sized([width, ROW_HEIGHT], field).on_hover_ui(|ui| {
        if !name.is_empty() {
            ui.label(name.as_str());
        }
        ui.weak("Bấm để đổi tên ô");
    });
}

fn playback_number(ui: &mut Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.add(input_field(value).min_size(vec2(0.0, ui.spacing().interact_size.y)));
}

fn keycap(ui: &mut Ui, p: Palette, key: &str) {
    Frame::new()
        .fill(p.field)
        .stroke(Stroke::new(1.0_f32, p.line))
        .corner_radius(5)
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(key).monospace().size(11.0).color(p.muted));
        });
}

fn heading(text: &str, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, egui::FontFamily::Name("Semibold".into())))
}

struct ScriptColumns {
    name: f32,
    file: f32,
    gap: f32,
}

impl ScriptColumns {
    const CHOOSE: f32 = 94.0;
    const LOAD: f32 = 48.0;
    const BUTTON_GAP: f32 = 8.0;

    fn new(width: f32) -> Self {
        let gap = if width < 480.0 { 10.0 } else { 16.0 };
        let name = (width * 0.23).round().clamp(116.0, 200.0);
        let actions = Self::CHOOSE + Self::BUTTON_GAP + Self::LOAD;
        let file = (width - name - actions - gap * 2.0).max(0.0);
        Self { name, file, gap }
    }
}

#[derive(Clone, Copy)]
enum WindowControl {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl WindowControl {
    fn clicked(self, ui: &mut Ui, bar: egui::Rect, p: Palette) -> bool {
        let (index, label) = match self {
            Self::Minimize => (2, "Thu nhỏ về khay hệ thống"),
            Self::Maximize => (1, "Phóng to"),
            Self::Restore => (1, "Khôi phục kích thước"),
            Self::Close => (0, "Đóng về khay hệ thống"),
        };
        let target = egui::Rect::from_min_size(
            bar.right_top() - vec2((index + 1) as f32 * frame::BUTTON_WIDTH, 0.0),
            vec2(frame::BUTTON_WIDTH, bar.height()),
        );
        let response = ui.interact(target, ui.id().with(index), egui::Sense::click());
        let rect = target.shrink2(vec2(3.0, 9.0));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let painter = ui.painter();
        let mut ink = p.ink;
        if response.hovered() || response.has_focus() {
            let fill = if matches!(self, Self::Close) {
                ink = Color32::WHITE;
                Color32::from_rgb(0xc4, 0x2b, 0x36)
            } else if response.is_pointer_button_down_on() {
                p.selection
            } else {
                p.hover
            };
            painter.rect_filled(rect, 7.0, fill);
            if response.has_focus() {
                painter.rect_stroke(
                    rect,
                    7.0,
                    Stroke::new(1.0_f32, ink),
                    egui::StrokeKind::Inside,
                );
            }
        }
        let center = rect.center();
        let glyph = egui::Rect::from_center_size(center, Vec2::splat(10.0));
        let stroke = Stroke::new(1.25_f32, ink);
        match self {
            Self::Minimize => {
                painter.line_segment([glyph.left_center(), glyph.right_center()], stroke);
            }
            Self::Maximize => {
                painter.rect_stroke(glyph, 0.0, stroke, egui::StrokeKind::Middle);
            }
            Self::Restore => {
                let front = glyph.translate(vec2(-1.0, 1.0));
                let back = glyph.translate(vec2(1.0, -1.0));
                painter.line_segment([back.left_top(), back.right_top()], stroke);
                painter.line_segment([back.right_top(), back.right_bottom()], stroke);
                painter.rect_stroke(front, 0.0, stroke, egui::StrokeKind::Middle);
            }
            Self::Close => {
                painter.line_segment([glyph.left_top(), glyph.right_bottom()], stroke);
                painter.line_segment([glyph.right_top(), glyph.left_bottom()], stroke);
            }
        }
        response.on_hover_text(label).clicked()
    }
}

impl App {
    pub(crate) fn draw(&mut self, ctx: &egui::Context) {
        let p = Palette::new(ctx.style().visuals.dark_mode);
        let wide = ctx.content_rect().width() >= 660.0;
        egui::TopBottomPanel::top("brand")
            .frame(Frame::new().fill(p.chrome))
            .show(ctx, |ui| {
                let (bar, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), frame::HEIGHT),
                    egui::Sense::hover(),
                );
                let icon = egui::Rect::from_center_size(
                    egui::pos2(bar.left() + 32.0, bar.center().y),
                    Vec2::splat(32.0),
                );
                let painter = ui.painter();
                painter.rect_filled(icon, 9.0, p.icon_bg);
                painter.image(
                    self.brand_icon.id(),
                    icon.shrink(6.0),
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                let name = painter.text(
                    icon.right_center() + vec2(10.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    "AutoClickTool",
                    FontId::new(19.0, egui::FontFamily::Name("Semibold".into())),
                    p.ink,
                );
                if bar.right() - 3.0 * frame::BUTTON_WIDTH - name.right() > 68.0 {
                    painter.text(
                        name.right_center() + vec2(10.0, 1.0),
                        egui::Align2::LEFT_CENTER,
                        format!("v{}", update::VERSION),
                        FontId::proportional(13.0),
                        p.muted,
                    );
                }

                let maximized = self.window.is_maximized();
                let resize = if maximized {
                    WindowControl::Restore
                } else {
                    WindowControl::Maximize
                };
                if WindowControl::Minimize.clicked(ui, bar, p) {
                    self.window.set_minimized(true);
                }
                if resize.clicked(ui, bar, p) {
                    self.window.set_maximized(!maximized);
                }
                if WindowControl::Close.clicked(ui, bar, p) {
                    self.save_config();
                    self.hide();
                }
                if !wide {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        self.navigation(ui, false);
                    });
                    ui.add_space(4.0);
                }
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.min_rect().bottom() - 0.5,
                    Stroke::new(1.0_f32, p.line),
                );
            });

        egui::TopBottomPanel::bottom("commands")
            .frame(
                Frame::new()
                    .fill(p.chrome)
                    .stroke(Stroke::new(1.0_f32, p.line))
                    .inner_margin(Margin::symmetric(15, 8)),
            )
            .show(ctx, |ui| self.controls(ui, p));

        if wide {
            egui::SidePanel::left("navigation")
                .exact_width(151.0)
                .resizable(false)
                .frame(Frame::new().fill(p.chrome).inner_margin(Margin::same(16)))
                .show(ctx, |ui| {
                    self.navigation(ui, true);
                    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                        ui.horizontal(|ui| {
                            keycap(ui, p, "F11");
                            ui.weak("Dừng chạy");
                        });
                        ui.horizontal(|ui| {
                            keycap(ui, p, "F12");
                            ui.weak("Dừng ghi");
                        });
                    });
                });
        }

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.canvas).inner_margin(Margin::symmetric(
                if wide { 22 } else { 16 },
                if ctx.content_rect().height() < 460.0 {
                    8
                } else {
                    16
                },
            )))
            .show(ctx, |ui| {
                // Measure the actual space after navigation and the command bar.
                let height = ui.available_height();
                let compact = height < 340.0;
                if compact {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.spacing_mut().interact_size.y = 24.0;
                }
                egui::ScrollArea::vertical()
                    .id_salt(self.tab as u8)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let (title, description) = match self.tab {
                            Tab::Scripts => (
                                "Kịch bản",
                                "Chọn tệp JSON cho từng ô, rồi bấm Tải để sử dụng.",
                            ),
                            Tab::Settings => (
                                "Tùy chỉnh",
                                "Thiết lập thao tác được ghi và cách phát kịch bản.",
                            ),
                            Tab::Help => ("Trợ giúp", "Phím tắt và cập nhật AutoClickTool."),
                        };
                        if height >= 260.0 {
                            ui.label(heading(title, 25.0));
                        }
                        if height >= 376.0 {
                            ui.weak(description);
                            ui.add_space(8.0);
                        }
                        match self.tab {
                            Tab::Scripts => self.scripts(ui, p, compact),
                            Tab::Settings => self.settings(ui, p, compact),
                            Tab::Help => self.help(ui, p, compact),
                        }
                    });
            });
    }

    fn navigation(&mut self, ui: &mut Ui, vertical: bool) {
        let width = if vertical {
            ui.available_width()
        } else {
            (ui.available_width() - 16.0 - ui.spacing().item_spacing.x * 2.0) / 3.0
        };
        for (tab, text) in [
            (Tab::Scripts, "Kịch bản"),
            (Tab::Settings, "Tùy chỉnh"),
            (Tab::Help, "Trợ giúp"),
        ] {
            let button =
                Button::selectable(self.tab == tab, text).min_size(vec2(width, ROW_HEIGHT));
            if ui.add(button).clicked() {
                self.tab = tab;
            }
        }
    }

    fn scripts(&mut self, ui: &mut Ui, p: Palette, compact: bool) {
        let can_load = matches!(self.mode, Mode::Idle);
        let slots = [
            (&mut self.config.name_1, &mut self.config.path_1),
            (&mut self.config.name_2, &mut self.config.path_2),
            (&mut self.config.name_3, &mut self.config.path_3),
        ];
        let mut selected = None;
        let card = if compact {
            p.card().inner_margin(Margin::symmetric(12, 6))
        } else if ui.available_width() < 500.0 {
            p.card().inner_margin(Margin::symmetric(12, 10))
        } else {
            p.card().inner_margin(Margin::symmetric(16, 12))
        };
        card.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let columns = ScriptColumns::new(ui.available_width());
            ui.spacing_mut().item_spacing.x = columns.gap;
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(columns.name, ui.spacing().interact_size.y), |ui| {
                    ui.set_width(columns.name);
                    ui.add_space(f32::from(FIELD_PADDING));
                    ui.label(heading("Tên ô", 14.0).color(p.muted));
                });
                ui.label(heading("Tệp kịch bản", 14.0).color(p.muted));
            });
            for (i, (name, path)) in slots.into_iter().enumerate() {
                ui.add(egui::Separator::default().spacing(if compact { 2.0 } else { 6.0 }));
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        script_name(ui, name, columns.name);
                        let file = path
                            .file_name()
                            .unwrap_or(path.as_os_str())
                            .to_string_lossy();
                        let display = if file.is_empty() {
                            RichText::new("Chưa chọn tệp").color(p.muted)
                        } else {
                            RichText::new(file.as_ref())
                        };
                        ui.allocate_ui(vec2(columns.file, ROW_HEIGHT), |ui| {
                            ui.set_width(columns.file);
                            let label = ui.add(Label::new(display).truncate());
                            if !path.as_os_str().is_empty() {
                                label.on_hover_text(path.to_string_lossy());
                            }
                        });
                        ui.spacing_mut().item_spacing.x = ScriptColumns::BUTTON_GAP;
                        if ui
                            .add_sized([ScriptColumns::CHOOSE, ROW_HEIGHT], secondary("Chọn tệp…"))
                            .clicked()
                            && let Some(file) = rfd::FileDialog::new()
                                .add_filter("Kịch bản JSON", &["json"])
                                .pick_file()
                        {
                            *path = file;
                        }
                        if ui
                            .add_enabled_ui(can_load && !path.as_os_str().is_empty(), |ui| {
                                ui.add_sized([ScriptColumns::LOAD, ROW_HEIGHT], secondary("Tải"))
                            })
                            .inner
                            .clicked()
                        {
                            selected = Some(path.clone());
                        }
                    });
                });
            }
        });
        if let Some(path) = selected {
            match model::load_macro(&path) {
                Ok(actions) => {
                    self.status(format!("Đã tải {} hành động", actions.len()), false);
                    self.actions = Arc::new(actions);
                    self.active_path = Some(path);
                }
                Err(error) => self.status(format!("Không tải được kịch bản: {error}"), true),
            }
        }

        if !compact {
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Đang dùng").strong().color(p.accent));
            let (description, detail) = if let Some(path) = &self.active_path {
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy();
                (
                    format!("{name} · {} hành động", self.actions.len()),
                    path.to_string_lossy().into_owned(),
                )
            } else if self.actions.is_empty() {
                (
                    "Chưa có kịch bản. Ghi mới hoặc tải một tệp.".into(),
                    String::new(),
                )
            } else {
                (
                    format!("Bản ghi mới · {} hành động", self.actions.len()),
                    String::new(),
                )
            };
            let label = ui.add(Label::new(RichText::new(description).color(p.muted)).truncate());
            if !detail.is_empty() {
                label.on_hover_text(detail);
            }
        });
    }

    fn settings(&mut self, ui: &mut Ui, p: Palette, compact: bool) {
        let pad = if compact { 6 } else { 14 };
        p.card()
            .inner_margin(Margin::symmetric(16, pad))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !compact {
                    ui.label(heading("Khi ghi", 17.0));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 20.0;
                    ui.checkbox(&mut self.config.record_move, "Ghi di chuyển chuột");
                    ui.checkbox(&mut self.config.record_scroll, "Ghi cuộn chuột");
                });
                ui.add_space(if compact { 0.0 } else { 5.0 });
                ui.separator();
                ui.add_space(if compact { 0.0 } else { 5.0 });
                ui.label(heading("Khi chạy", 17.0));
                ui.spacing_mut().interact_size.y = if compact { 28.0 } else { ROW_HEIGHT };
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.columns_const(|[loops, speed]| {
                    playback_number(loops, "Số vòng (0 = vô hạn)", &mut self.config.loops);
                    speed.label("Tốc độ phát");
                    egui::ComboBox::from_id_salt("speed")
                        .width(speed.available_width())
                        .selected_text(&self.config.speed)
                        .show_ui(speed, |ui| {
                            for speed in ["0.5x", "1x", "2x"] {
                                ui.selectable_value(&mut self.config.speed, speed.into(), speed);
                            }
                        });
                });
                ui.add_space(if compact { 0.0 } else { 4.0 });
                ui.columns_const(|[pre_delay, delay]| {
                    playback_number(
                        pre_delay,
                        "Chờ trước khi chạy (giây)",
                        &mut self.config.pre_delay,
                    );
                    playback_number(delay, "Nghỉ giữa các vòng (giây)", &mut self.config.delay);
                });
            });
    }

    fn help(&mut self, ui: &mut Ui, p: Palette, compact: bool) {
        let pad = if compact { 6 } else { 16 };
        p.card()
            .inner_margin(Margin::symmetric(16, pad))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (key, action) in [("F12", "Dừng ghi"), ("F11", "Dừng chạy kịch bản")]
                {
                    ui.horizontal(|ui| {
                        keycap(ui, p, key);
                        ui.label(action);
                    });
                }
                ui.weak("Bấm đúp biểu tượng trong khay để mở lại cửa sổ.");
                ui.add(egui::Separator::default().spacing(if compact { 4.0 } else { 16.0 }));
                ui.label(heading("Cập nhật", 17.0));
                ui.checkbox(&mut self.config.auto_update, "Tự động kiểm tra cập nhật");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let text = if self.checking {
                        "Đang kiểm tra…"
                    } else if self.downloading {
                        "Đang tải…"
                    } else {
                        "Kiểm tra cập nhật"
                    };
                    if ui
                        .add_enabled(!self.checking && !self.downloading, secondary(text))
                        .clicked()
                    {
                        self.check_updates(true);
                    }
                    ui.hyperlink_to("Mở GitHub", update::REPO);
                });
            });
    }

    fn controls(&mut self, ui: &mut Ui, p: Palette) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let idle = matches!(self.mode, Mode::Idle);
        let has_macro = !self.actions.is_empty();
        ui.horizontal(|ui| {
            if idle {
                if ui
                    .add_sized([88.0, ROW_HEIGHT], secondary("Ghi mới"))
                    .clicked()
                {
                    self.record();
                }
            } else {
                let text = match self.mode {
                    Mode::Playing(_) => "Dừng chạy · F11",
                    _ => "Dừng ghi · F12",
                };
                if ui.add(secondary(text)).clicked() {
                    self.stop_active();
                }
            }
            if ui
                .add_enabled(
                    idle && has_macro,
                    secondary("Lưu…").min_size(vec2(72.0, ROW_HEIGHT)),
                )
                .clicked()
                && let Some(mut path) = rfd::FileDialog::new()
                    .add_filter("Kịch bản JSON", &["json"])
                    .set_file_name("KichBan.json")
                    .save_file()
            {
                if path.extension().is_none() {
                    path.set_extension("json");
                }
                match model::save_macro(&path, &self.actions) {
                    Ok(()) => {
                        self.active_path = Some(path);
                        self.status("Đã lưu kịch bản.", false);
                    }
                    Err(error) => self.status(format!("Không lưu được kịch bản: {error}"), true),
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let enabled = idle && has_macro;
                let clicked = ui
                    .scope(|ui| {
                        if enabled {
                            let widgets = &mut ui.visuals_mut().widgets;
                            for (widget, fill) in [
                                (&mut widgets.inactive, p.primary),
                                (&mut widgets.hovered, p.primary_hover),
                                (&mut widgets.active, p.primary_hover),
                            ] {
                                widget.bg_fill = fill;
                                widget.weak_bg_fill = fill;
                                widget.fg_stroke.color = p.on_primary;
                            }
                        }
                        ui.add_enabled(
                            enabled,
                            secondary("Chạy kịch bản").min_size(vec2(116.0, ROW_HEIGHT)),
                        )
                        .clicked()
                    })
                    .inner;
                if clicked {
                    self.play();
                }
            });
        });
        ui.spacing_mut().interact_size.y = 18.0;
        ui.horizontal(|ui| {
            let color = if self.error {
                ui.visuals().error_fg_color
            } else if matches!(self.mode, Mode::Recording(_)) {
                Color32::from_rgb(197, 75, 74)
            } else {
                p.accent
            };
            let (rect, _) = ui.allocate_exact_size(vec2(8.0, 16.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.0, color);
            ui.add(
                Label::new(RichText::new(&self.status).size(12.0).color(if self.error {
                    color
                } else {
                    p.muted
                }))
                .truncate(),
            )
            .on_hover_text(&self.status);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_columns_fit_from_minimum_width() {
        // 448 points minus the panel and card margins and border.
        for width in 390..=1920 {
            let columns = ScriptColumns::new(width as f32);
            assert!(columns.name - 2.0 * f32::from(FIELD_PADDING) >= 90.0);
            assert!(columns.file >= 100.0);
            let total = columns.name
                + columns.file
                + 2.0 * columns.gap
                + ScriptColumns::CHOOSE
                + ScriptColumns::BUTTON_GAP
                + ScriptColumns::LOAD;
            assert_eq!(total, width as f32);
        }
    }

    #[test]
    fn long_name_is_elided_only_outside_the_editor() {
        let ctx = egui::Context::default();
        let original = "Điền biểu mẫu thông tin khách hàng rất dài";
        let mut name = original.to_owned();
        for focused in [false, true, false] {
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let id = ui.make_persistent_id("name");
                    if focused {
                        ui.memory_mut(|m| m.request_focus(id));
                    } else {
                        ui.memory_mut(|m| m.surrender_focus(id));
                    }
                    script_name(ui, &mut name, ScriptColumns::new(390.0).name);
                });
            });
            let text = frame
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == original => Some(t),
                    _ => None,
                })
                .expect("name should be painted");
            assert_eq!(text.galley.elided, !focused);
            assert_eq!(name, original);
        }
    }
}
