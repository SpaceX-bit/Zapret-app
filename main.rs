#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

mod catalog;
mod engine;
mod settings;

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind,
};
use engine::{Engine, Phase, Shared};
use settings::Settings;
use std::path::PathBuf;
use std::time::Duration;

// ==================== палитра ====================

const BG: Color32 = Color32::from_rgb(11, 12, 20);
const CARD: Color32 = Color32::from_rgb(20, 22, 34);
const CARD_BORDER: Color32 = Color32::from_rgb(36, 39, 58);
const CHIP: Color32 = Color32::from_rgb(28, 31, 47);
const CHIP_HOVER: Color32 = Color32::from_rgb(36, 40, 60);
const TEXT: Color32 = Color32::from_rgb(236, 238, 248);
const MUTED: Color32 = Color32::from_rgb(140, 146, 172);
const DIM: Color32 = Color32::from_rgb(90, 95, 122);
const ACCENT: Color32 = Color32::from_rgb(124, 108, 255);
const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);

// ==================== приложение ====================

struct ZapretApp {
    engine: Engine,
    zapret_dir: Option<PathBuf>,
    path_input: String,
    strategies: Vec<String>,
    manual_mode: bool,
    manual: Option<String>,
    notice: Option<String>,
}

impl ZapretApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_fonts(&cc.egui_ctx);
        setup_theme(&cc.egui_ctx);

        let settings = Settings::load();
        let zapret_dir = engine::find_zapret(settings.zapret_path.as_deref());
        let strategies = zapret_dir
            .as_deref()
            .map(engine::load_strategies)
            .unwrap_or_default();
        let manual = settings
            .manual_strategy
            .filter(|name| strategies.contains(name));

        Self {
            engine: Engine::default(),
            path_input: zapret_dir
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            zapret_dir,
            strategies,
            manual_mode: settings.manual_mode,
            manual,
            notice: None,
        }
    }

    fn save(&self) {
        Settings {
            zapret_path: self
                .zapret_dir
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            manual_mode: self.manual_mode,
            manual_strategy: self.manual.clone(),
        }
        .save();
    }

    fn on_power(&mut self, phase: &Phase) {
        match phase {
            Phase::Testing => self.engine.cancel(),
            Phase::Connected => self.engine.disconnect(),
            Phase::Idle | Phase::Error(_) => self.connect(),
        }
    }

    fn connect(&mut self) {
        let Some(dir) = self.zapret_dir.clone() else {
            self.engine.fail("Папка zapret не найдена");
            return;
        };
        if self.strategies.is_empty() {
            self.engine.fail("В папке zapret нет .bat-стратегий");
            return;
        }
        if self.manual_mode {
            match self.manual.clone() {
                Some(name) => self.engine.start_manual(dir, name),
                None => self.engine.fail("Выбери стратегию из списка"),
            }
            return;
        }
        self.engine
            .start_auto(dir, self.strategies.clone(), catalog::probe_hosts());
    }

    fn apply_path(&mut self) {
        let path = PathBuf::from(self.path_input.trim());
        if engine::is_valid_zapret(&path) {
            self.strategies = engine::load_strategies(&path);
            self.zapret_dir = Some(path);
            self.notice = None;
            self.save();
        } else {
            self.notice = Some("В этой папке нет bin\\winws.exe или bin\\winws2.exe".to_string());
        }
    }

    // ---------- блоки интерфейса ----------

    fn strategy_card(&mut self, ui: &mut egui::Ui, locked: bool) {
        let mut set_mode: Option<bool> = None;
        let mut pick: Option<String> = None;
        let mut apply = false;

        let manual_mode = self.manual_mode;
        let found = self.zapret_dir.is_some();

        card(ui, |ui| {
            ui.horizontal(|ui| {
                section_title(ui, "Стратегия");
                if found {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill(ui, "Вручную", manual_mode) && !locked {
                            set_mode = Some(true);
                        }
                        if pill(ui, "Авто", !manual_mode) && !locked {
                            set_mode = Some(false);
                        }
                    });
                }
            });

            match &self.zapret_dir {
                None => {
                    ui.label(
                        RichText::new("Папка zapret не найдена")
                            .size(13.5)
                            .strong()
                            .color(AMBER),
                    );
                    ui.label(
                        RichText::new(
                            "Распакуй zapret рядом с программой или укажи путь к папке, \
                             где лежит bin\\winws.exe.",
                        )
                        .size(12.0)
                        .color(MUTED),
                    );
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 90.0).max(120.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.path_input)
                                .desired_width(w)
                                .hint_text("C:\\zapret"),
                        );
                        if pill(ui, "Применить", true) {
                            apply = true;
                        }
                    });
                    if let Some(msg) = &self.notice {
                        ui.label(RichText::new(msg).size(12.0).color(RED));
                    }
                }
                Some(dir) => {
                    ui.label(
                        RichText::new(dir.to_string_lossy())
                            .size(11.5)
                            .monospace()
                            .color(DIM),
                    );
                    if manual_mode {
                        ui.label(
                            RichText::new("Выбери стратегию, которая подходит именно тебе:")
                                .size(12.0)
                                .color(MUTED),
                        );
                        egui::ScrollArea::vertical()
                            .max_height(170.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                for name in &self.strategies {
                                    let sel = self.manual.as_deref() == Some(name.as_str());
                                    if strategy_row(ui, name, sel, locked) {
                                        pick = Some(name.clone());
                                    }
                                }
                            });
                    } else {
                        ui.label(
                            RichText::new(format!(
                                "Приложение само протестирует {} стратегий и подключит лучшую.",
                                self.strategies.len()
                            ))
                            .size(12.5)
                            .color(MUTED),
                        );
                    }
                }
            }
        });

        let mut dirty = false;
        if let Some(m) = set_mode {
            self.manual_mode = m;
            dirty = true;
        }
        if let Some(name) = pick {
            self.manual = Some(name);
            dirty = true;
        }
        if apply {
            self.apply_path();
        }
        if dirty {
            self.save();
        }
    }
}

