//! Логика работы с zapret: поиск папки, перебор стратегий, запуск и остановка.
//! Здесь нет ничего про интерфейс — состояние читается через `Engine::snapshot`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// Сколько ждём после запуска стратегии, прежде чем проверять сайты.
const WARMUP: Duration = Duration::from_secs(4);
/// Таймаут одного запроса при проверке.
const PROBE_TIMEOUT: Duration = Duration::from_secs(8);
/// Если с обычным таймаутом ничего не открылось, повторяем подбор с этим (медленная сеть).
const SLOW_PROBE_TIMEOUT: Duration = Duration::from_secs(20);
/// Как часто проверяем связь, пока подключены.
const MONITOR_INTERVAL: Duration = Duration::from_secs(60);
/// Сколько строк храним в журнале.
const LOG_LIMIT: usize = 300;

static START: OnceLock<Instant> = OnceLock::new();

fn stamp() -> String {
    let secs = START.get_or_init(Instant::now).elapsed().as_secs();
    format!("[{:02}:{:02}]", secs / 60, secs % 60)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    Testing,
    Connected,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct StrategyResult {
    pub name: String,
    pub reachable: usize,
    pub total: usize,
    pub ping_ms: u64,
    pub score: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Shared {
    pub phase: Phase,
    /// 0.0..=1.0
    pub progress: f32,
    pub step: usize,
    pub steps: usize,
    pub current: String,
    pub results: Vec<StrategyResult>,
    /// Стратегия, которая работает прямо сейчас.
    pub active: Option<String>,
    /// Журнал событий.
    pub log: Vec<String>,
    /// Результат последней проверки по каждому адресу.
    pub hosts: Vec<HostResult>,
    /// Идёт проверка адресов прямо сейчас.
    pub probing: bool,
}

/// Ответил ли адрес и за сколько миллисекунд.
#[derive(Clone, Debug, PartialEq)]
pub struct HostResult {
    pub host: String,
    pub ms: Option<u64>,
}

/// Всё, что нужно, чтобы запустить подбор (и повторить его при потере связи).
#[derive(Clone, Debug)]
pub struct RunConfig {
    pub dir: PathBuf,
    pub strategies: Vec<String>,
    pub hosts: Vec<String>,
    /// Стратегия из прошлого запуска: сначала пробуем её.
    pub preferred: Option<String>,
}

#[derive(Clone, Default)]
pub struct Engine {
    shared: Arc<Mutex<Shared>>,
    cancel: Arc<AtomicBool>,
    config: Arc<Mutex<Option<RunConfig>>>,
    reconnect: Arc<AtomicBool>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn push_log(s: &mut Shared, msg: &str) {
    s.log.push(format!("{} {msg}", stamp()));
    if s.log.len() > LOG_LIMIT {
        let extra = s.log.len() - LOG_LIMIT;
        s.log.drain(..extra);
    }
}

fn log(shared: &Mutex<Shared>, msg: &str) {
    push_log(&mut lock(shared), msg);
}

impl Engine {
    pub fn snapshot(&self) -> Shared {
        lock(&self.shared).clone()
    }

    /// Дописать строку в журнал (из интерфейса и других модулей).
    pub fn log_msg(&self, msg: &str) {
        log(&self.shared, msg);
    }

    pub fn fail(&self, message: &str) {
        let mut s = lock(&self.shared);
        s.phase = Phase::Error(message.to_string());
        push_log(&mut s, &format!("Ошибка: {message}"));
    }

    /// Правдоподобное состояние «подключено» для скриншотов (`--screenshot`).
    pub fn set_demo(&self) {
        let row = |name: &str, reachable: usize, ping_ms: u64| StrategyResult {
            name: name.to_string(),
            reachable,
            total: 19,
            ping_ms,
            score: score(reachable, 19, ping_ms),
        };
        let mut s = lock(&self.shared);
        s.phase = Phase::Connected;
        s.active = Some("general (ALT2).bat".to_string());
        s.progress = 1.0;
        s.results = vec![
            row("general (ALT2).bat", 19, 142),
            row("general (ALT).bat", 19, 380),
            row("general.bat", 17, 210),
            row("general (FAKE TLS).bat", 9, 460),
            row("general (ALT3).bat", 0, 0),
        ];
        let mut seed = 7u64;
        s.hosts = crate::catalog::hosts_with(&[])
            .into_iter()
            .map(|host| {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let ms = if host.contains("tiktok") {
                    None
                } else {
                    Some(90 + (seed >> 33) % 260)
                };
                HostResult { host, ms }
            })
            .collect();
        push_log(&mut s, "Подбор: стратегий 4, адресов для проверки 20");
        push_log(
            &mut s,
            "general (ALT2).bat: доступно 19/19, отклик 142 мс, баллов 96",
        );
        push_log(&mut s, "Подключено: general (ALT2).bat");
    }

    /// Включить или выключить автоматическое переподключение.
    pub fn set_auto_reconnect(&self, on: bool) {
        self.reconnect.store(on, Ordering::SeqCst);
    }

    /// Прервать подбор стратегии.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Остановить zapret.
    pub fn disconnect(&self) {
        {
            let mut s = lock(&self.shared);
            s.phase = Phase::Idle;
            s.active = None;
            s.progress = 0.0;
            push_log(&mut s, "Отключено");
        }
        thread::spawn(stop_zapret);
    }

    /// Перебрать стратегии, выбрать лучшую и подключиться.
    pub fn start_auto(&self, cfg: RunConfig) {
        if !self.begin(cfg.strategies.len()) {
            return;
        }
        *lock(&self.config) = Some(cfg.clone());
        let shared = self.shared.clone();
        let cancel = self.cancel.clone();
        thread::spawn(move || run_auto(&shared, &cancel, &cfg));
    }

    /// Запустить одну выбранную вручную стратегию.
    pub fn start_manual(&self, dir: PathBuf, strategy: String) {
        if !self.begin(1) {
            return;
        }
        *lock(&self.config) = None;
        let shared = self.shared.clone();
        let cancel = self.cancel.clone();
        thread::spawn(move || run_manual(&shared, &cancel, &dir, &strategy));
    }

    /// Фоновая проверка связи: если сайты перестали открываться, подбор запускается заново.
    /// Вызывать один раз при старте программы.
    pub fn spawn_monitor(&self) {
        let engine = self.clone();
        thread::spawn(move || {
            let mut fails = 0u8;
            loop {
                thread::sleep(MONITOR_INTERVAL);
                if !engine.reconnect.load(Ordering::SeqCst)
                    || engine.snapshot().phase != Phase::Connected
                {
                    fails = 0;
                    continue;
                }
                // Ручной режим не переподбираем: конфиг есть только у авто-режима.
                let Some(cfg) = lock(&engine.config).clone() else {
                    continue;
                };
                if cfg.hosts.is_empty() {
                    continue;
                }
                let (ok, _) = probe_and_store(&engine.shared, &cfg.hosts, PROBE_TIMEOUT);
                if ok * 2 >= cfg.hosts.len() {
                    fails = 0;
                    continue;
                }
                fails += 1;
                engine.log_msg(&format!(
                    "Связь ухудшилась: доступно {ok} из {}",
                    cfg.hosts.len()
                ));
                if fails >= 2 && engine.snapshot().phase == Phase::Connected {
                    fails = 0;
                    engine.log_msg("Связь пропала — подбираю стратегию заново");
                    engine.start_auto(RunConfig {
                        preferred: None,
                        ..cfg
                    });
                }
            }
        });
    }

    fn begin(&self, steps: usize) -> bool {
        let mut s = lock(&self.shared);
        if s.phase == Phase::Testing {
            return false;
        }
        let log = std::mem::take(&mut s.log);
        let hosts = std::mem::take(&mut s.hosts);
        *s = Shared {
            phase: Phase::Testing,
            steps,
            log,
            hosts,
            ..Shared::default()
        };
        self.cancel.store(false, Ordering::SeqCst);
        true
    }
}

fn mark_cancelled(shared: &Mutex<Shared>) {
    stop_zapret();
    let mut s = lock(shared);
    s.phase = Phase::Idle;
    s.progress = 0.0;
    push_log(&mut s, "Подбор остановлен");
}

fn run_auto(shared: &Mutex<Shared>, cancel: &AtomicBool, cfg: &RunConfig) {
    let RunConfig {
        dir,
        strategies,
        hosts,
        preferred,
    } = cfg;
    stop_zapret();
    log(
        shared,
        &format!(
            "Подбор: стратегий {}, адресов для проверки {}",
            strategies.len(),
            hosts.len()
        ),
    );

    // Быстрый путь: стратегия, которая сработала в прошлый раз.
    if let Some(pref) = preferred.as_ref().filter(|p| strategies.contains(p)) {
        log(shared, &format!("Пробую запомненную стратегию: {pref}"));
        {
            let mut s = lock(shared);
            s.step = 1;
            s.current = pref.clone();
        }
        if launch(dir, pref).is_ok() {
            if sleep_cancelable(cancel, WARMUP) {
                return mark_cancelled(shared);
            }
            let (reachable, ping_ms) = probe_and_store(shared, hosts, PROBE_TIMEOUT);
            if !hosts.is_empty() && reachable * 2 >= hosts.len() {
                let mut s = lock(shared);
                s.results = vec![StrategyResult {
                    name: pref.clone(),
                    reachable,
                    total: hosts.len(),
                    ping_ms,
                    score: score(reachable, hosts.len(), ping_ms),
                }];
                s.phase = Phase::Connected;
                s.active = Some(pref.clone());
                s.progress = 1.0;
                push_log(&mut s, &format!("Подключено: {pref}"));
                return;
            }
            log(
                shared,
                "Запомненная стратегия больше не помогает, начинаю полный подбор",
            );
        }
        stop_zapret();
    }

    let total = strategies.len().max(1);
    let mut results: Vec<StrategyResult> = Vec::new();

    let mut slow_used = false;

    // Первый проход — обычный. Если ни одна стратегия ничего не открыла (медленная сеть,
    // отклик в секунды), повторяем всё с большим ожиданием, а не сдаёмся.
    for (pass, timeout) in [PROBE_TIMEOUT, SLOW_PROBE_TIMEOUT].into_iter().enumerate() {
        if pass > 0 {
            slow_used = true;
            results.clear();
            log(
                shared,
                "Ни одна стратегия не сработала — сеть медленная, повторяю с большим ожиданием",
            );
        }
        for (i, name) in strategies.iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                break;
            }
            {
                let mut s = lock(shared);
                s.step = i + 1;
                s.current = name.clone();
                s.progress = i as f32 / total as f32;
            }

            match launch(dir, name) {
                Ok(()) => {
                    if sleep_cancelable(cancel, WARMUP) {
                        break;
                    }
                    let (reachable, ping_ms) = probe_and_store(shared, hosts, timeout);
                    let points = score(reachable, hosts.len(), ping_ms);
                    log(
                        shared,
                        &format!(
                            "{name}: доступно {reachable}/{}, отклик {ping_ms} мс, баллов {points}",
                            hosts.len()
                        ),
                    );
                    results.push(StrategyResult {
                        name: name.clone(),
                        reachable,
                        total: hosts.len(),
                        ping_ms,
                        score: points,
                    });
                    rank(&mut results);
                    lock(shared).results = results.clone();
                }
                Err(e) => log(shared, &e),
            }

            stop_zapret();
            sleep_cancelable(cancel, Duration::from_millis(500));
            lock(shared).progress = (i + 1) as f32 / total as f32;
        }

        if cancel.load(Ordering::SeqCst) || results.iter().any(|r| r.score > 0) {
            break;
        }
    }

    if cancel.load(Ordering::SeqCst) {
        return mark_cancelled(shared);
    }

    let best = results.iter().find(|r| r.score > 0).map(|r| r.name.clone());
    let mut s = lock(shared);
    match best {
        Some(name) => match launch(dir, &name) {
            Ok(()) => {
                push_log(&mut s, &format!("Подключено: {name}"));
                s.phase = Phase::Connected;
                s.active = Some(name);
                s.progress = 1.0;
                drop(s);
                // Перепроверяем адреса уже с выбранной стратегией, чтобы плитки показывали правду.
                if !sleep_cancelable(cancel, WARMUP) {
                    let timeout = if slow_used {
                        SLOW_PROBE_TIMEOUT
                    } else {
                        PROBE_TIMEOUT
                    };
                    let results = probe_each(hosts, timeout);
                    let mut s = lock(shared);
                    if s.phase == Phase::Connected {
                        s.hosts = results;
                    }
                }
            }
            Err(e) => {
                push_log(&mut s, &e);
                s.phase = Phase::Error(e);
            }
        },
        None => {
            let msg =
                "Ни одна стратегия не помогла. Скачай свежий zapret и проверь права администратора";
            push_log(&mut s, msg);
            s.phase = Phase::Error(msg.to_string());
        }
    }
}

fn run_manual(shared: &Mutex<Shared>, cancel: &AtomicBool, dir: &Path, name: &str) {
    {
        let mut s = lock(shared);
        s.step = 1;
        s.current = name.to_string();
        push_log(&mut s, &format!("Запускаю стратегию вручную: {name}"));
    }
    stop_zapret();
    let launched = launch(dir, name);
    let cancelled = launched.is_ok() && sleep_cancelable(cancel, Duration::from_secs(1));
    if cancelled {
        return mark_cancelled(shared);
    }
    let mut s = lock(shared);
    match launched {
        Ok(()) => {
            s.phase = Phase::Connected;
            s.active = Some(name.to_string());
            s.progress = 1.0;
            push_log(&mut s, &format!("Подключено: {name}"));
        }
        Err(e) => {
            push_log(&mut s, &e);
            s.phase = Phase::Error(e);
        }
    }
}

/// Спит `total`, просыпаясь для проверки отмены. `true` — если отменили.
fn sleep_cancelable(cancel: &AtomicBool, total: Duration) -> bool {
    let step = Duration::from_millis(100);
    let mut left = total;
    while left > Duration::ZERO {
        if cancel.load(Ordering::SeqCst) {
            return true;
        }
        let d = step.min(left);
        thread::sleep(d);
        left -= d;
    }
    cancel.load(Ordering::SeqCst)
}

// ==================== процессы ====================

/// Запускает процесс без мигающего чёрного окна (на Windows).
pub fn hide(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Запустить .bat-стратегию в свёрнутом окне.
pub fn launch(dir: &Path, bat: &str) -> Result<(), String> {
    let mut cmd = Command::new("cmd");
    cmd.args(["/c", "start", "", "/min"])
        .arg(dir.join(bat))
        .current_dir(dir);
    let status = hide(&mut cmd)
        .status()
        .map_err(|e| format!("Не удалось запустить {bat}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{bat}: код выхода {}", status.code().unwrap_or(-1)))
    }
}

pub fn stop_zapret() {
    for exe in ["winws2.exe", "winws.exe"] {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/f", "/im", exe]);
        let _ = hide(&mut cmd).output();
    }
}

// ==================== проверка сайтов ====================

/// Открывает все хосты параллельно и возвращает результат по каждому.
/// Ответом считается любой HTTP-статус: сайт, который отдаёт 403 боту, всё равно доступен.
pub fn probe_each(hosts: &[String], timeout: Duration) -> Vec<HostResult> {
    let client = match reqwest::blocking::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::limited(3))
        .user_agent("Mozilla/5.0 zapret-app")
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return hosts
                .iter()
                .map(|h| HostResult {
                    host: h.clone(),
                    ms: None,
                })
                .collect()
        }
    };

    thread::scope(|s| {
        let handles: Vec<_> = hosts
            .iter()
            .map(|host| {
                let client = client.clone();
                s.spawn(move || {
                    let start = Instant::now();
                    client
                        .get(format!("https://{host}"))
                        .send()
                        .ok()
                        .map(|_| start.elapsed().as_millis() as u64)
                })
            })
            .collect();
        hosts
            .iter()
            .zip(handles)
            .map(|(host, handle)| HostResult {
                host: host.clone(),
                ms: handle.join().unwrap_or(None),
            })
            .collect()
    })
}

