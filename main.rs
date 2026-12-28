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
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Rect, RichText,
    Sense, Stroke, StrokeKind, ViewportCommand,
};
use engine::{Engine, Phase, RunConfig, Shared};
use settings::Settings;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use system::{Job, JobHandle, UpdateInfo};
use tray::{Tray, TrayCmd};

// ==================== палитра (тёмная, как у Telegram) ====================

const BORDER: Color32 = Color32::from_rgb(11, 18, 27);
const TEXT: Color32 = Color32::from_rgb(245, 245, 245);
const MUTED: Color32 = Color32::from_rgb(127, 145, 164);
const DIM: Color32 = Color32::from_rgb(88, 104, 122);
const GREEN: Color32 = Color32::from_rgb(79, 174, 78);
const RED: Color32 = Color32::from_rgb(224, 93, 93);
const AMBER: Color32 = Color32::from_rgb(224, 160, 48);

const ICON_SIZE: usize = 96;
const ICON_COUNT: usize = 8;

// ==================== тема (цвета меняются в настройках) ====================

#[derive(Clone, Copy)]
struct Theme {
    bg: Color32,
    surface: Color32,
    tile: Color32,
    tile_hover: Color32,
    accent: Color32,
    accent_hover: Color32,
    selected: Color32,
}

/// Цвет фона: название и RGB.
const BG_PRESETS: [(&str, [u8; 3]); 5] = [
    ("Синий", [14, 22, 33]),
    ("Графит", [24, 24, 27]),
    ("Чёрный", [8, 8, 10]),
    ("Фиолетовый", [24, 18, 38]),
    ("Тёмно-зелёный", [13, 28, 24]),
];

/// Цвет кнопок и переключателей.
const ACCENT_PRESETS: [(&str, [u8; 3]); 6] = [
    ("Зелёный", [79, 174, 78]),
    ("Синий", [56, 140, 230]),
    ("Оранжевый", [240, 130, 30]),
    ("Фиолетовый", [140, 100, 230]),
    ("Красный", [220, 70, 70]),
    ("Жёлтый", [235, 190, 40]),
];

const LAYOUT_NAMES: [&str; 3] = ["Слева направо", "Справа налево", "Сверху вниз"];

fn lighter(c: [u8; 3], d: u8) -> Color32 {
    Color32::from_rgb(
        c[0].saturating_add(d),
        c[1].saturating_add(d),
        c[2].saturating_add(d),
    )
}

fn mixed(a: [u8; 3], b: [u8; 3], t: f32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) * (1.0 - t) + f32::from(y) * t) as u8;
    Color32::from_rgb(m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]))
}

impl Theme {
    const DEFAULT: Theme = Theme {
        bg: Color32::from_rgb(14, 22, 33),
        surface: Color32::from_rgb(23, 33, 43),
        tile: Color32::from_rgb(28, 39, 51),
        tile_hover: Color32::from_rgb(36, 49, 64),
        accent: Color32::from_rgb(79, 174, 78),
        accent_hover: Color32::from_rgb(94, 192, 92),
        selected: Color32::from_rgb(45, 95, 60),
    };

    fn new(bg_index: usize, accent_index: usize) -> Self {
        let bg = BG_PRESETS.get(bg_index).unwrap_or(&BG_PRESETS[0]).1;
        let accent = ACCENT_PRESETS
            .get(accent_index)
            .unwrap_or(&ACCENT_PRESETS[0])
            .1;
        Theme {
            bg: Color32::from_rgb(bg[0], bg[1], bg[2]),
            surface: lighter(bg, 9),
            tile: lighter(bg, 16),
            tile_hover: lighter(bg, 28),
            accent: Color32::from_rgb(accent[0], accent[1], accent[2]),
            accent_hover: lighter(accent, 18),
            selected: mixed(accent, bg, 0.6),
        }
    }
}

thread_local! {
    static THEME: std::cell::Cell<Theme> = const { std::cell::Cell::new(Theme::DEFAULT) };
}

fn th() -> Theme {
    THEME.with(std::cell::Cell::get)
}

fn set_active_theme(theme: Theme) {
    THEME.with(|t| t.set(theme));
}

// ==================== приложение ====================

struct ZapretApp {
    engine: Engine,
    icons: Vec<egui::TextureHandle>,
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
    auto_update_zapret: bool,
    theme_bg: usize,
    theme_accent: usize,
    layout: u8,
    show_settings: bool,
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

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Todo,
    Now,
    Done,
}

