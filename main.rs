use eframe::egui;
use std::process::{Command, Child};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use std::path::{Path, PathBuf};
use std::fs;
use std::net::ToSocketAddrs;
use std::time::{SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};

// ==================== ПРИЛОЖЕНИЯ ====================

#[derive(Clone, Debug)]
struct App {
    name: String,
    icon: String,
    selected: bool,
    domains: Vec<String>,
    processes: Vec<String>,
}

impl App {
    fn new(name: &str, icon: &str, domains: Vec<&str>, processes: Vec<&str>) -> Self {
        Self {
            name: name.to_string(),
            icon: icon.to_string(),
            selected: false,
            domains: domains.iter().map(|s| s.to_string()).collect(),
            processes: processes.iter().map(|s| s.to_string()).collect(),
        }
    }
}

fn get_default_apps() -> Vec<App> {
    vec![
        App::new(
            "Discord",
            "💬",
            vec!["discord.com", "discord.gg", "discordapp.com", "discord.media"],
            vec!["Discord.exe", "DiscordPTB.exe", "DiscordCanary.exe"],
        ),
        App::new(
            "YouTube",
            "▶️",
            vec!["youtube.com", "googlevideo.com", "ytimg.com", "youtubei.googleapis.com"],
            vec![],
        ),
        App::new(
            "Roblox",
            "🎮",
            vec!["roblox.com", "robloxcorp.com"],
            vec!["RobloxPlayerBeta.exe", "RobloxStudioBeta.exe"],
        ),
        App::new(
            "Telegram",
            "✈️",
            vec!["telegram.org", "t.me", "telesco.pe"],
            vec!["Telegram.exe"],
        ),
        App::new(
            "Steam",
            "🎮",
            vec!["steampowered.com", "steamcommunity.com", "steamstatic.com"],
            vec!["steam.exe", "steamwebhelper.exe"],
        ),
        App::new(
            "Spotify",
            "🎵",
            vec!["spotify.com", "scdn.co", "spotifycdn.com"],
            vec!["Spotify.exe"],
        ),
        App::new(
            "Twitch",
            "📺",
            vec!["twitch.tv", "ttvnw.net", "jtvnw.net"],
            vec![],
        ),
        App::new(
            "Twitter/X",
            "🐦",
            vec!["twitter.com", "x.com", "twimg.com"],
            vec![],
        ),
        App::new(
            "Instagram",
            "📷",
            vec!["instagram.com", "cdninstagram.com"],
            vec![],
        ),
        App::new(
            "Все сайты",
            "🌐",
            vec![],
            vec![],
        ),
    ]
}

// ==================== СОСТОЯНИЕ ====================

#[derive(Clone, Debug, PartialEq)]
enum AppStatus {
    Disconnected,
    Testing,
    Connected,
    Error(String),
}

#[derive(Clone)]
struct StrategyResult {
    name: String,
    discord_ok: bool,
    youtube_ok: bool,
    roblox_ok: bool,
    ping_ms: u64,
    score: u32,
}

struct ZapretApp {
    status: AppStatus,
    selected_strategy: String,
    strategies: Vec<String>,
    test_results: Vec<StrategyResult>,
    current_test: String,
    zapret_path: String,
    child_process: Arc<Mutex<Option<Child>>>,
    test_progress: f32,
    apps: Vec<App>,
    show_all_apps: bool,
    active_page: String,
    profile_name: String,
    tool_message: String,
    logs: Vec<String>,
}

impl Default for ZapretApp {
    fn default() -> Self {
        let mut app = Self {
            status: AppStatus::Disconnected,
            selected_strategy: "авто".to_string(),
            strategies: Vec::new(),
            test_results: Vec::new(),
            current_test: String::new(),
            zapret_path: String::new(),
            child_process: Arc::new(Mutex::new(None)),
            test_progress: 0.0,
            apps: get_default_apps(),
            show_all_apps: false,
            active_page: "Главная".to_string(),
            profile_name: "default".to_string(),
            tool_message: String::new(),
            logs: vec!["Zapret App запущен".to_string()],
        };
        // По умолчанию выбираем основные
        app.apps[0].selected = true; // Discord
        app.apps[1].selected = true; // YouTube
        app.apps[2].selected = true; // Roblox
        app.find_zapret();
        app
    }
}