/// (сколько ответили, средний отклик в мс).
pub fn summarize(results: &[HostResult]) -> (usize, u64) {
    let ok: Vec<u64> = results.iter().filter_map(|r| r.ms).collect();
    if ok.is_empty() {
        return (0, 0);
    }
    (ok.len(), ok.iter().sum::<u64>() / ok.len() as u64)
}

/// Проверка с отметкой «идёт проверка» для интерфейса; результат сохраняется в `Shared`.
fn probe_and_store(shared: &Mutex<Shared>, hosts: &[String], timeout: Duration) -> (usize, u64) {
    lock(shared).probing = true;
    let results = probe_each(hosts, timeout);
    let summary = summarize(&results);
    let mut s = lock(shared);
    s.hosts = results;
    s.probing = false;
    summary
}

/// Оценка 0..=100: 80 баллов за долю доступных адресов и до 20 за скорость.
pub fn score(reachable: usize, total: usize, avg_ms: u64) -> u32 {
    if total == 0 || reachable == 0 {
        return 0;
    }
    let coverage = (reachable.min(total) * 80 / total) as u32;
    let speed = match avg_ms {
        0..=299 => 20,
        300..=799 => 12,
        800..=1499 => 6,
        _ => 0,
    };
    coverage + speed
}

/// Лучшие сверху; при равных баллах — с меньшим откликом.
pub fn rank(results: &mut [StrategyResult]) {
    results.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(a.ping_ms.cmp(&b.ping_ms))
            .then(a.name.cmp(&b.name))
    });
}