impl Step {
    fn color(self) -> Color32 {
        match self {
            Step::Todo => DIM,
            Step::Now => AMBER,
            Step::Done => GREEN,
        }
    }
}

impl ZapretApp {
    fn new(cc: &eframe::CreationContext<'_>, autostart: bool, shots_dir: Option<PathBuf>) -> Self {
        setup_fonts(&cc.egui_ctx);

        let settings = Settings::load();
        set_active_theme(Theme::new(settings.theme_bg, settings.theme_accent));
        apply_theme(&cc.egui_ctx);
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
            icons: load_icons(&cc.egui_ctx),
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
            auto_update_zapret: settings.auto_update_zapret,
            theme_bg: settings.theme_bg,
            theme_accent: settings.theme_accent,
            layout: settings.layout.min(2),
            show_settings: false,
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
        // Свежий zapret подтягиваем сразу при запуске (если уже скачан — ничего не делаем).
        if app.shots.is_none() && app.auto_update_zapret {
            system::spawn_download(app.job.clone(), app.engine.clone());
        }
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
        self.custom_hosts = Vec::new();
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
            auto_update_zapret: self.auto_update_zapret,
            theme_bg: self.theme_bg,
            theme_accent: self.theme_accent,
            layout: self.layout,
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
        let changed = self.zapret_dir.as_deref() != Some(path.as_path());
        self.strategies = engine::load_strategies(&path);
        self.path_input = path.to_string_lossy().into_owned();
        self.zapret_dir = Some(path);
        if changed {
            self.manual = None;
        }
        // Запомненная стратегия остаётся, если она есть и в новой версии.
        let known =
            |name: &Option<String>| name.as_ref().is_some_and(|n| self.strategies.contains(n));
        if !known(&self.last_strategy) {
            self.last_strategy = None;
        }
        if !known(&self.manual) {
            self.manual = None;
        }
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

    // ---------- состояние шагов ----------

    fn steps(&self, snap: &Shared) -> [Step; 3] {
        let found = self.zapret_dir.is_some() && !self.strategies.is_empty();
        match snap.phase {
            Phase::Connected => [Step::Done; 3],
            Phase::Testing => [Step::Done, Step::Now, Step::Todo],
            Phase::Idle | Phase::Error(_) if found => [Step::Done, Step::Todo, Step::Now],
            _ => [Step::Now, Step::Todo, Step::Todo],
        }
    }

    // ---------- колонка 1: настройка ----------

    fn col_setup(&mut self, ui: &mut egui::Ui, locked: bool) {
        let mut set_mode: Option<bool> = None;
        let mut pick: Option<String> = None;
        let mut apply = false;
        let mut forget = false;
        let mut download = false;
        let mut add_host = false;
        let mut remove_host: Option<usize> = None;
        let mut autostart: Option<bool> = None;
        let mut reconnect: Option<bool> = None;
        let mut to_tray: Option<bool> = None;

        let manual_mode = self.manual_mode;
        let found = self.zapret_dir.is_some();
        let job = system::job_snapshot(&self.job);
        let busy = matches!(job, Job::Running(_));
        let (on_autostart, on_reconnect, on_tray) = (
            self.autostart_on,
            self.auto_reconnect,
            self.minimize_to_tray,
        );
        let has_tray = self.tray.is_some();

        egui::ScrollArea::vertical()
            .id_salt("setup")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;

                // --- папка zapret ---
                label_small(ui, "Папка zapret");
                match &self.zapret_dir {
                    Some(dir) => {
                        ui.label(
                            RichText::new(shorten_path(&dir.to_string_lossy(), 34))
                                .size(12.0)
                                .monospace()
                                .color(TEXT),
                        );
                    }
                    None => {
                        ui.label(RichText::new("Не найдена").size(13.0).strong().color(AMBER));
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 84.0).max(80.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.path_input)
                                    .desired_width(w)
                                    .hint_text("C:\\zapret"),
                            );
                            if pill(ui, "Указать", true) {
                                apply = true;
                            }
                        });
                        if let Some(msg) = &self.notice {
                            ui.label(RichText::new(msg).size(11.5).color(RED));
                        }
                    }
                }
                let dl_label = if found {
                    "Скачать свежий zapret"
                } else {
                    "Скачать zapret"
                };
                if wide_button(ui, dl_label, false) && !busy && !locked {
                    download = true;
                }
                match &job {
                    Job::Running(text) => {
                        ui.label(RichText::new(text).size(11.5).color(AMBER));
                    }
                    Job::Failed(text) => {
                        ui.label(RichText::new(text).size(11.5).color(RED));
                    }
                    Job::Idle | Job::Done(_) => {}
                }

                // --- режим ---
                ui.add_space(6.0);
                label_small(ui, "Выбор стратегии");
                ui.horizontal(|ui| {
                    if pill(ui, "Авто", !manual_mode) && !locked {
                        set_mode = Some(false);
                    }
                    if pill(ui, "Вручную", manual_mode) && !locked {
                        set_mode = Some(true);
                    }
                });
                if found {
                    if manual_mode {
                        egui::ScrollArea::vertical()
                            .id_salt("manual_list")
                            .max_height(120.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                for name in &self.strategies {
                                    let sel = self.manual.as_deref() == Some(name.as_str());
                                    if strategy_row(ui, name, sel, locked) {
                                        pick = Some(name.clone());
                                    }
                                }
                            });
                    } else if let Some(last) = &self.last_strategy {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Запомнена: {}", display_name(last, 18)))
                                    .size(12.0)
                                    .color(GREEN),
                            );
                            if pill(ui, "Сбросить", false) && !locked {
                                forget = true;
                            }
                        });
                    } else {
                        ui.label(
                            RichText::new(format!(
                                "Программа сама проверит {} стратегий",
                                self.strategies.len()
                            ))
                            .size(12.0)
                            .color(MUTED),
                        );
                    }
                }

                // --- свои сайты ---
                ui.add_space(6.0);
                label_small(ui, "Свои сайты для проверки");
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 84.0).max(80.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.host_input)
                            .desired_width(w)
                            .hint_text("example.com"),
                    );
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if pill(ui, "Добавить", true) || enter {
                        add_host = true;
                    }
                });
                if !self.custom_hosts.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for (i, host) in self.custom_hosts.iter().enumerate() {
                            if pill(ui, &format!("{host}  ×"), false) && !locked {
                                remove_host = Some(i);
                            }
                        }
                    });
                }
                if let Some(note) = &self.host_note {
                    ui.label(RichText::new(note).size(11.5).color(RED));
                }

                // --- переключатели ---
                ui.add_space(6.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                if toggle_row(ui, "Запуск вместе с Windows", on_autostart) {
                    autostart = Some(!on_autostart);
                }
                if toggle_row(ui, "Переподключаться при сбое", on_reconnect)
                {
                    reconnect = Some(!on_reconnect);
                }
                if has_tray && toggle_row(ui, "Сворачивать в трей", on_tray) {
                    to_tray = Some(!on_tray);
                }
                if let Some(note) = &self.settings_note {
                    ui.label(RichText::new(note).size(11.5).color(RED));
                }
            });

        // ---- применяем действия ----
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
        if add_host {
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
        if let Some(i) = remove_host {
            if i < self.custom_hosts.len() {
                self.custom_hosts.remove(i);
                dirty = true;
            }
        }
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

    // ---------- колонка 2: проверка ----------

    fn col_check(&self, ui: &mut egui::Ui, snap: &Shared) {
        // строка под заголовком: что сейчас происходит
        let (line, color) = match &snap.phase {
            Phase::Testing => (
                format!(
                    "Проверка {} из {}: {}",
                    snap.step.max(1),
                    snap.steps.max(1),
                    display_name(&snap.current, 30)
                ),
                AMBER,
            ),
            Phase::Connected if snap.probing => ("Перепроверяю адреса…".to_string(), AMBER),
            Phase::Connected => {
                let ok = snap.hosts.iter().filter(|h| h.ms.is_some()).count();
                (
                    format!("Открывается {ok} из {} адресов", snap.hosts.len()),
                    GREEN,
                )
            }
            _ => (
                "Нажми «Подключить» — проверка начнётся сама".to_string(),
                MUTED,
            ),
        };
        ui.label(RichText::new(line).size(12.5).color(color));

        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
        ui.painter()
            .rect_filled(bar, CornerRadius::same(2), th().tile);
        if snap.phase == Phase::Testing {
            let filled = Rect::from_min_size(
                bar.min,
                vec2(bar.width() * snap.progress.clamp(0.0, 1.0), bar.height()),
            );
            ui.painter()
                .rect_filled(filled, CornerRadius::same(2), AMBER);
        }
        ui.add_space(6.0);

        let gap = 10.0;
        let cols = (((ui.available_width() + gap) / (130.0 + gap)).floor() as usize).clamp(3, 9);
        let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
        let tile_h = 112.0;

        let mut items: Vec<TileData> = catalog::SERVICES
            .iter()
            .map(|s| TileData {
                name: s.name.to_string(),
                badge: s.badge.to_string(),
                color: Color32::from_rgb(s.color[0], s.color[1], s.color[2]),
                icon: s.icon,
                status: status_for(s.hosts, snap),
            })
            .collect();
        for host in &self.custom_hosts {
            let first = host
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            let tints = [
                Color32::from_rgb(120, 90, 200),
                Color32::from_rgb(200, 110, 60),
                Color32::from_rgb(60, 150, 140),
                Color32::from_rgb(190, 80, 120),
                Color32::from_rgb(90, 130, 200),
            ];
            items.push(TileData {
                name: display_name(host, 14),
                badge: first,
                color: tints[host.len() % tints.len()],
                icon: None,
                status: status_for(&[host.as_str()], snap),
            });
        }

        egui::ScrollArea::vertical()
            .id_salt("tiles")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(gap, gap);
                for row in items.chunks(cols) {
                    ui.horizontal(|ui| {
                        for item in row {
                            let tex = item.icon.and_then(|i| self.icons.get(i));
                            tile(ui, vec2(tile_w, tile_h), tex, item);
                        }
                    });
                }
            });
    }

    // ---------- колонка 3: подключение ----------

    fn col_connect(&mut self, ui: &mut egui::Ui, snap: &Shared) {
        let (word, sub, color) = match &snap.phase {
            Phase::Idle => (
                "Не подключено",
                "Стратегия подберётся автоматически".to_string(),
                MUTED,
            ),
            Phase::Testing => (
                "Подбираю…",
                "Пробую стратегии одну за другой".to_string(),
                AMBER,
            ),
            Phase::Connected => (
                "Подключено",
                format!(
                    "Работает {}",
                    display_name(snap.active.as_deref().unwrap_or("стратегия"), 22)
                ),
                GREEN,
            ),
            Phase::Error(msg) => ("Не получилось", msg.clone(), RED),
        };

        egui::ScrollArea::vertical()
            .id_salt("connect")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(RichText::new(word).size(26.0).strong().color(color));
                ui.label(RichText::new(sub).size(12.5).color(MUTED));
                ui.add_space(4.0);

                let (text, primary) = match snap.phase {
                    Phase::Idle | Phase::Error(_) => ("Подключить", true),
                    Phase::Testing => ("Остановить", false),
                    Phase::Connected => ("Отключить", false),
                };
                if big_button(ui, text, primary) {
                    self.on_power(&snap.phase);
                }

                ui.add_space(10.0);
                label_small(ui, "Лучшие стратегии");
                if snap.results.is_empty() {
                    ui.label(
                        RichText::new("Пока пусто — рейтинг появится после проверки")
                            .size(12.0)
                            .color(DIM),
                    );
                } else {
                    let mut rated = snap.results.clone();
                    rated.sort_by_key(|a| std::cmp::Reverse(a.score));
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for r in rated.iter().take(5) {
                        let active = snap.active.as_deref() == Some(r.name.as_str());
                        rating_row(ui, r, active);
                    }
                }

                ui.add_space(10.0);
                egui::CollapsingHeader::new(
                    RichText::new("Журнал событий").size(13.0).color(MUTED),
                )
                .default_open(false)
                .show(ui, |ui| {
                    if pill(ui, "Копировать", false) {
                        ui.ctx().copy_text(snap.log.join("\n"));
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("log")
                        .max_height(180.0)
                        .auto_shrink([false, true])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &snap.log {
                                ui.label(RichText::new(line).size(11.0).monospace().color(MUTED));
                            }
                        });
                });
            });
    }

    fn draw_step(
        &mut self,
        ui: &mut egui::Ui,
        idx: usize,
        rect: Rect,
        snap: &Shared,
        locked: bool,
        state: Step,
    ) {
        const TITLES: [&str; 3] = ["Настройка", "Проверка", "Подключение"];
        column(ui, rect, |ui| {
            step_head(ui, idx as u32 + 1, TITLES[idx], state);
            match idx {
                0 => self.col_setup(ui, locked),
                1 => self.col_check(ui, snap),
                _ => self.col_connect(ui, snap),
            }
        });
    }

    /// Окно «Настройки»: расположение, цвета, автообновление.
    fn settings_window(&mut self, ui: &mut egui::Ui) {
        let mut dirty = false;
        let mut retheme = false;
        ui.set_min_width(330.0);
        ui.spacing_mut().item_spacing = vec2(8.0, 10.0);

        label_small(ui, "Расположение шагов");
        ui.horizontal_wrapped(|ui| {
            for (i, name) in LAYOUT_NAMES.iter().enumerate() {
                if pill(ui, name, usize::from(self.layout) == i) {
                    self.layout = i as u8;
                    dirty = true;
                }
            }
        });

        label_small(ui, "Цвет фона");
        ui.horizontal_wrapped(|ui| {
            for (i, (name, c)) in BG_PRESETS.iter().enumerate() {
                let color = Color32::from_rgb(c[0], c[1], c[2]);
                if swatch(ui, color, self.theme_bg == i, name) {
                    self.theme_bg = i;
                    retheme = true;
                }
            }
        });

        label_small(ui, "Цвет кнопок");
        ui.horizontal_wrapped(|ui| {
            for (i, (name, c)) in ACCENT_PRESETS.iter().enumerate() {
                let color = Color32::from_rgb(c[0], c[1], c[2]);
                if swatch(ui, color, self.theme_accent == i, name) {
                    self.theme_accent = i;
                    retheme = true;
                }
            }
        });

        ui.add_space(4.0);
        if toggle_row(ui, "Обновлять zapret при запуске", self.auto_update_zapret)
        {
            self.auto_update_zapret = !self.auto_update_zapret;
            dirty = true;
        }

        if retheme {
            set_active_theme(Theme::new(self.theme_bg, self.theme_accent));
            apply_theme(ui.ctx());
        }
        if dirty || retheme {
            self.save();
        }
    }

    /// Полоса с обновлением и предупреждением об администраторе.
    fn banners(&self, ui: &mut egui::Ui) {
        let update = self.update.lock().ok().and_then(|g| g.clone());
        let admin_missing = cfg!(windows) && !self.is_admin;
        if update.is_none() && !admin_missing {
            return;
        }
        ui.horizontal(|ui| {
            if let Some(info) = update {
                ui.label(
                    RichText::new(format!("Доступна версия {}", info.version))
                        .size(13.0)
                        .strong()
                        .color(GREEN),
                );
                if pill(ui, "Открыть страницу", true) {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&info.url));
                }
            }
            if admin_missing {
                ui.label(
                    RichText::new(
                        "Нет прав администратора: zapret может не запуститься. \
                         Перезапусти программу от имени администратора.",
                    )
                    .size(12.5)
                    .color(AMBER),
                );
            }
        });
        ui.add_space(8.0);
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
        let steps = self.steps(&snap);

        egui::TopBottomPanel::top("top")
            .frame(
                egui::Frame::new()
                    .fill(th().surface)
                    .inner_margin(Margin::symmetric(18, 10)),
            )
            .show(ctx, |ui| {
                if header(ui, &snap) {
                    self.show_settings = !self.show_settings;
                }
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(th().bg)
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                self.banners(ui);

                let full = ui.available_rect_before_wrap();
                if self.layout == 2 {
                    // Сверху вниз: три полосы друг под другом, страница прокручивается.
                    egui::ScrollArea::vertical()
                        .id_salt("page")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let width = ui.available_width();
                            let gap = 40.0;
                            let heights = [430.0, 390.0, 450.0];
                            let total = heights.iter().sum::<f32>() + gap * 2.0;
                            let (area, _) =
                                ui.allocate_exact_size(vec2(width, total), Sense::hover());
                            let mut top = area.top();
                            for (idx, height) in heights.iter().enumerate() {
                                let rect = Rect::from_min_size(
                                    pos2(area.left(), top),
                                    vec2(width, *height),
                                );
                                if idx < 2 {
                                    let at = pos2(rect.center().x, rect.bottom() + gap / 2.0);
                                    paint_arrow(ui, at, steps[idx].color(), Dir::Down);
                                }
                                self.draw_step(ui, idx, rect, &snap, locked, steps[idx]);
                                top = rect.bottom() + gap;
                            }
                        });
                } else {
                    // Слева направо или справа налево.
                    let rtl = self.layout == 1;
                    let gap = 44.0;
                    let w2 = (full.width() - 290.0 - 300.0 - gap * 2.0).max(320.0);
                    let widths = [290.0, w2, 300.0];
                    let order: [usize; 3] = if rtl { [2, 1, 0] } else { [0, 1, 2] };
                    let mut rects = [Rect::NOTHING; 3];
                    let mut x = full.left();
                    for (pos, &idx) in order.iter().enumerate() {
                        let rect = Rect::from_min_size(
                            pos2(x, full.top()),
                            vec2(widths[idx], full.height()),
                        );
                        rects[idx] = rect;
                        if pos < 2 {
                            // Стрелка идёт от предыдущего шага к следующему.
                            let (from, dir) = if rtl {
                                (order[pos + 1], Dir::Left)
                            } else {
                                (idx, Dir::Right)
                            };
                            let at = pos2(rect.right() + gap / 2.0, full.top() + 31.0);
                            paint_arrow(ui, at, steps[from].color(), dir);
                        }
                        x = rect.right() + gap;
                    }
                    for (idx, rect) in rects.iter().enumerate() {
                        self.draw_step(ui, idx, *rect, &snap, locked, steps[idx]);
                    }
                }
            });

        if self.show_settings {
            let mut open = true;
            egui::Window::new("Настройки")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| self.settings_window(ui));
            if !open {
                self.show_settings = false;
            }
        }

        if snap.phase == Phase::Testing {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

// ==================== виджеты ====================

struct TileData {
    name: String,
    badge: String,
    color: Color32,
    icon: Option<usize>,
    status: (String, Color32),
}

/// Статус сервиса по результатам проверки его адресов.
fn status_for(hosts: &[&str], snap: &Shared) -> (String, Color32) {
    if snap.phase == Phase::Testing {
        return ("проверяю…".to_string(), AMBER);
    }
    if snap.phase != Phase::Connected {
        return ("ждёт".to_string(), DIM);
    }
    let found: Vec<_> = snap
        .hosts
        .iter()
        .filter(|h| hosts.contains(&h.host.as_str()))
        .collect();
    if found.is_empty() {
        return ("ждёт".to_string(), DIM);
    }
    let times: Vec<u64> = found.iter().filter_map(|h| h.ms).collect();
    if times.len() == found.len() {
        let avg = times.iter().sum::<u64>() / times.len() as u64;
        (format!("{avg} мс"), GREEN)
    } else if times.is_empty() {
        ("не открывается".to_string(), RED)
    } else {
        ("частично".to_string(), AMBER)
    }
}

/// Панель-колонка: фон, рамка и внутренняя область с отступом.
fn column(ui: &mut egui::Ui, rect: Rect, add: impl FnOnce(&mut egui::Ui)) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), th().surface);
    painter.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, BORDER),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(16.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        ui.set_clip_rect(inner.expand(2.0));
        add(ui);
    });
}

