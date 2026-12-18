#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

mod catalog;
mod engine;
mod settings;
mod system;
mod tray;

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, ViewportCommand,
};
use engine::{Engine, Phase, RunConfig, Shared};
use settings::Settings;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use system::{Job, JobHandle, UpdateInfo};
use tray::{Tray, TrayCmd};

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
    last_strategy: Option<String>,
    custom_hosts: Vec<String>,
    host_input: String,
    host_note: Option<String>,
    auto_reconnect: bool,
    minimize_to_tray: bool,
    autostart_on: bool,
    is_admin: bool,
    notice: Option<String>,
    settings_note: Option<String>,
    job: JobHandle,
    update: Arc<Mutex<Option<UpdateInfo>>>,
    tray: Option<Tray>,
    quit: bool,
    pending_connect: bool,
    hide_on_start: bool,
    shots: Option<Shots>,
}

/// Режим `--screenshot`: снять окно в двух состояниях и выйти.
struct Shots {
    dir: PathBuf,
    stage: u8,
    frames: u32,
}

impl ZapretApp {
    fn new(cc: &eframe::CreationContext<'_>, autostart: bool, shots_dir: Option<PathBuf>) -> Self {
        setup_fonts(&cc.egui_ctx);
        setup_theme(&cc.egui_ctx);

        let settings = Settings::load();
        let engine = Engine::default();
        engine.set_auto_reconnect(settings.auto_reconnect);
        engine.spawn_monitor();
        engine.log_msg(&format!(
            "Zapret App v{} запущен",
            env!("CARGO_PKG_VERSION")
        ));

        let tray = Tray::new(cc.egui_ctx.clone());
        let update = Arc::new(Mutex::new(None));
        let repaint_ctx = cc.egui_ctx.clone();
        system::spawn_update_check(update.clone(), move || repaint_ctx.request_repaint());

        let zapret_dir = engine::find_zapret(settings.zapret_path.as_deref());
        let strategies = zapret_dir
            .as_deref()
            .map(engine::load_strategies)
            .unwrap_or_default();
        let manual = settings
            .manual_strategy
            .filter(|name| strategies.contains(name));
        let last_strategy = settings
            .last_strategy
            .filter(|name| strategies.contains(name));

        let mut app = Self {
            engine,
            path_input: zapret_dir
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            pending_connect: autostart && zapret_dir.is_some(),
            zapret_dir,
            strategies,
            manual_mode: settings.manual_mode,
            manual,
            last_strategy,
            custom_hosts: settings.custom_hosts,
            host_input: String::new(),
            host_note: None,
            auto_reconnect: settings.auto_reconnect,
            minimize_to_tray: settings.minimize_to_tray,
            autostart_on: system::autostart_enabled(),
            is_admin: system::is_admin(),
            notice: None,
            settings_note: None,
            job: JobHandle::default(),
            update,
            hide_on_start: autostart,
            tray,
            quit: false,
            shots: shots_dir.map(|dir| Shots {
                dir,
                stage: 0,
                frames: 0,
            }),
        };
        app.prepare_demo();
        app
    }