// ==================== папка zapret ====================

pub fn is_valid_zapret(path: &Path) -> bool {
    let bin = path.join("bin");
    bin.join("winws2.exe").exists() || bin.join("winws.exe").exists()
}

/// Папки вида `zapret-v1.9.7`, скачанные самой программой, самые свежие первыми.
fn downloaded_dirs(exe_dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(exe_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("zapret-v"))
        })
        .collect();
    dirs.sort();
    dirs.reverse();
    dirs
}

/// Ищет zapret: сохранённый путь, скачанные программой папки, потом типовые места.
pub fn find_zapret(saved: Option<&str>) -> Option<PathBuf> {
    let exe_dir = exe_dir();

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = saved {
        candidates.push(PathBuf::from(p));
    }
    candidates.extend(downloaded_dirs(&exe_dir));
    candidates.extend([
        exe_dir.join("zapret"),
        exe_dir.join("zapret-discord-youtube"),
        exe_dir.join("zapret-discord-youtube-2.0.0"),
        PathBuf::from("C:\\zapret"),
        PathBuf::from("C:\\zapret-discord-youtube"),
        PathBuf::from("D:\\zapret"),
        PathBuf::from("D:\\zapret-discord-youtube"),
        PathBuf::from("."),
    ]);
    candidates.into_iter().find(|p| is_valid_zapret(p))
}