/// Кружок с номером шага и название.
fn step_head(ui: &mut egui::Ui, number: u32, title: &str, state: Step) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let center = pos2(rect.left() + 13.0, rect.center().y);
    let painter = ui.painter();
    let fill = match state {
        Step::Todo => th().tile_hover,
        other => other.color(),
    };
    painter.circle_filled(center, 13.0, fill);
    painter.text(
        center,
        Align2::CENTER_CENTER,
        number.to_string(),
        FontId::proportional(14.0),
        if state == Step::Todo { MUTED } else { th().bg },
    );
    painter.text(
        pos2(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(17.0),
        TEXT,
    );
    ui.add_space(8.0);
}

#[derive(Clone, Copy)]
enum Dir {
    Right,
    Left,
    Down,
}

/// Стрелка-шеврон между шагами.
fn paint_arrow(ui: &egui::Ui, center: egui::Pos2, color: Color32, dir: Dir) {
    let (a, b, c) = match dir {
        Dir::Right => ((-4.0, -8.0), (4.0, 0.0), (-4.0, 8.0)),
        Dir::Left => ((4.0, -8.0), (-4.0, 0.0), (4.0, 8.0)),
        Dir::Down => ((-8.0, -4.0), (0.0, 4.0), (8.0, -4.0)),
    };
    let at = |p: (f32, f32)| pos2(center.x + p.0, center.y + p.1);
    let stroke = Stroke::new(2.5_f32, color);
    let painter = ui.painter();
    painter.line_segment([at(a), at(b)], stroke);
    painter.line_segment([at(b), at(c)], stroke);
}