impl ZapretApp {
    fn find_zapret(&mut self) {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));

        let possible_paths = vec![
            exe_dir.join("zapret"),
            exe_dir.join("zapret-discord-youtube"),
            exe_dir.join("zapret-discord-youtube-2.0.0"),
            PathBuf::from("C:\\zapret"),
            PathBuf::from("C:\\zapret-discord-youtube"),
            PathBuf::from("D:\\zapret"),
            PathBuf::from("D:\\zapret-discord-youtube"),
        ];

        for path in &possible_paths {
            if path.exists() && self.is_valid_zapret(path) {
                self.zapret_path = path.to_string_lossy().to_string();
                self.load_strategies();
                return;
            }
        }

        let current = PathBuf::from(".");
        if self.is_valid_zapret(&current) {
            self.zapret_path = current.to_string_lossy().to_string();
            self.load_strategies();
        }
    }

    fn is_valid_zapret(&self, path: &Path) -> bool {
        let bin = path.join("bin");
        bin.join("winws2.exe").exists() || bin.join("winws.exe").exists()
    }

    fn load_strategies(&mut self) {
        self.strategies.clear();
        let path = Path::new(&self.zapret_path);

        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                let file_name = entry.file_name().to_string_lossy().to_string();
                if file_name.ends_with(".bat")
                    && !file_name.contains("service")
                    && !file_name.contains("test")
                    && !file_name.contains("diagnostic")
                    && !file_name.contains("help")
                    && !file_name.contains("check_updates")
                    && !file_name.contains("update")
                {
                    self.strategies.push(file_name);
                }
            }
        }
        self.strategies.sort();
    }

    fn get_selected_domains(&self) -> Vec<String> {
        let mut domains = Vec::new();
        for app in &self.apps {
            if app.selected {
                domains.extend(app.domains.clone());
            }
        }
        domains
    }

    fn get_selected_processes(&self) -> Vec<String> {
        let mut procs = Vec::new();
        for app in &self.apps {
            if app.selected {
                procs.extend(app.processes.clone());
            }
        }
        procs
    }

    fn has_selection(&self) -> bool {
        self.apps.iter().any(|a| a.selected)
    }

    fn start_testing(&mut self) {
        if self.strategies.is_empty() {
            self.status = AppStatus::Error("Стратегии не найдены".to_string());
            return;
        }

        if !self.has_selection() {
            self.status = AppStatus::Error("Выбери хотя бы одно приложение!".to_string());
            return;
        }

        self.status = AppStatus::Testing;
        self.test_results.clear();
        self.test_progress = 0.0;

        let strategies = self.strategies.clone();
        let zapret_path = self.zapret_path.clone();
        let child_process = self.child_process.clone();
        let selected_domains = self.get_selected_domains();

        thread::spawn(move || {
            let mut results = Vec::new();

            for (i, strategy) in strategies.iter().enumerate() {
                {
                    let mut proc = child_process.lock().unwrap();
                    *proc = None;
                }

                let bat_path = Path::new(&zapret_path).join(strategy);
                let child = Command::new("cmd")
                    .args(["/c", "start", "", bat_path.to_str().unwrap_or("")])
                    .spawn();

                if let Ok(mut c) = child {
                    thread::sleep(Duration::from_secs(3));

                    // Тестируем только выбранные домены
                    let mut all_ok = true;
                    let mut any_ok = false;

                    for domain in &selected_domains {
                        let url = format!("https://{}", domain);
                        let ok = test_site(&url, 3000);
                        if ok {
                            any_ok = true;
                        } else {
                            all_ok = false;
                        }
                    }

                    // Пинг
                    let start = Instant::now();
                    let _ = test_site("https://www.google.com", 2000);
                    let ping = start.elapsed().as_millis() as u64;

                    let _ = c.kill();

                    let score = if any_ok {
                        let mut s = 0;
                        if all_ok { s += 50; }
                        if ping < 100 { s += 30; }
                        else if ping < 300 { s += 15; }
                        if any_ok { s += 20; }
                        s
                    } else {
                        0
                    };

                    results.push(StrategyResult {
                        name: strategy.clone(),
                        discord_ok: any_ok,
                        youtube_ok: all_ok,
                        roblox_ok: all_ok,
                        ping_ms: ping,
                        score,
                    });
                }

                let _ = Command::new("taskkill")
                    .args(["/f", "/im", "winws2.exe"])
                    .output();
                let _ = Command::new("taskkill")
                    .args(["/f", "/im", "winws.exe"])
                    .output();

                thread::sleep(Duration::from_millis(500));
            }

            results.sort_by(|a, b| b.score.cmp(&a.score));

            if let Some(best) = results.first() {
                if best.score > 0 {
                    let bat_path = Path::new(&zapret_path).join(&best.name);
                    let _ = Command::new("cmd")
                        .args(["/c", "start", "", bat_path.to_str().unwrap_or("")])
                        .spawn();
                }
            }
        });
    }


    fn add_log(&mut self, message: impl Into<String>) {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs()).unwrap_or(0);
        self.logs.push(format!("[{stamp}] {}", message.into()));
        if self.logs.len() > 1000 {
            self.logs.drain(0..self.logs.len() - 1000);
        }
    }

    fn profile_path(name: &str) -> PathBuf {
        let safe: String = name.chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(40).collect();
        let safe = if safe.is_empty() { "default".to_string() } else { safe };
        PathBuf::from("profiles").join(format!("{safe}.json"))
    }

    fn save_profile(&mut self) {
        let path = Self::profile_path(&self.profile_name);
        let result = (|| -> Result<(), String> {
            fs::create_dir_all("profiles").map_err(|e| e.to_string())?;
            let data = serde_json::to_string_pretty(&self.apps).map_err(|e| e.to_string())?;
            fs::write(&path, data).map_err(|e| e.to_string())
        })();
        match result {
            Ok(()) => {
                self.tool_message = format!("Профиль сохранён: {}", path.display());
                self.add_log(self.tool_message.clone());
            }
            Err(e) => {
                self.tool_message = format!("Не удалось сохранить профиль: {e}");
                self.add_log(self.tool_message.clone());
            }
        }
    }

    fn load_profile(&mut self) {
        let path = Self::profile_path(&self.profile_name);
        match fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|data| serde_json::from_str::<Vec<App>>(&data).map_err(|e| e.to_string())) {
            Ok(apps) if !apps.is_empty() => {
                self.apps = apps;
                self.tool_message = format!("Профиль загружен: {}", path.display());
                self.add_log(self.tool_message.clone());
            }
            Ok(_) => self.tool_message = "Профиль пустой".to_string(),
            Err(e) => self.tool_message = format!("Ошибка загрузки профиля: {e}"),
        }
    }

    fn run_diagnostics(&mut self) {
        let mut lines = Vec::new();
        for host in ["github.com:443", "www.google.com:443", "discord.com:443"] {
            match host.to_socket_addrs() {
                Ok(mut addrs) => {
                    if let Some(addr) = addrs.next() {
                        lines.push(format!("OK  {host} → {addr}"));
                    } else {
                        lines.push(format!("FAIL {host}: DNS не вернул адреса"));
                    }
                }
                Err(e) => lines.push(format!("FAIL {host}: {e}")),
            }
        }
        let zapret_bin = Path::new(&self.zapret_path).join("bin");
        let binary_ok = zapret_bin.join("winws2.exe").exists()
            || zapret_bin.join("winws.exe").exists();
        lines.push(format!("{} Бинарный файл Zapret",
            if binary_ok { "OK" } else { "FAIL" }));
        self.tool_message = lines.join("\n");
        self.add_log("Выполнена диагностика сети и файлов");
    }

    fn check_updates(&mut self) {
        let result = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(6))
            .user_agent(concat!("Zapret-App/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| e.to_string())
            .and_then(|client| {
                client.get("https://api.github.com/repos/SpaceX-bit/Zapret-app/releases/latest")
                    .send().map_err(|e| e.to_string())?
                    .error_for_status().map_err(|e| e.to_string())?
                    .json::<serde_json::Value>().map_err(|e| e.to_string())
            });
        match result {
            Ok(json) => {
                let tag = json.get("tag_name").and_then(|v| v.as_str()).unwrap_or("unknown");
                let url = json.get("html_url").and_then(|v| v.as_str()).unwrap_or("");
                self.tool_message = format!("Последний релиз: {tag}\nТекущая версия: {}\n{url}\n\nАвтоматическая установка пока отключена: сначала требуется проверить подпись/хэш артефакта.", env!("CARGO_PKG_VERSION"));
                self.add_log(format!("Проверено обновление GitHub: {tag}"));
            }
            Err(e) => {
                self.tool_message = format!("Не удалось проверить обновления: {e}");
                self.add_log(self.tool_message.clone());
            }
        }
    }

    fn run_self_repair_check(&mut self) {
        let mut checks = Vec::new();
        let root = Path::new(&self.zapret_path);
        checks.push(("Папка Zapret", !self.zapret_path.is_empty() && root.is_dir()));
        checks.push(("bin/winws.exe или winws2.exe",
            root.join("bin/winws.exe").exists() || root.join("bin/winws2.exe").exists()));
        checks.push(("Найдены BAT-стратегии", !self.strategies.is_empty()));
        checks.push(("Папка profiles доступна", fs::create_dir_all("profiles").is_ok()));
        self.tool_message = checks.iter()
            .map(|(name, ok)| format!("{} {}", if *ok { "OK" } else { "FAIL" }, name))
            .collect::<Vec<_>>().join("\n");
        self.add_log("Выполнена проверка целостности (без изменения системных файлов)");
    }

    fn render_tools(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("professional_navigation").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for page in ["Главная", "Dashboard", "Live Logs", "Профили", "Диагностика", "Обновления", "Self-Repair"] {
                    if ui.selectable_label(self.active_page == page, page).clicked() {
                        self.active_page = page.to_string();
                    }
                }
            });
        });

        if self.active_page != "Главная" {
            self.render_tools(ctx);
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(16.0);
                ui.heading(format!("{}  /  Professional", self.active_page));
                ui.label(egui::RichText::new("Zapret App · v".to_owned() + env!("CARGO_PKG_VERSION"))
                    .color(egui::Color32::GRAY));
                ui.separator();
                match self.active_page.as_str() {
                    "Dashboard" => {
                        ui.heading("Состояние системы");
                        ui.label(format!("Статус: {:?}", self.status));
                        ui.label(format!("Путь Zapret: {}", if self.zapret_path.is_empty() { "не найден" } else { &self.zapret_path }));
                        ui.label(format!("Стратегий найдено: {}", self.strategies.len()));
                        ui.label(format!("Приложений выбрано: {}", self.apps.iter().filter(|a| a.selected).count()));
                        ui.label(format!("Записей журнала: {}", self.logs.len()));
                        if ui.button("Обновить проверку состояния").clicked() { self.run_self_repair_check(); }
                    }
                    "Профили" => {
                        ui.label("Профиль хранит выбранные приложения и их домены.");
                        ui.horizontal(|ui| {
                            ui.label("Имя:");
                            ui.text_edit_singleline(&mut self.profile_name);
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Сохранить профиль").clicked() { self.save_profile(); }
                            if ui.button("Загрузить профиль").clicked() { self.load_profile(); }
                        });
                        ui.label("Файлы профилей: ./profiles/*.json");
                    }
                    "Диагностика" => {
                        ui.label("Проверка DNS и наличия компонентов Zapret.");
                        if ui.button("Запустить диагностику").clicked() { self.run_diagnostics(); }
                    }
                    "Обновления" => {
                        ui.label("Проверка GitHub Releases для SpaceX-bit/Zapret-app.");
                        if ui.button("Проверить обновления").clicked() { self.check_updates(); }
                        ui.label("Обновление не устанавливается автоматически: установка включается только после проверки целостности релизных файлов.");
                    }
                    "Self-Repair" => {
                        ui.label("Безопасная проверка компонентов. Системные файлы автоматически не изменяются.");
                        if ui.button("Проверить проект").clicked() { self.run_self_repair_check(); }
                    }
                    "Live Logs" => {
                        ui.horizontal(|ui| {
                            if ui.button("Экспорт TXT").clicked() {
                                let result = fs::write("zapret-app.log", self.logs.join("\n"));
                                self.tool_message = match result {
                                    Ok(()) => "Журнал сохранён в zapret-app.log".to_string(),
                                    Err(e) => format!("Ошибка экспорта: {e}"),
                                };
                            }
                            if ui.button("Очистить журнал").clicked() { self.logs.clear(); }
                        });
                        egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                            for line in self.logs.iter().rev() {
                                ui.monospace(line);
                            }
                        });
                    }
                    _ => {
                        ui.label("Выбери раздел в верхней панели.");
                    }
                }
                if !self.tool_message.is_empty() {
                    ui.separator();
                    ui.label("Результат");
                    ui.add(egui::TextEdit::multiline(&mut self.tool_message)
                        .desired_rows(7).desired_width(f32::INFINITY));
                }
                ui.add_space(12.0);
                if ui.button("← На главную").clicked() {
                    self.active_page = "Главная".to_string();
                }
            });
        });
    }

    fn disconnect(&mut self) {
        let _ = Command::new("taskkill")
            .args(["/f", "/im", "winws2.exe"])
            .output();
        let _ = Command::new("taskkill")
            .args(["/f", "/im", "winws.exe"])
            .output();

        let mut proc = self.child_process.lock().unwrap();
        if let Some(ref mut c) = *proc {
            let _ = c.kill();
        }
        *proc = None;

        self.status = AppStatus::Disconnected;
        self.add_log("Отключение запрошено пользователем");
    }
}