impl Drop for ZapretApp {
    /// Не оставляем winws работать без управляющего окна.
    fn drop(&mut self) {
        if matches!(
            self.engine.snapshot().phase,
            Phase::Connected | Phase::Testing
        ) {
            self.engine.cancel();
            engine::stop_zapret();
        }
    }
}

impl eframe::App for ZapretApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let snap = self.engine.snapshot();
        let locked = snap.phase == Phase::Testing;

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // На широком окне держим колонку не шире ~560 px.
                        let side = ((ui.available_width() - 560.0) / 2.0).clamp(0.0, 120.0);
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(side as i8, 0))
                            .show(ui, |ui| {
                                header(ui);
                                ui.add_space(4.0);

                                if hero(ui, &snap) {
                                    self.on_power(&snap.phase);
                                }

                                self.strategy_card(ui, locked);

                                if !snap.results.is_empty() {
                                    results_card(ui, &snap);
                                }

                                ui.add_space(4.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Zapret App v{} · Rust + egui",
                                            env!("CARGO_PKG_VERSION")
                                        ))
                                        .size(11.0)
                                        .color(DIM),
                                    );
                                });
                            });
                    });
            });

        if snap.phase == Phase::Testing {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

// ==================== виджеты ====================

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, CARD_BORDER))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(Layout::top_down(Align::Min), add);
        });
}

fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(15.0).strong().color(TEXT));
}

fn pill(ui: &mut egui::Ui, text: &str, active: bool) -> bool {
    let button = egui::Button::new(RichText::new(text).size(12.0).color(if active {
        Color32::WHITE
    } else {
        MUTED
    }))
    .fill(if active { ACCENT } else { CHIP })
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(8));
    ui.add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn header(ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(42.0, 42.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(13), ACCENT);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Z",
            FontId::proportional(24.0),
            Color32::WHITE,
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new("Zapret").size(22.0).strong().color(TEXT));
            ui.label(
                RichText::new("автоподбор стратегии")
                    .size(12.0)
                    .color(MUTED),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .size(11.5)
                    .color(DIM),
            );
        });
    });
}