/// Плитка сервиса: иконка, название, статус и цветная полоска снизу.
fn tile(ui: &mut egui::Ui, size: egui::Vec2, tex: Option<&egui::TextureHandle>, data: &TileData) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let bg = if response.hovered() {
        th().tile_hover
    } else {
        th().tile
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), bg);

    let center = pos2(rect.center().x, rect.top() + 14.0 + 22.0);
    match tex {
        Some(tex) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(
                tex.id(),
                Rect::from_center_size(center, vec2(44.0, 44.0)),
                uv,
                Color32::WHITE,
            );
        }
        None => {
            painter.circle_filled(center, 22.0, data.color);
            painter.text(
                center,
                Align2::CENTER_CENTER,
                &data.badge,
                FontId::proportional(22.0),
                Color32::WHITE,
            );
        }
    }
    painter.text(
        pos2(rect.center().x, rect.top() + 72.0),
        Align2::CENTER_CENTER,
        &data.name,
        FontId::proportional(14.0),
        TEXT,
    );
    painter.text(
        pos2(rect.center().x, rect.top() + 91.0),
        Align2::CENTER_CENTER,
        &data.status.0,
        FontId::proportional(12.0),
        data.status.1,
    );
    let bar = Rect::from_min_max(
        pos2(rect.left() + 12.0, rect.bottom() - 5.0),
        pos2(rect.right() - 12.0, rect.bottom() - 2.0),
    );
    painter.rect_filled(
        bar,
        CornerRadius::same(2),
        data.status.1.gamma_multiply(0.85),
    );
}