    /// Для скриншотов подставляем правдоподобное состояние вместо реального.
    fn prepare_demo(&mut self) {
        if self.shots.is_none() {
            return;
        }
        self.zapret_dir = Some(PathBuf::from("C:\\zapret-discord-youtube"));
        self.path_input = "C:\\zapret-discord-youtube".to_string();
        self.strategies = [
            "general",
            "general (ALT)",
            "general (ALT2)",
            "general (FAKE TLS)",
        ]
        .iter()
        .map(|n| format!("{n}.bat"))
        .collect();
        self.manual_mode = false;
        self.last_strategy = None;
        self.custom_hosts = vec!["tiktok.com".to_string()];
        self.is_admin = true;
        self.autostart_on = true;
        self.pending_connect = false;
        self.hide_on_start = false;
        self.tray = None;
        *self.update.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Делает скриншоты по очереди и закрывает окно.
    fn drive_screenshots(&mut self, ctx: &egui::Context) {
        let Some(shots) = self.shots.as_mut() else {
            return;
        };
        shots.frames += 1;
        if shots.frames > 900 {
            std::process::exit(2); // окно так и не отрисовалось
        }
        let received = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = received {
            let name = if shots.stage == 0 {
                "idle.png"
            } else {
                "connected.png"
            };
            save_png(&shots.dir.join(name), &img);
            if shots.stage == 0 {
                shots.stage = 1;
                shots.frames = 0;
                self.engine.set_demo();
            } else {
                self.quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        } else if shots.frames == 15 {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
        }
        ctx.request_repaint();
    }

    fn save(&self) {
        if self.shots.is_some() {
            return; // режим скриншотов не трогает настоящие настройки
        }
        Settings {
            zapret_path: self
                .zapret_dir
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            manual_mode: self.manual_mode,
            manual_strategy: self.manual.clone(),
            last_strategy: self.last_strategy.clone(),
            custom_hosts: self.custom_hosts.clone(),
            auto_reconnect: self.auto_reconnect,
            minimize_to_tray: self.minimize_to_tray,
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
        self.engine.start_auto(RunConfig {
            dir,
            strategies: self.strategies.clone(),
            hosts: catalog::hosts_with(&self.custom_hosts),
            preferred: self.last_strategy.clone(),
        });
    }

    fn use_zapret_dir(&mut self, path: PathBuf) {
        self.strategies = engine::load_strategies(&path);
        self.path_input = path.to_string_lossy().into_owned();
        self.zapret_dir = Some(path);
        self.manual = None;
        self.last_strategy = None;
        self.notice = None;
        self.save();
    }

    fn apply_path(&mut self) {
        let path = PathBuf::from(self.path_input.trim());
        if engine::is_valid_zapret(&path) {
            self.use_zapret_dir(path);
        } else {
            self.notice = Some("В этой папке нет bin\\winws.exe или bin\\winws2.exe".to_string());
        }
    }

    fn handle_tray(&mut self, ctx: &egui::Context) {
        let commands = self.tray.as_ref().map(Tray::poll).unwrap_or_default();
        for cmd in commands {
            match cmd {
                TrayCmd::Show => {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                TrayCmd::Toggle => {
                    let phase = self.engine.snapshot().phase;
                    self.on_power(&phase);
                }
                TrayCmd::Quit => {
                    self.quit = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    /// Крестик прячет окно в трей, если это включено.
    fn handle_close(&self, ctx: &egui::Context) {
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && !self.quit && self.minimize_to_tray && self.tray.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
    }

    /// Когда фоновая загрузка zapret закончилась, переключаемся на новую папку.
    fn poll_job(&mut self) {
        if let Job::Done(path) = system::job_snapshot(&self.job) {
            system::job_set(&self.job, Job::Idle);
            self.use_zapret_dir(path);
        }
    }

    /// Запоминаем стратегию, которая сработала в авто-режиме.
    fn remember_strategy(&mut self, snap: &Shared) {
        if snap.phase != Phase::Connected || self.manual_mode {
            return;
        }
        if let Some(active) = &snap.active {
            if self.last_strategy.as_ref() != Some(active) {
                self.last_strategy = Some(active.clone());
                self.save();
            }
        }
    }

    // ---------- блоки интерфейса ----------

    fn banners(&self, ui: &mut egui::Ui) {
        let update = self.update.lock().ok().and_then(|g| g.clone());
        if let Some(info) = update {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Доступна версия {}", info.version))
                            .size(13.5)
                            .strong()
                            .color(GREEN),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill(ui, "Открыть", true) {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(&info.url));
                        }
                    });
                });
            });
        }
        if cfg!(windows) && !self.is_admin {
            card(ui, |ui| {
                ui.label(
                    RichText::new("Нет прав администратора")
                        .size(13.5)
                        .strong()
                        .color(AMBER),
                );
                ui.label(
                    RichText::new(
                        "Без них zapret может не запуститься. \
                         Закрой программу и запусти её от имени администратора.",
                    )
                    .size(12.0)
                    .color(MUTED),
                );
            });
        }
    }

    fn strategy_card(&mut self, ui: &mut egui::Ui, locked: bool) {
        let mut set_mode: Option<bool> = None;
        let mut pick: Option<String> = None;
        let mut apply = false;
        let mut forget = false;
        let mut download = false;

        let manual_mode = self.manual_mode;
        let found = self.zapret_dir.is_some();
        let job = system::job_snapshot(&self.job);
        let busy = matches!(job, Job::Running(_));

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
                            "Скачай zapret кнопкой ниже или укажи путь к папке, \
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
                        if let Some(last) = &self.last_strategy {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Запомнена: {}", display_name(last, 26)))
                                        .size(12.0)
                                        .color(GREEN),
                                );
                                if pill(ui, "Сбросить", false) && !locked {
                                    forget = true;
                                }
                            });
                        }
                    }
                }
            }

            ui.horizontal(|ui| {
                let label = if found {
                    "Скачать свежий zapret"
                } else {
                    "Скачать zapret"
                };
                if pill(ui, label, false) && !busy && !locked {
                    download = true;
                }
            });
            match &job {
                Job::Running(text) => {
                    ui.label(RichText::new(text).size(12.0).color(AMBER));
                }
                Job::Failed(text) => {
                    ui.label(RichText::new(text).size(12.0).color(RED));
                }
                Job::Idle | Job::Done(_) => {}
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
        if forget {
            self.last_strategy = None;
            dirty = true;
        }
        if apply {
            self.apply_path();
        }
        if download {
            system::job_set(&self.job, Job::Idle);
            system::spawn_download(self.job.clone(), self.engine.clone());
        }
        if dirty {
            self.save();
        }
    }

    fn hosts_card(&mut self, ui: &mut egui::Ui, locked: bool) {
        let mut add = false;
        let mut remove: Option<usize> = None;
        let hosts = self.custom_hosts.clone();

        card(ui, |ui| {
            section_title(ui, "Свои адреса для проверки");
            ui.label(
                RichText::new("Сайты, которые тоже должны открываться, например example.com")
                    .size(12.0)
                    .color(MUTED),
            );
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 96.0).max(100.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.host_input)
                        .desired_width(w)
                        .hint_text("example.com"),
                );
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if pill(ui, "Добавить", true) || enter {
                    add = true;
                }
            });
            if !hosts.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for (i, host) in hosts.iter().enumerate() {
                        if pill(ui, &format!("{host}  ×"), false) && !locked {
                            remove = Some(i);
                        }
                    }
                });
            }
            if let Some(note) = &self.host_note {
                ui.label(RichText::new(note).size(12.0).color(RED));
            }
        });

        let mut dirty = false;
        if add {
            match catalog::normalize_host(&self.host_input) {
                Some(host) => {
                    if !self.custom_hosts.contains(&host) {
                        self.custom_hosts.push(host);
                    }
                    self.host_input.clear();
                    self.host_note = None;
                    dirty = true;
                }
                None if self.host_input.trim().is_empty() => {}
                None => self.host_note = Some("Это не похоже на адрес сайта".to_string()),
            }
        }
        if let Some(i) = remove {
            if i < self.custom_hosts.len() {
                self.custom_hosts.remove(i);
                dirty = true;
            }
        }
        if dirty {
            self.save();
        }
    }

    fn settings_card(&mut self, ui: &mut egui::Ui) {
        let mut autostart: Option<bool> = None;
        let mut reconnect: Option<bool> = None;
        let mut to_tray: Option<bool> = None;
        let (on_autostart, on_reconnect, on_tray) = (
            self.autostart_on,
            self.auto_reconnect,
            self.minimize_to_tray,
        );
        let has_tray = self.tray.is_some();

        card(ui, |ui| {
            section_title(ui, "Настройки");
            ui.spacing_mut().item_spacing.y = 2.0;
            if toggle_row(ui, "Запускать вместе с Windows", on_autostart) {
                autostart = Some(!on_autostart);
            }
            if toggle_row(ui, "Переподключаться при потере связи", on_reconnect)
            {
                reconnect = Some(!on_reconnect);
            }
            if has_tray && toggle_row(ui, "Сворачивать в трей при закрытии", on_tray)
            {
                to_tray = Some(!on_tray);
            }
            if let Some(note) = &self.settings_note {
                ui.label(RichText::new(note).size(12.0).color(RED));
            }
        });

        let mut dirty = false;
        if let Some(on) = autostart {
            match system::set_autostart(on) {
                Ok(()) => {
                    self.autostart_on = on;
                    self.settings_note = None;
                    self.engine.log_msg(if on {
                        "Автозапуск включён"
                    } else {
                        "Автозапуск выключен"
                    });
                }
                Err(e) => self.settings_note = Some(format!("Автозапуск: {e}")),
            }
        }
        if let Some(on) = reconnect {
            self.auto_reconnect = on;
            self.engine.set_auto_reconnect(on);
            dirty = true;
        }
        if let Some(on) = to_tray {
            self.minimize_to_tray = on;
            dirty = true;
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
        self.handle_tray(ctx);
        self.drive_screenshots(ctx);
        self.handle_close(ctx);
        if self.hide_on_start {
            self.hide_on_start = false;
            // Есть трей — прячем окно совсем, иначе просто сворачиваем.
            if self.tray.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        }
        if self.pending_connect {
            self.pending_connect = false;
            self.connect();
        }
        self.poll_job();

        let snap = self.engine.snapshot();
        self.remember_strategy(&snap);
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
                                self.banners(ui);

                                if hero(ui, &snap) {
                                    self.on_power(&snap.phase);
                                }

                                self.strategy_card(ui, locked);
                                self.hosts_card(ui, locked);
                                self.settings_card(ui);

                                if !snap.results.is_empty() {
                                    results_card(ui, &snap);
                                }
                                log_card(ui, &snap);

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

/// Строка «название — переключатель». Возвращает `true` при клике.
fn toggle_row(ui: &mut egui::Ui, text: &str, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);

    let switch =
        Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(40.0, 22.0));
    let knob_x = if on {
        switch.right() - 11.0
    } else {
        switch.left() + 11.0
    };

    let painter = ui.painter();
    painter.text(
        pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.0),
        TEXT,
    );
    painter.rect_filled(
        switch,
        CornerRadius::same(11),
        if on { ACCENT } else { CHIP_HOVER },
    );
    painter.circle_filled(pos2(knob_x, switch.center().y), 8.0, Color32::WHITE);
    response.clicked()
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