/// Большая круглая кнопка со статусом. Возвращает `true` при клике.
fn hero(ui: &mut egui::Ui, snap: &Shared) -> bool {
    let mut clicked = false;
    let time = ui.input(|i| i.time) as f32;

    card(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(6.0);
            let size = 128.0;
            let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            clicked = response.clicked();

            let accent = match &snap.phase {
                Phase::Idle => ACCENT,
                Phase::Testing => AMBER,
                Phase::Connected => GREEN,
                Phase::Error(_) => RED,
            };
            let center = rect.center();
            let radius = size * 0.5 - 8.0;
            let glow = if response.hovered() { 0.22 } else { 0.12 };

            let painter = ui.painter();
            painter.circle_filled(center, size * 0.5, accent.gamma_multiply(glow));
            painter.circle_filled(center, radius, CHIP);
            painter.circle_stroke(center, radius, Stroke::new(2.0_f32, accent));

            if snap.phase == Phase::Testing {
                let start = time * 4.0;
                let points: Vec<Pos2> = (0..=24)
                    .map(|i| {
                        let a = start + i as f32 / 24.0 * 4.0;
                        pos2(center.x + radius * a.cos(), center.y + radius * a.sin())
                    })
                    .collect();
                painter.add(egui::Shape::line(points, Stroke::new(4.0_f32, accent)));
                painter.rect_filled(
                    Rect::from_center_size(center, vec2(26.0, 26.0)),
                    CornerRadius::same(6),
                    accent,
                );
            } else {
                paint_power_icon(painter, center, accent);
            }

            ui.add_space(10.0);
            let (title, subtitle, color) = match &snap.phase {
                Phase::Idle => (
                    "Не подключено".to_string(),
                    "Нажми кнопку — стратегия подберётся сама".to_string(),
                    MUTED,
                ),
                Phase::Testing => (
                    "Подбираю стратегию…".to_string(),
                    format!(
                        "Проверка {} из {} · {}",
                        snap.step.max(1),
                        snap.steps.max(1),
                        snap.current
                    ),
                    AMBER,
                ),
                Phase::Connected => (
                    "Подключено".to_string(),
                    format!(
                        "Работает: {}",
                        snap.active.as_deref().unwrap_or("стратегия")
                    ),
                    GREEN,
                ),
                Phase::Error(msg) => ("Не получилось".to_string(), msg.clone(), RED),
            };
            ui.label(RichText::new(title).size(20.0).strong().color(color));
            ui.label(RichText::new(subtitle).size(12.5).color(MUTED));

            if snap.phase == Phase::Testing {
                ui.add_space(6.0);
                let width = ui.available_width().min(320.0);
                let (bar, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::same(3), CHIP);
                let filled = Rect::from_min_size(
                    bar.min,
                    vec2(bar.width() * snap.progress.clamp(0.0, 1.0), bar.height()),
                );
                ui.painter()
                    .rect_filled(filled, CornerRadius::same(3), AMBER);
                ui.label(
                    RichText::new("Нажми на кнопку, чтобы остановить")
                        .size(11.5)
                        .color(DIM),
                );
            }
            ui.add_space(4.0);
        });
    });
    clicked
}

fn paint_power_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let r = 24.0;
    let start = -FRAC_PI_2 + 0.65;
    let end = -FRAC_PI_2 + TAU - 0.65;
    let points: Vec<Pos2> = (0..=32)
        .map(|i| {
            let a = start + (end - start) * i as f32 / 32.0;
            pos2(center.x + r * a.cos(), center.y + r * a.sin())
        })
        .collect();
    let stroke = Stroke::new(4.5_f32, color);
    painter.add(egui::Shape::line(points, stroke));
    painter.line_segment(
        [
            pos2(center.x, center.y - r - 4.0),
            pos2(center.x, center.y - 2.0),
        ],
        stroke,
    );
}