/// Кружок с цветом для выбора. Выбранный обведён.
fn swatch(ui: &mut egui::Ui, color: Color32, selected: bool, name: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name);
    let painter = ui.painter();
    painter.circle_filled(rect.center(), 12.0, color);
    if selected {
        painter.circle_stroke(rect.center(), 15.0, Stroke::new(2.0_f32, TEXT));
    }
    response.clicked()
}

fn label_small(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(MUTED));
}

fn pill(ui: &mut egui::Ui, text: &str, active: bool) -> bool {
    let button = egui::Button::new(RichText::new(text).size(12.0).color(if active {
        Color32::WHITE
    } else {
        MUTED
    }))
    .fill(if active { th().selected } else { th().tile })
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(6));
    ui.add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Кнопка на всю ширину колонки.
fn wide_button(ui: &mut egui::Ui, text: &str, primary: bool) -> bool {
    let button = egui::Button::new(RichText::new(text).size(12.5).color(if primary {
        Color32::WHITE
    } else {
        th().accent
    }))
    .fill(if primary { th().selected } else { th().tile })
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(6))
    .min_size(vec2(ui.available_width(), 30.0));
    ui.add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Главная кнопка: зелёная «Подключить» или нейтральная «Отключить».
fn big_button(ui: &mut egui::Ui, text: &str, primary: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = match (primary, response.hovered()) {
        (true, true) => th().accent_hover,
        (true, false) => th().accent,
        (false, true) => th().tile_hover,
        (false, false) => th().tile,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(17.0),
        if primary { Color32::WHITE } else { TEXT },
    );
    response.clicked()
}

