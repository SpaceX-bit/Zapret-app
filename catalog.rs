//! Сервисы и адреса, по которым проверяется работа стратегии.

pub struct Service {
    pub name: &'static str,
    /// Буква в кружке, если нет иконки.
    pub badge: &'static str,
    pub color: [u8; 3],
    /// Реально открывающиеся по HTTPS хосты сервиса.
    pub hosts: &'static [&'static str],
    /// Номер иконки в `icons.png` (слева направо). `None` — рисуем кружок с буквой.
    pub icon: Option<usize>,
}

/// Порядок = порядок плиток в окне (3 в ряд).
pub const SERVICES: &[Service] = &[
    Service {
        name: "Discord",
        badge: "D",
        color: [88, 101, 242],
        hosts: &["discord.com", "gateway.discord.gg", "cdn.discordapp.com"],
        icon: Some(0),
    },
    Service {
        name: "YouTube",
        badge: "Y",
        color: [229, 73, 58],
        hosts: &["www.youtube.com", "i.ytimg.com", "youtubei.googleapis.com"],
        icon: Some(1),
    },
    Service {
        name: "Roblox",
        badge: "R",
        color: [51, 95, 255],
        hosts: &["www.roblox.com", "apis.roblox.com"],
        icon: Some(2),
    },
    Service {
        name: "Telegram",
        badge: "T",
        color: [42, 163, 230],
        hosts: &["telegram.org", "web.telegram.org", "t.me"],
        icon: None,
    },
    Service {
        name: "Steam",
        badge: "S",
        color: [61, 106, 150],
        hosts: &["store.steampowered.com", "steamcommunity.com"],
        icon: Some(3),
    },
    Service {
        name: "Spotify",
        badge: "S",
        color: [29, 185, 84],
        hosts: &["open.spotify.com", "www.spotify.com"],
        icon: Some(4),
    },
    Service {
        name: "Twitch",
        badge: "T",
        color: [145, 70, 255],
        hosts: &["www.twitch.tv", "gql.twitch.tv"],
        icon: Some(5),
    },
    Service {
        name: "Instagram",
        badge: "I",
        color: [225, 48, 108],
        hosts: &["www.instagram.com"],
        icon: Some(6),
    },
    Service {
        name: "TikTok",
        badge: "T",
        color: [47, 59, 72],
        hosts: &["www.tiktok.com"],
        icon: Some(7),
    },
];

/// Адреса всех сервисов плюс свои, без повторов.
pub fn hosts_with(custom: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for host in SERVICES
        .iter()
        .flat_map(|s| s.hosts.iter().map(|h| (*h).to_string()))
        .chain(custom.iter().cloned())
    {
        if !out.contains(&host) {
            out.push(host);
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
    fn hosts_are_unique_across_services() {
        let all: Vec<&str> = SERVICES
            .iter()
            .flat_map(|s| s.hosts.iter().copied())
            .collect();
        let unique: HashSet<_> = all.iter().collect();
        assert_eq!(unique.len(), all.len());
    }

    #[test]
    fn every_service_has_hosts_and_valid_names() {
        for s in SERVICES {
            assert!(!s.hosts.is_empty(), "{} без хостов", s.name);
            for h in s.hosts {
                assert_eq!(normalize_host(h).as_deref(), Some(*h));
            }
        }
    }

    #[test]
    fn icon_indexes_are_unique_and_in_sprite() {
        let icons: Vec<usize> = SERVICES.iter().filter_map(|s| s.icon).collect();
        let unique: HashSet<_> = icons.iter().collect();
        assert_eq!(unique.len(), icons.len());
        assert!(icons.iter().all(|i| *i < 8));
    }

    #[test]
    fn hosts_with_adds_custom_without_duplicates() {
        let custom = vec!["example.org".to_string(), "discord.com".to_string()];
        let hosts = hosts_with(&custom);
        let builtin: usize = SERVICES.iter().map(|s| s.hosts.len()).sum();
        assert_eq!(hosts.len(), builtin + 1);
        assert!(hosts.contains(&"example.org".to_string()));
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
