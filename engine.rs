//! Логика работы с zapret: поиск папки, перебор стратегий, запуск и остановка.
//! Здесь нет ничего про интерфейс — состояние читается через `Engine::snapshot`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// Сколько ждём после запуска стратегии, прежде чем проверять сайты.
const WARMUP: Duration = Duration::from_secs(3);
/// Таймаут одного запроса при проверке.
const PROBE_TIMEOUT: Duration = Duration::from_secs(4);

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
}

#[derive(Clone, Default)]
pub struct Engine {
    shared: Arc<Mutex<Shared>>,
    cancel: Arc<AtomicBool>,
}

fn lock(m: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    pub fn snapshot(&self) -> Shared {
        lock(&self.shared).clone()
    }

    pub fn fail(&self, message: &str) {
        lock(&self.shared).phase = Phase::Error(message.to_string());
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
        }
        thread::spawn(stop_zapret);
    }

    /// Перебрать все стратегии, выбрать лучшую и подключиться.
    pub fn start_auto(&self, dir: PathBuf, strategies: Vec<String>, hosts: Vec<String>) {
        if !self.begin(strategies.len()) {
            return;
        }
        let shared = self.shared.clone();
        let cancel = self.cancel.clone();
        thread::spawn(move || run_auto(&shared, &cancel, &dir, &strategies, &hosts));
    }

    /// Запустить одну выбранную вручную стратегию.
    pub fn start_manual(&self, dir: PathBuf, strategy: String) {
        if !self.begin(1) {
            return;
        }
        let shared = self.shared.clone();
        let cancel = self.cancel.clone();
        thread::spawn(move || run_manual(&shared, &cancel, &dir, &strategy));
    }

    fn begin(&self, steps: usize) -> bool {
        let mut s = lock(&self.shared);
        if s.phase == Phase::Testing {
            return false;
        }
        *s = Shared {
            phase: Phase::Testing,
            steps,
            ..Shared::default()
        };
        self.cancel.store(false, Ordering::SeqCst);
        true
    }
}

fn run_auto(
    shared: &Mutex<Shared>,
    cancel: &AtomicBool,
    dir: &Path,
    strategies: &[String],
    hosts: &[String],
) {
    stop_zapret();
    let total = strategies.len().max(1);
    let mut results: Vec<StrategyResult> = Vec::new();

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

        if launch(dir, name).is_ok() {
            if sleep_cancelable(cancel, WARMUP) {
                stop_zapret();
                break;
            }
            let (reachable, ping_ms) = probe_hosts(hosts, PROBE_TIMEOUT);
            results.push(StrategyResult {
                name: name.clone(),
                reachable,
                total: hosts.len(),
                ping_ms,
                score: score(reachable, hosts.len(), ping_ms),
            });
            rank(&mut results);
            lock(shared).results = results.clone();
        }

        stop_zapret();
        sleep_cancelable(cancel, Duration::from_millis(500));
        lock(shared).progress = (i + 1) as f32 / total as f32;
    }

    if cancel.load(Ordering::SeqCst) {
        stop_zapret();
        let mut s = lock(shared);
        s.phase = Phase::Idle;
        s.progress = 0.0;
        return;
    }

    let best = results.iter().find(|r| r.score > 0).map(|r| r.name.clone());
    let mut s = lock(shared);
    match best {
        Some(name) => match launch(dir, &name) {
            Ok(()) => {
                s.phase = Phase::Connected;
                s.active = Some(name);
                s.progress = 1.0;
            }
            Err(e) => s.phase = Phase::Error(e),
        },
        None => s.phase = Phase::Error("Ни одна стратегия не помогла".to_string()),
    }
}

fn run_manual(shared: &Mutex<Shared>, cancel: &AtomicBool, dir: &Path, name: &str) {
    {
        let mut s = lock(shared);
        s.step = 1;
        s.current = name.to_string();
    }
    stop_zapret();
    let launched = launch(dir, name);
    let cancelled = launched.is_ok() && sleep_cancelable(cancel, Duration::from_secs(1));
    if cancelled {
        stop_zapret();
    }
    let mut s = lock(shared);
    match launched {
        _ if cancelled => {
            s.phase = Phase::Idle;
            s.progress = 0.0;
        }
        Ok(()) => {
            s.phase = Phase::Connected;
            s.active = Some(name.to_string());
            s.progress = 1.0;
        }
        Err(e) => s.phase = Phase::Error(e),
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

fn hide(cmd: &mut Command) -> &mut Command {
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

/// Открывает все хосты параллельно. Возвращает (сколько ответили, средний отклик в мс).
/// Ответом считается любой HTTP-статус: сайт, который отдаёт 403 боту, всё равно доступен.
pub fn probe_hosts(hosts: &[String], timeout: Duration) -> (usize, u64) {
    let client = match reqwest::blocking::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::limited(3))
        .user_agent("Mozilla/5.0 zapret-app")
        .build()
    {
        Ok(c) => c,
        Err(_) => return (0, 0),
    };

    let times: Vec<Option<u64>> = thread::scope(|s| {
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
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or(None))
            .collect()
    });

    let ok: Vec<u64> = times.into_iter().flatten().collect();
    if ok.is_empty() {
        return (0, 0);
    }
    let avg = ok.iter().sum::<u64>() / ok.len() as u64;
    (ok.len(), avg)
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

/// Ищет zapret: сначала сохранённый путь, потом рядом с exe и в типовых местах.
pub fn find_zapret(saved: Option<&str>) -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = saved {
        candidates.push(PathBuf::from(p));
    }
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
    }

    #[test]
    fn no_strategies_ends_with_error() {
        let e = Engine::default();
        // Пустой список стратегий: сразу получаем ошибку «ничего не помогло».
        e.start_auto(PathBuf::from("."), vec![], vec![]);
        for _ in 0..50 {
            if e.snapshot().phase != Phase::Testing {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert!(matches!(e.snapshot().phase, Phase::Error(_)));
    }
}