/// Строка рейтинга: полоска по баллам, название, баллы.
fn rating_row(ui: &mut egui::Ui, r: &engine::StrategyResult, active: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let color = if active {
        GREEN
    } else if r.score > 0 {
        th().accent
    } else {
        DIM
    };
    let fill = Rect::from_min_size(
        rect.min,
        vec2(
            rect.width() * r.score.min(100) as f32 / 100.0,
            rect.height(),
        ),
    );
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), th().tile);
    painter.rect_filled(fill, CornerRadius::same(6), color.gamma_multiply(0.28));
    painter.text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        display_name(&r.name, 20),
        FontId::proportional(12.0),
        TEXT,
    );
    painter.text(
        pos2(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{}/{} · {}", r.reachable, r.total, r.score),
        FontId::proportional(12.0),
        MUTED,
    );
}

fn strategy_row(ui: &mut egui::Ui, name: &str, selected: bool, locked: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let bg = if selected {
        th().selected
    } else if response.hovered() {
        th().tile_hover
    } else {
        th().tile
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), bg);
    painter.text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        display_name(name, 28),
        FontId::proportional(12.0),
        if selected { TEXT } else { MUTED },
    );
    response.clicked() && !locked
}

/// Строка «название — переключатель». Возвращает `true` при клике.
fn toggle_row(ui: &mut egui::Ui, text: &str, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let switch =
        Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(36.0, 20.0));
    let knob_x = if on {
        switch.right() - 10.0
    } else {
        switch.left() + 10.0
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
        CornerRadius::same(10),
        if on { th().accent } else { th().tile_hover },
    );
    painter.circle_filled(pos2(knob_x, switch.center().y), 7.5, Color32::WHITE);
    response.clicked()
}