/// Сворачиваемый журнал событий с кнопкой «Копировать».
fn log_card(ui: &mut egui::Ui, snap: &Shared) {
    card(ui, |ui| {
        egui::CollapsingHeader::new(RichText::new("Журнал").size(15.0).strong().color(TEXT))
            .default_open(false)
            .show(ui, |ui| {
                if pill(ui, "Копировать", false) {
                    ui.ctx().copy_text(snap.log.join("\n"));
                }
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .auto_shrink([false, true])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &snap.log {
                            ui.label(RichText::new(line).size(11.5).monospace().color(MUTED));
                        }
                    });
            });
    });
}

fn save_png(path: &std::path::Path, img: &egui::ColorImage) {
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
    let _ = image::save_buffer(
        path,
        &bytes,
        img.size[0] as u32,
        img.size[1] as u32,
        image::ColorType::Rgba8,
    );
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
    if catalog::hosts_with(&[]).is_empty() {
        return Err("нет адресов для проверки".into());
    }
    if catalog::normalize_host("https://Example.com/x").as_deref() != Some("example.com") {
        return Err("неверная обработка адресов".into());
    }
    if engine::score(3, 3, 100) != 100 || engine::score(0, 3, 100) != 0 {
        return Err("неверный подсчёт баллов".into());
    }
    if !engine::is_strategy_file("general.bat") || engine::is_strategy_file("service.bat") {
        return Err("неверный фильтр стратегий".into());
    }
    if !system::is_newer("v1.3.0", "1.2.0") || system::is_newer("1.2.0", "1.2.0") {
        return Err("неверное сравнение версий".into());
    }
    let text = serde_json::to_string(&Settings::default()).map_err(|e| e.to_string())?;
    serde_json::from_str::<Settings>(&text).map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--self-test") {
        match self_test() {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("self-test: {e}");
                std::process::exit(1);
            }
        }
    }

    // Для winws нужны права администратора: просим их через UAC и перезапускаемся.
    let skip_elevation = args.iter().any(|a| a == "--no-elevate");
    if cfg!(windows) && !skip_elevation && !system::is_admin() && system::relaunch_as_admin(&args) {
        return Ok(());
    }

    // Запуск из автозапуска: окно сворачивается, подключение идёт само.
    let autostart = args.iter().any(|a| a == "--autostart");

    // `--screenshot <папка>`: сохранить скриншоты окна (для CI) и выйти.
    let shots_dir = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    if let Some(dir) = &shots_dir {
        let _ = std::fs::create_dir_all(dir);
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
        Box::new(move |cc| Ok(Box::new(ZapretApp::new(cc, autostart, shots_dir)))),
    )
}
