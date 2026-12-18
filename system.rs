//! Системные вещи: права администратора, автозапуск, обновления программы и zapret.
//! Обходимся без лишних крейтов: используем schtasks, powershell и reqwest.

use crate::engine::{self, hide, Engine};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// Репозиторий этой программы (для проверки обновлений).
pub const APP_REPO: &str = "SpaceX-bit/Zapret-app";
/// Откуда скачивается zapret.
pub const ZAPRET_REPO: &str = "Flowseal/zapret-discord-youtube";
const TASK_NAME: &str = "ZapretApp";

// ==================== права администратора ====================

/// Одинарные кавычки для строк PowerShell.
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

pub fn is_admin() -> bool {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let mut cmd = Command::new("fsutil");
    cmd.args(["dirty", "query", &drive]);
    hide(&mut cmd)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Перезапускает программу с запросом UAC. `true` — новое окно запущено, текущее можно закрыть.
pub fn relaunch_as_admin(args: &[String]) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut script = format!(
        "Start-Process -FilePath {} -Verb RunAs",
        ps_quote(&exe.to_string_lossy())
    );
    if !args.is_empty() {
        let list: Vec<String> = args.iter().map(|a| ps_quote(a)).collect();
        script.push_str(&format!(" -ArgumentList {}", list.join(",")));
    }
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]);
    hide(&mut cmd)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

// ==================== автозапуск ====================

/// Автозапуск через планировщик с наивысшими правами: окно UAC при входе не появляется.
pub fn autostart_enabled() -> bool {
    let mut cmd = Command::new("schtasks");
    cmd.args(["/query", "/tn", TASK_NAME]);
    hide(&mut cmd)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let mut cmd = Command::new("schtasks");
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let run = format!("\"{}\" --autostart", exe.display());
        cmd.args([
            "/create", "/tn", TASK_NAME, "/tr", &run, "/sc", "onlogon", "/rl", "highest", "/delay",
            "0000:15", "/f",
        ]);
    } else {
        cmd.args(["/delete", "/tn", TASK_NAME, "/f"]);
    }
    let out = hide(&mut cmd).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let text = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if text.is_empty() {
            "не удалось изменить автозапуск (нужны права администратора)".to_string()
        } else {
            text
        })
    }
}

// ==================== разбор ответов GitHub ====================

/// Достаёт значение строкового поля из JSON без полноценного парсера:
/// первое вхождение `"key": "value"` после позиции `from`.
fn json_str_after(text: &str, key: &str, from: usize) -> Option<(String, usize)> {
    let pattern = format!("\"{key}\"");
    let start = from + text.get(from..)?.find(&pattern)? + pattern.len();
    let rest = text[start..].trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    let value_start = text.len() - rest.len();
    Some((rest[..end].to_string(), value_start + end))
}

pub fn find_json_str(text: &str, key: &str) -> Option<String> {
    json_str_after(text, key, 0).map(|(v, _)| v)
}

/// Первая ссылка на zip-архив среди файлов релиза.
pub fn pick_zip_url(release_json: &str) -> Option<String> {
    let mut pos = 0;
    while let Some((url, next)) = json_str_after(release_json, "browser_download_url", pos) {
        if url.to_lowercase().ends_with(".zip") {
            return Some(url);
        }
        pos = next;
    }
    None
}

fn parse_version(s: &str) -> Option<Vec<u64>> {
    let parts: Vec<u64> = s
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|p| {
            let digits: String = p.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .collect::<Option<_>>()?;
    (!parts.is_empty()).then_some(parts)
}

/// `true`, если `latest` новее `current` (понимает «v1.2.3»).
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(mut a), Some(mut b)) => {
            let len = a.len().max(b.len());
            a.resize(len, 0);
            b.resize(len, 0);
            a > b
        }
        _ => false,
    }
}

// ==================== сеть ====================

fn client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(timeout)
        .user_agent("zapret-app")
        .build()
        .map_err(|e| e.to_string())
}

fn get_text(url: &str) -> Result<String, String> {
    client(Duration::from_secs(15))?
        .get(url)
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .text()
        .map_err(|e| e.to_string())
}

fn latest_release_url(repo: &str) -> String {
    format!("https://api.github.com/repos/{repo}/releases/latest")
}

// ==================== обновление самой программы ====================

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
}

/// Фоновая проверка новой версии программы. Результат кладёт в `slot`, затем вызывает `done`.
pub fn spawn_update_check(
    slot: Arc<Mutex<Option<UpdateInfo>>>,
    done: impl FnOnce() + Send + 'static,
) {
    thread::spawn(move || {
        if let Ok(text) = get_text(&latest_release_url(APP_REPO)) {
            if let Some(tag) = find_json_str(&text, "tag_name") {
                if is_newer(&tag, env!("CARGO_PKG_VERSION")) {
                    let url = find_json_str(&text, "html_url")
                        .unwrap_or_else(|| format!("https://github.com/{APP_REPO}/releases"));
                    *slot.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(UpdateInfo { version: tag, url });
                    done();
                }
            }
        }
    });
}

// ==================== загрузка zapret ====================

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Job {
    #[default]
    Idle,
    Running(String),
    Done(PathBuf),
    Failed(String),
}

pub type JobHandle = Arc<Mutex<Job>>;