/// Папка, где лежит exe.
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Подходит ли файл как стратегия (служебные .bat пропускаем).
pub fn is_strategy_file(file_name: &str) -> bool {
    let n = file_name.to_lowercase();
    n.ends_with(".bat")
        && !["service", "test", "diagnostic", "help", "update"]
            .iter()
            .any(|bad| n.contains(bad))
}

pub fn load_strategies(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| is_strategy_file(n))
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn res(name: &str, score: u32, ping: u64) -> StrategyResult {
        StrategyResult {
            name: name.into(),
            reachable: 0,
            total: 0,
            ping_ms: ping,
            score,
        }
    }

    fn cfg(strategies: Vec<String>, preferred: Option<String>) -> RunConfig {
        RunConfig {
            dir: PathBuf::from("."),
            strategies,
            hosts: vec![],
            preferred,
        }
    }

    fn wait_not_testing(e: &Engine) {
        for _ in 0..80 {
            if e.snapshot().phase != Phase::Testing {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn score_bounds() {
        assert_eq!(score(0, 5, 10), 0);
        assert_eq!(score(3, 0, 10), 0);
        assert_eq!(score(5, 5, 100), 100);
        assert_eq!(score(1, 2, 2000), 40);
        assert_eq!(score(9, 5, 100), 100); // не больше 100
    }

    #[test]
    fn faster_is_better() {
        assert!(score(3, 3, 100) > score(3, 3, 900));
        assert!(score(3, 3, 900) > score(3, 3, 3000));
    }

    #[test]
    fn rank_sorts_by_score_then_ping() {
        let mut r = vec![res("a", 50, 10), res("b", 90, 500), res("c", 90, 100)];
        rank(&mut r);
        let names: Vec<_> = r.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["c", "b", "a"]);
    }

    #[test]
    fn strategy_filter() {
        assert!(is_strategy_file("general.bat"));
        assert!(is_strategy_file("general (ALT2).BAT"));
        assert!(!is_strategy_file("service.bat"));
        assert!(!is_strategy_file("check_updates.bat"));
        assert!(!is_strategy_file("test zapret.bat"));
        assert!(!is_strategy_file("readme.txt"));
    }

    #[test]
    fn load_strategies_from_dir() {
        let dir = std::env::temp_dir().join(format!("zapret-app-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["b.bat", "a.bat", "service_install.bat", "notes.txt"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        assert_eq!(load_strategies(&dir), ["a.bat", "b.bat"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn invalid_dir_is_not_zapret() {
        assert!(!is_valid_zapret(Path::new("/definitely/not/here")));
    }

    #[test]
    fn engine_starts_idle_and_reports_errors() {
        let e = Engine::default();
        assert_eq!(e.snapshot().phase, Phase::Idle);
        e.fail("boom");
        assert_eq!(e.snapshot().phase, Phase::Error("boom".into()));
        assert!(e.snapshot().log.iter().any(|l| l.contains("boom")));
    }

    #[test]
    fn no_strategies_ends_with_error() {
        let e = Engine::default();
        e.start_auto(cfg(vec![], None));
        wait_not_testing(&e);
        assert!(matches!(e.snapshot().phase, Phase::Error(_)));
    }

    #[test]
    fn unknown_preferred_strategy_is_ignored() {
        let e = Engine::default();
        e.start_auto(cfg(vec![], Some("gone.bat".into())));
        wait_not_testing(&e);
        // Запомненной стратегии нет в списке — идём в полный подбор и получаем ошибку.
        assert!(matches!(e.snapshot().phase, Phase::Error(_)));
    }

    #[test]
    fn log_survives_new_run_and_is_capped() {
        let e = Engine::default();
        for i in 0..(LOG_LIMIT + 20) {
            e.log_msg(&format!("line {i}"));
        }
        e.start_auto(cfg(vec![], None));
        wait_not_testing(&e);
        let log = e.snapshot().log;
        assert!(log.len() <= LOG_LIMIT);
        assert!(log.iter().any(|l| l.contains("line 319")));
    }

    #[test]
    fn disconnect_resets_state() {
        let e = Engine::default();
        e.disconnect();
        let s = e.snapshot();
        assert_eq!(s.phase, Phase::Idle);
        assert!(s.active.is_none());
    }
}