fn strategy_row(ui: &mut egui::Ui, name: &str, selected: bool, locked: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let radius = CornerRadius::same(8);
    let bg = if selected {
        ACCENT.gamma_multiply(0.18)
    } else if response.hovered() {
        CHIP_HOVER
    } else {
        CHIP
    };
    let painter = ui.painter();
    painter.rect_filled(rect, radius, bg);
    if selected {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, ACCENT),
            StrokeKind::Inside,
        );
    }
    painter.text(
        pos2(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        display_name(name, 38),
        FontId::proportional(12.5),
        if selected { TEXT } else { MUTED },
    );
    response.clicked() && !locked
}

fn results_card(ui: &mut egui::Ui, snap: &Shared) {
    card(ui, |ui| {
        section_title(ui, "Результаты теста");
        ui.spacing_mut().item_spacing.y = 5.0;
        for (i, r) in snap.results.iter().take(6).enumerate() {
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let active = snap.active.as_deref() == Some(r.name.as_str());
            let color = if active {
                GREEN
            } else if r.score > 0 {
                ACCENT
            } else {
                DIM
            };
            let radius = CornerRadius::same(8);
            let bar = Rect::from_min_size(
                rect.min,
                vec2(
                    rect.width() * r.score.min(100) as f32 / 100.0,
                    rect.height(),
                ),
            );

            let painter = ui.painter();
            painter.rect_filled(rect, radius, CHIP);
            painter.rect_filled(bar, radius, color.gamma_multiply(0.22));
            painter.text(
                pos2(rect.left() + 12.0, rect.center().y),
                Align2::LEFT_CENTER,
                format!("{}. {}", i + 1, display_name(&r.name, 22)),
                FontId::proportional(12.5),
                TEXT,
            );
            painter.text(
                pos2(rect.right() - 12.0, rect.center().y),
                Align2::RIGHT_CENTER,
                format!(
                    "{}/{} · {} мс · {}",
                    r.reachable, r.total, r.ping_ms, r.score
                ),
                FontId::proportional(11.5),
                MUTED,
            );
        }
    });
}

/// «general (ALT2).bat» → «general (ALT2)», с обрезкой длинных имён.
fn display_name(file: &str, max_chars: usize) -> String {
    let base = file.strip_suffix(".bat").unwrap_or(file);
    if base.chars().count() <= max_chars {
        base.to_string()
    } else {
        let cut: String = base.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

// ==================== оформление ====================

fn setup_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = BG;
    visuals.extreme_bg_color = CHIP;
    visuals.faint_bg_color = CARD;
    visuals.selection.bg_fill = ACCENT;
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = vec2(10.0, 10.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
    });
}

/// Если есть Segoe UI (Windows) — используем его, он красивее встроенного шрифта.
#[allow(clippy::useless_conversion)]
fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read("C:\\Windows\\Fonts\\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe".to_owned(), egui::FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".to_owned());
    }
    ctx.set_fonts(fonts);
}

// ==================== точка входа ====================

/// Проверка без окна: её запускает CI, чтобы убедиться, что exe стартует и логика цела.
fn self_test() -> Result<(), String> {
    if catalog::probe_hosts().is_empty() {
        return Err("нет адресов для проверки".into());
    }
    if engine::score(3, 3, 100) != 100 || engine::score(0, 3, 100) != 0 {
        return Err("неверный подсчёт баллов".into());
    }
    if !engine::is_strategy_file("general.bat") || engine::is_strategy_file("service.bat") {
        return Err("неверный фильтр стратегий".into());
    }
    let text = serde_json::to_string(&Settings::default()).map_err(|e| e.to_string())?;
    serde_json::from_str::<Settings>(&text).map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> eframe::Result<()> {
    if std::env::args().any(|a| a == "--self-test") {
        match self_test() {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("self-test: {e}");
                std::process::exit(1);
            }
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Zapret App")
            .with_inner_size([460.0, 820.0])
            .with_min_inner_size([420.0, 640.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Zapret App",
        options,
        Box::new(|cc| Ok(Box::new(ZapretApp::new(cc)))),
    )
}