pub fn job_snapshot(job: &JobHandle) -> Job {
    job.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn job_set(job: &JobHandle, value: Job) {
    *job.lock().unwrap_or_else(|e| e.into_inner()) = value;
}

/// Скачивает свежий zapret в новую папку рядом с программой.
/// Старая папка не трогается, так что откатиться можно в любой момент.
pub fn spawn_download(job: JobHandle, engine: Engine) {
    if matches!(job_snapshot(&job), Job::Running(_)) {
        return;
    }
    job_set(&job, Job::Running("Ищу последнюю версию…".to_string()));
    thread::spawn(move || {
        let step = |text: &str| {
            engine.log_msg(text);
            job_set(&job, Job::Running(text.to_string()));
        };
        match download_zapret(&engine::exe_dir(), &step) {
            Ok(dir) => {
                engine.log_msg(&format!("zapret установлен: {}", dir.display()));
                job_set(&job, Job::Done(dir));
            }
            Err(e) => {
                engine.log_msg(&format!("Загрузка zapret не удалась: {e}"));
                job_set(&job, Job::Failed(e));
            }
        }
    });
}

fn download_zapret(root: &Path, step: &dyn Fn(&str)) -> Result<PathBuf, String> {
    let release = get_text(&latest_release_url(ZAPRET_REPO))
        .map_err(|e| format!("не удалось получить список релизов: {e}"))?;
    let tag = find_json_str(&release, "tag_name").ok_or("в ответе GitHub нет версии")?;
    let url = pick_zip_url(&release).ok_or("в релизе нет zip-архива")?;

    let target = root.join(format!("zapret-v{}", tag.trim_start_matches(['v', 'V'])));
    if let Some(ready) = find_zapret_root(&target) {
        step(&format!("Версия {tag} уже скачана"));
        return Ok(ready);
    }

    step(&format!("Скачиваю {tag}…"));
    let zip_path = root.join("zapret-download.zip");
    {
        let mut response = client(Duration::from_secs(600))?
            .get(&url)
            .send()
            .map_err(|e| e.to_string())?
            .error_for_status()
            .map_err(|e| e.to_string())?;
        let mut file = std::fs::File::create(&zip_path)
            .map_err(|e| format!("не удалось создать файл: {e}"))?;
        std::io::copy(&mut response, &mut file).map_err(|e| format!("обрыв загрузки: {e}"))?;
    }

    step("Распаковываю…");
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        &format!(
            "Expand-Archive -LiteralPath {} -DestinationPath {} -Force",
            ps_quote(&zip_path.to_string_lossy()),
            ps_quote(&target.to_string_lossy())
        ),
    ]);
    let out = hide(&mut cmd)
        .output()
        .map_err(|e| format!("не удалось запустить распаковку: {e}"))?;
    let _ = std::fs::remove_file(&zip_path);
    if !out.status.success() {
        return Err(format!(
            "ошибка распаковки: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }

    find_zapret_root(&target).ok_or_else(|| "в архиве не найден bin\\winws.exe".to_string())
}

/// Папка с `bin\winws.exe`: сама `dir` или одна из вложенных (архивы часто кладут всё в подпапку).
pub fn find_zapret_root(dir: &Path) -> Option<PathBuf> {
    if engine::is_valid_zapret(dir) {
        return Some(dir.to_path_buf());
    }
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir() && engine::is_valid_zapret(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str = r#"{
  "url": "https://api.github.com/repos/x/y/releases/1",
  "html_url": "https://github.com/x/y/releases/tag/v1.9.7",
  "tag_name": "v1.9.7",
  "author": {"html_url": "https://github.com/someone"},
  "assets": [
    {"name": "notes.txt", "browser_download_url": "https://github.com/x/y/releases/download/v1.9.7/notes.txt"},
    {"name": "pack.ZIP", "browser_download_url": "https://github.com/x/y/releases/download/v1.9.7/pack.ZIP"}
  ]
}"#;

    #[test]
    fn json_fields() {
        assert_eq!(
            find_json_str(RELEASE, "tag_name").as_deref(),
            Some("v1.9.7")
        );
        assert_eq!(
            find_json_str(RELEASE, "html_url").as_deref(),
            Some("https://github.com/x/y/releases/tag/v1.9.7")
        );
        assert_eq!(find_json_str(RELEASE, "missing"), None);
        assert_eq!(find_json_str("", "tag_name"), None);
    }

    #[test]
    fn picks_first_zip_asset() {
        assert_eq!(
            pick_zip_url(RELEASE).as_deref(),
            Some("https://github.com/x/y/releases/download/v1.9.7/pack.ZIP")
        );
        assert_eq!(pick_zip_url(r#"{"assets": []}"#), None);
    }

    #[test]
    fn version_comparison() {
        assert!(is_newer("v1.3.0", "1.2.0"));
        assert!(is_newer("1.2.1", "1.2.0"));
        assert!(is_newer("2.0", "1.9.9"));
        assert!(!is_newer("v1.2.0", "1.2.0"));
        assert!(!is_newer("1.1.9", "1.2.0"));
        assert!(is_newer("1.2.0.1", "1.2.0"));
        assert!(!is_newer("garbage", "1.2.0"));
        assert!(!is_newer("1.2.0", ""));
    }

    #[test]
    fn powershell_quoting() {
        assert_eq!(ps_quote("a'b"), "'a''b'");
        assert_eq!(ps_quote("C:\\x y"), "'C:\\x y'");
    }

    #[test]
    fn finds_nested_zapret_root() {
        let base = std::env::temp_dir().join(format!("zapret-root-test-{}", std::process::id()));
        let inner = base.join("pack").join("bin");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(inner.join("winws.exe"), "").unwrap();
        assert_eq!(find_zapret_root(&base), Some(base.join("pack")));
        assert_eq!(find_zapret_root(&base.join("nothing")), None);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn job_state_roundtrip() {
        let job: JobHandle = Arc::default();
        assert_eq!(job_snapshot(&job), Job::Idle);
        job_set(&job, Job::Failed("x".into()));
        assert_eq!(job_snapshot(&job), Job::Failed("x".into()));
    }
}