fn header(ui: &mut egui::Ui, snap: &Shared) -> bool {
    let mut open_settings = false;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), th().accent);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Z",
            FontId::proportional(19.0),
            th().bg,
        );
        ui.label(RichText::new("Zapret").size(18.0).strong().color(TEXT));
        ui.label(
            RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                .size(12.0)
                .color(DIM),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if pill(ui, "Настройки", false) {
                open_settings = true;
            }
            ui.add_space(8.0);
            let (text, color) = match &snap.phase {
                Phase::Idle => ("не подключено", MUTED),
                Phase::Testing => ("подбор", AMBER),
                Phase::Connected => ("подключено", GREEN),
                Phase::Error(_) => ("ошибка", RED),
            };
            ui.label(RichText::new(text).size(13.0).color(color));
            let (dot, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 5.0, color);
        });
    });
    open_settings
}

// ==================== иконки ====================

/// Режет `icons.png` (8 квадратов по 96 px в ряд) на отдельные текстуры.
fn load_icons(ctx: &egui::Context) -> Vec<egui::TextureHandle> {
    let Ok(img) = image::load_from_memory(include_bytes!("icons.png")) else {
        return Vec::new();
    };
    let img = img.to_rgba8();
    let (width, height) = (img.width() as usize, img.height() as usize);
    if width < ICON_SIZE * ICON_COUNT || height < ICON_SIZE {
        return Vec::new();
    }
    let raw = img.as_raw();
    (0..ICON_COUNT)
        .map(|i| {
            let mut pixels = Vec::with_capacity(ICON_SIZE * ICON_SIZE * 4);
            for y in 0..ICON_SIZE {
                let start = (y * width + i * ICON_SIZE) * 4;
                pixels.extend_from_slice(&raw[start..start + ICON_SIZE * 4]);
            }
            let color = egui::ColorImage::from_rgba_unmultiplied([ICON_SIZE, ICON_SIZE], &pixels);
            ctx.load_texture(format!("icon{i}"), color, egui::TextureOptions::LINEAR)
        })
        .collect()
}

