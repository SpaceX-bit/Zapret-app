//! Адреса, по которым проверяется работа стратегии.

/// Реально открывающиеся по HTTPS хосты: Discord, YouTube, Roblox, Telegram,
/// Steam, Spotify, Twitch, Twitter/X, Instagram.
pub const PROBE_HOSTS: &[&str] = &[
    // Discord
    "discord.com",
    "gateway.discord.gg",
    "cdn.discordapp.com",
    // YouTube
    "www.youtube.com",
    "i.ytimg.com",
    "youtubei.googleapis.com",
    // Roblox
    "www.roblox.com",
    "apis.roblox.com",
    // Telegram
    "telegram.org",
    "web.telegram.org",
    "t.me",
    // Steam
    "store.steampowered.com",
    "steamcommunity.com",
    // Spotify
    "open.spotify.com",
    "www.spotify.com",
    // Twitch
    "www.twitch.tv",
    "gql.twitch.tv",
    // Twitter / X
    "x.com",
    "abs.twimg.com",
    // Instagram
    "www.instagram.com",
];

/// Встроенные адреса плюс свои, без повторов.
pub fn hosts_with(custom: &[String]) -> Vec<String> {
    let mut out: Vec<String> = PROBE_HOSTS.iter().map(|h| (*h).to_string()).collect();
    for host in custom {
        if !out.contains(host) {
            out.push(host.clone());
        }
    }
    out
}

/// Приводит ввод пользователя к имени хоста: «https://Example.com/path» → «example.com».
/// Возвращает `None`, если это не похоже на адрес сайта.
pub fn normalize_host(input: &str) -> Option<String> {
    let lower = input.trim().to_lowercase();
    let no_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .unwrap_or(&lower);
    let host = no_scheme.split(['/', '?', '#', ':']).next().unwrap_or("");

    let valid_chars = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    let ok = (3..=253).contains(&host.len())
        && valid_chars
        && host.contains('.')
        && !host.contains("..")
        && !host.starts_with(['.', '-'])
        && !host.ends_with(['.', '-']);
    ok.then(|| host.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn builtin_hosts_are_unique() {
        let unique: HashSet<_> = PROBE_HOSTS.iter().collect();
        assert_eq!(unique.len(), PROBE_HOSTS.len());
    }

    #[test]
    fn builtin_hosts_are_valid() {
        for h in PROBE_HOSTS {
            assert_eq!(normalize_host(h).as_deref(), Some(*h));
        }
    }

    #[test]
    fn hosts_with_adds_custom_without_duplicates() {
        let custom = vec!["tiktok.com".to_string(), "discord.com".to_string()];
        let hosts = hosts_with(&custom);
        assert_eq!(hosts.len(), PROBE_HOSTS.len() + 1);
        assert!(hosts.contains(&"tiktok.com".to_string()));
    }

    #[test]
    fn normalize_accepts_urls() {
        assert_eq!(
            normalize_host("  HTTPS://TikTok.com/foryou?x=1 ").as_deref(),
            Some("tiktok.com")
        );
        assert_eq!(
            normalize_host("example.com:8080").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            normalize_host("a-b.example.org").as_deref(),
            Some("a-b.example.org")
        );
    }

    #[test]
    fn normalize_rejects_garbage() {
        for bad in [
            "",
            "localhost",
            "a b.com",
            ".com",
            "-a.com",
            "a..com",
            "a.com-",
            "ы.рф",
        ] {
            assert_eq!(normalize_host(bad), None, "{bad}");
        }
    }
}
