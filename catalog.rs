//! Адреса, по которым проверяется работа стратегии.
//! Выбор приложений убран: всегда проверяются все популярные сервисы сразу.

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

pub fn probe_hosts() -> Vec<String> {
    PROBE_HOSTS.iter().map(|h| (*h).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn hosts_are_unique_and_not_empty() {
        let unique: HashSet<_> = PROBE_HOSTS.iter().collect();
        assert_eq!(unique.len(), PROBE_HOSTS.len());
        assert_eq!(probe_hosts().len(), PROBE_HOSTS.len());
    }

    #[test]
    fn hosts_look_like_hostnames() {
        for h in PROBE_HOSTS {
            assert!(
                h.contains('.') && !h.contains("://") && !h.contains('/'),
                "{h}"
            );
        }
    }
}