/// Иконка окна (в заголовке и на панели задач). Иконка самого exe вшивается в build.rs.
fn window_icon() -> egui::IconData {
    match image::load_from_memory(include_bytes!("app_icon.png")) {
        Ok(img) => {
            let img = img.to_rgba8();
            egui::IconData {
                width: img.width(),
                height: img.height(),
                rgba: img.into_raw(),
            }
        }
        Err(_) => egui::IconData::default(),
    }
}

// ==================== вспомогательное ====================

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

/// Длинный путь → «C:\…\последние символы».
fn shorten_path(path: &str, max_chars: usize) -> String {
    let count = path.chars().count();
    if count <= max_chars {
        return path.to_string();
    }
    let tail: String = path.chars().skip(count - (max_chars - 1)).collect();
    format!("…{tail}")
}

// ==================== оформление ====================

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = th().bg;
    visuals.window_fill = th().surface;
    visuals.extreme_bg_color = th().tile;
    visuals.faint_bg_color = th().surface;
    visuals.selection.bg_fill = th().selected;
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
    });
}

/// Если есть Segoe UI (Windows) — используем его, как в Telegram Desktop.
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
            .with_inner_size([1180.0, 680.0])
            .with_min_inner_size([1000.0, 600.0])
            .with_icon(window_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Zapret App",
        options,
        Box::new(move |cc| Ok(Box::new(ZapretApp::new(cc, autostart, shots_dir)))),
    )
}