// ==================== ТЕСТ САЙТА ====================

fn test_site(url: &str, timeout_ms: u64) -> bool {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_millis(timeout_ms))
        .danger_accept_invalid_certs(true)
        .build();

    match client {
        Ok(c) => match c.get(url).send() {
            Ok(resp) => resp.status().is_success() || resp.status().is_redirection(),
            Err(_) => false,
        },
        Err(_) => false,
    }
}

// ==================== GUI ====================

impl eframe::App for ZapretApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Тёмная тема
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = egui::Color32::from_rgb(12, 12, 18);
        style.visuals.window_fill = egui::Color32::from_rgb(12, 12, 18);
        style.visuals.extreme_bg_color = egui::Color32::from_rgb(20, 20, 30);
        style.visuals.faint_bg_color = egui::Color32::from_rgb(28, 28, 40);
        ctx.set_style(style);

        egui::CentralPanel::default().show(ctx, |ui| {
            // Скролл для всего контента
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(15.0);

                // ===== ЗАГОЛОВОК =====
                ui.vertical_centered(|ui| {
                    ui.heading(
                        egui::RichText::new("⚡ Zapret App")
                            .size(26.0)
                            .color(egui::Color32::from_rgb(255, 255, 255))
                    );
                    ui.add_space(3.0);
                    ui.label(
                        egui::RichText::new("Автовыбор стратегии под твои приложения")
                            .size(12.0)
                            .color(egui::Color32::from_rgb(140, 140, 155))
                    );
                });

                ui.add_space(20.0);

                // ===== СТАТУС =====
                ui.vertical_centered(|ui| {
                    let (status_text, status_color) = match &self.status {
                        AppStatus::Disconnected => ("🔴 Не подключено", egui::Color32::from_rgb(255, 85, 85)),
                        AppStatus::Testing => ("🟡 Тестирование...", egui::Color32::from_rgb(255, 200, 50)),
                        AppStatus::Connected => ("🟢 Подключено", egui::Color32::from_rgb(80, 255, 120)),
                        AppStatus::Error(e) => (Box::leak(e.clone().into_boxed_str()), egui::Color32::from_rgb(255, 100, 100)),
                    };

                    ui.label(
                        egui::RichText::new(status_text)
                            .size(20.0)
                            .color(status_color)
                            .strong()
                    );

                    if self.status == AppStatus::Testing {
                        ui.add_space(8.0);
                        ui.add(
                            egui::ProgressBar::new(self.test_progress)
                                .show_percentage()
                                .animate(true)
                                .desired_width(280.0)
                        );
                    }
                });

                ui.add_space(20.0);

                // ===== КНОПКА =====
                ui.vertical_centered(|ui| {
                    let btn_text = match self.status {
                        AppStatus::Disconnected | AppStatus::Error(_) => "  🔌  Подключить  ",
                        AppStatus::Testing => "  ⏳  Тестирование...  ",
                        AppStatus::Connected => "  🔌  Отключить  ",
                    };

                    let btn = egui::Button::new(
                        egui::RichText::new(btn_text)
                            .size(17.0)
                            .color(egui::Color32::from_rgb(15, 15, 20))
                            .strong()
                    )
                    .min_size(egui::vec2(200.0, 46.0))
                    .fill(egui::Color32::from_rgb(255, 255, 255))
                    .rounding(egui::Rounding::same(10.0));

                    if ui.add(btn).clicked() {
                        match self.status {
                            AppStatus::Disconnected | AppStatus::Error(_) => {
                                self.start_testing();
                            }
                            AppStatus::Connected => {
                                self.disconnect();
                            }
                            AppStatus::Testing => {}
                        }
                    }
                });

                ui.add_space(20.0);

                // ===== ВЫБОР ПРИЛОЖЕНИЙ =====
                ui.vertical_centered(|ui| {
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(22, 22, 32))
                        .rounding(egui::Rounding::same(14.0))
                        .inner_margin(egui::Margin::same(18.0))
                        .show(ui, |ui| {
                            ui.set_width(380.0);

                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("🎯 Приложения")
                                        .size(16.0)
                                        .color(egui::Color32::from_rgb(220, 220, 230))
                                        .strong()
                                );

                                // Кнопка "Все" / "Сброс"
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let all_selected = self.apps.iter().all(|a| a.selected);
                                    let btn_text = if all_selected { "Снять всё" } else { "Выбрать всё" };
                                    let btn = egui::Button::new(
                                        egui::RichText::new(btn_text)
                                            .size(11.0)
                                            .color(egui::Color32::from_rgb(180, 180, 190))
                                    )
                                    .fill(egui::Color32::from_rgb(40, 40, 55))
                                    .rounding(egui::Rounding::same(6.0));

                                    if ui.add(btn).clicked() {
                                        let new_val = !all_selected;
                                        for app in &mut self.apps {
                                            app.selected = new_val;
                                        }
                                    }
                                });
                            });

                            ui.add_space(10.0);

                            // Список приложений с чекбоксами
                            for i in 0..self.apps.len() {
                                let app = &mut self.apps[i];

                                let checked_color = egui::Color32::from_rgb(80, 255, 120);
                                let unchecked_color = egui::Color32::from_rgb(80, 80, 95);

                                ui.horizontal(|ui| {
                                    // Кастомный чекбокс
                                    let (rect, response) = ui.allocate_exact_size(
                                        egui::vec2(22.0, 22.0),
                                        egui::Sense::click(),
                                    );

                                    let painter = ui.painter_at(rect);
                                    let rounding = egui::Rounding::same(5.0);

                                    // Фон чекбокса
                                    let bg_color = if app.selected {
                                        egui::Color32::from_rgb(60, 200, 100)
                                    } else {
                                        egui::Color32::from_rgb(40, 40, 55)
                                    };
                                    painter.rect_filled(rect, rounding, bg_color);

                                    // Обводка
                                    let stroke_color = if response.hovered() {
                                        egui::Color32::from_rgb(120, 220, 150)
                                    } else {
                                        egui::Color32::from_rgb(60, 60, 75)
                                    };
                                    painter.rect_stroke(
                                        rect,
                                        rounding,
                                        egui::Stroke::new(1.5, stroke_color),
                                        egui::StrokeKind::Outside,
                                    );

                                    // Галочка
                                    if app.selected {
                                        painter.text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "✓",
                                            egui::FontId::proportional(14.0),
                                            egui::Color32::from_rgb(255, 255, 255),
                                        );
                                    }

                                    if response.clicked() {
                                        app.selected = !app.selected;
                                    }

                                    // Название
                                    let text_color = if app.selected {
                                        egui::Color32::from_rgb(240, 240, 250)
                                    } else {
                                        egui::Color32::from_rgb(130, 130, 145)
                                    };

                                    ui.add_space(8.0);
                                    ui.label(
                                        egui::RichText::new(format!("{}  {}", app.icon, app.name))
                                            .size(14.0)
                                            .color(text_color)
                                    );

                                    // Домены справа
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if !app.domains.is_empty() {
                                            ui.label(
                                                egui::RichText::new(format!("{} доменов", app.domains.len()))
                                                    .size(10.0)
                                                    .color(egui::Color32::from_rgb(90, 90, 105))
                                            );
                                        }
                                    });
                                });

                                ui.add_space(4.0);

                                // Разделитель
                                if i < self.apps.len() - 1 {
                                    ui.add(
                                        egui::Separator::default()
                                            .spacing(4.0)
                                            .shrink(4.0)
                                    );
                                    ui.add_space(4.0);
                                }
                            }
                        });
                });

                ui.add_space(15.0);

                // ===== ИНФО О ВЫБРАННЫХ =====
                let selected_count = self.apps.iter().filter(|a| a.selected).count();
                let selected_domains = self.get_selected_domains();

                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "Выбрано: {} приложений, {} доменов",
                            selected_count,
                            selected_domains.len()
                        ))
                        .size(11.0)
                        .color(egui::Color32::from_rgb(100, 100, 115))
                    );
                });

                ui.add_space(15.0);

                // ===== СТРАТЕГИИ =====
                ui.vertical_centered(|ui| {
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(22, 22, 32))
                        .rounding(egui::Rounding::same(14.0))
                        .inner_margin(egui::Margin::same(18.0))
                        .show(ui, |ui| {
                            ui.set_width(380.0);

                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("📋 Стратегия")
                                        .size(16.0)
                                        .color(egui::Color32::from_rgb(220, 220, 230))
                                        .strong()
                                );

                                if !self.zapret_path.is_empty() {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(
                                            egui::RichText::new("✓")
                                                .size(12.0)
                                                .color(egui::Color32::from_rgb(80, 255, 120))
                                        );
                                    });
                                }
                            });

                            ui.add_space(8.0);

                            if self.zapret_path.is_empty() {
                                ui.label(
                                    egui::RichText::new("⚠️ Zapret не найден")
                                        .size(13.0)
                                        .color(egui::Color32::from_rgb(255, 200, 50))
                                );
                                ui.add_space(5.0);
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.zapret_path)
                                            .desired_width(270.0)
                                            .hint_text("C:\\zapret-discord-youtube")
                                    );
                                    if ui.button("OK").clicked() {
                                        self.load_strategies();
                                    }
                                });
                            } else {
                                ui.label(
                                    egui::RichText::new(format!("📂 {}", self.zapret_path))
                                        .size(10.0)
                                        .color(egui::Color32::from_rgb(100, 100, 115))
                                );

                                ui.add_space(6.0);

                                ui.label(
                                    egui::RichText::new(format!("Режим: {}", self.selected_strategy))
                                        .size(13.0)
                                        .color(egui::Color32::from_rgb(200, 200, 215))
                                );

                                ui.add_space(5.0);

                                egui::ScrollArea::vertical()
                                    .max_height(120.0)
                                    .show(ui, |ui| {
                                        for strategy in &self.strategies {
                                            let is_selected = self.selected_strategy == *strategy;
                                            let text_color = if is_selected {
                                                egui::Color32::from_rgb(255, 255, 255)
                                            } else {
                                                egui::Color32::from_rgb(140, 140, 155)
                                            };

                                            let btn = egui::Button::new(
                                                egui::RichText::new(strategy)
                                                    .size(12.0)
                                                    .color(text_color)
                                            )
                                            .fill(if is_selected {
                                                egui::Color32::from_rgb(55, 55, 75)
                                            } else {
                                                egui::Color32::from_rgb(32, 32, 45)
                                            })
                                            .rounding(egui::Rounding::same(6.0));

                                            if ui.add(btn).clicked() {
                                                self.selected_strategy = strategy.clone();
                                            }
                                            ui.add_space(2.0);
                                        }
                                    });
                            }
                        });
                });

                ui.add_space(15.0);

                // ===== РЕЗУЛЬТАТЫ =====
                if !self.test_results.is_empty() {
                    ui.vertical_centered(|ui| {
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgb(22, 22, 32))
                            .rounding(egui::Rounding::same(14.0))
                            .inner_margin(egui::Margin::same(18.0))
                            .show(ui, |ui| {
                                ui.set_width(380.0);

                                ui.label(
                                    egui::RichText::new("🏆 Результаты теста")
                                        .size(16.0)
                                        .color(egui::Color32::from_rgb(220, 220, 230))
                                        .strong()
                                );
                                ui.add_space(10.0);

                                for (i, result) in self.test_results.iter().take(5).enumerate() {
                                    let medal = match i {
                                        0 => "🥇",
                                        1 => "🥈",
                                        2 => "🥉",
                                        _ => "  ",
                                    };

                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("{} {}", medal, result.name))
                                                .size(12.0)
                                                .color(egui::Color32::from_rgb(210, 210, 220))
                                        );

                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(
                                                egui::RichText::new(format!("{}ms | {} pts", result.ping_ms, result.score))
                                                    .size(11.0)
                                                    .color(egui::Color32::from_rgb(130, 130, 145))
                                            );
                                        });
                                    });
                                    ui.add_space(3.0);
                                }
                            });
                    });
                }

                ui.add_space(20.0);

                // ===== ФУТЕР =====
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new("Zapret App v1.1 | Rust + egui")
                            .size(9.0)
                            .color(egui::Color32::from_rgb(70, 70, 85))
                    );
                });

                ui.add_space(10.0);
            });
        });

        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

// ==================== MAIN ====================

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("⚡ Zapret App")
            .with_inner_size([440.0, 750.0])
            .with_min_inner_size([400.0, 600.0])
            .with_resizable(true),
        ..Default::default()
    };

    eframe::run_native(
        "Zapret App",
        options,
        Box::new(|_cc| Ok(Box::new(ZapretApp::default()))),
    )
}


#[cfg(test)]
mod professional_tests {
    use super::*;

    #[test]
    fn profile_path_does_not_allow_path_traversal() {
        let path = ZapretApp::profile_path("../../outside");
        assert_eq!(path.parent(), Some(Path::new("profiles")));
        assert!(path.file_name().unwrap().to_string_lossy().ends_with(".json"));
    }

    #[test]
    fn profile_path_has_safe_fallback() {
        let path = ZapretApp::profile_path("***");
        assert_eq!(path, PathBuf::from("profiles/default.json"));
    }

    #[test]
    fn default_app_selection_is_nonempty() {
        let app = ZapretApp::default();
        assert!(app.apps.iter().any(|a| a.selected));
    }
}
