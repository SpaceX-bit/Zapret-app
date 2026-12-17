# ⚡ Zapret App v1.1

Приложение с тёмным интерфейсом для автоматического выбора лучшей стратегии zapret.

## Что нового в v1.1

- ✅ Выбор приложений (Discord, YouTube, Roblox, Telegram, Steam и др.)
- ✅ Zapret работает только на выбранные приложения
- ✅ Красивые чекбоксы с галочками
- ✅ Кнопка "Выбрать всё" / "Снять всё"

## Установка

1. Установи Rust: https://rustup.rs/
2. Распакуй zapret 2.0 рядом с приложением
3. Собери:

```bash
cargo build --release
```

4. Запусти:

```bash
cargo run --release
```

## Как использовать

1. Выбери приложения галочками ✅
2. Нажми "Подключить"
3. Приложение протестирует стратегии
4. Выберет лучшую для твоих приложений
5. Подключится автоматически

## Интерфейс

```
┌─────────────────────────────┐
│      ⚡ Zapret App          │
│                             │
│    🔴 Не подключено         │
│                             │
│  [  🔌 Подключить  ]        │  ← белая кнопка
│                             │
│  ┌─────────────────────┐    │
│  │ 🎯 Приложения       │    │
│  │                     │    │
│  │ ☑ 💬 Discord       │    │
│  │ ☑ ▶️ YouTube       │    │
│  │ ☑ 🎮 Roblox        │    │
│  │ ☐ ✈️ Telegram      │    │
│  │ ☐ 🎮 Steam         │    │
│  │ ☐ 🎵 Spotify       │    │
│  │ ☐ 📺 Twitch        │    │
│  │ ☐ 🐦 Twitter/X     │    │
│  │ ☐ 📷 Instagram     │    │
│  │ ☐ 🌐 Все сайты     │    │
│  │                     │    │
│  │ [Выбрать всё]       │    │
│  └─────────────────────┘    │
│                             │
│  Выбрано: 3 приложений      │
│                             │
│  ┌─────────────────────┐    │
│  │ 📋 Стратегия        │    │
│  │ Режим: авто         │    │
│  └─────────────────────┘    │
│                             │
└─────────────────────────────┘
```


## Zapret App Professional v1.0.0

Professional additions in this build:
- Dashboard with app status and local component counts.
- Live Logs with TXT export and bounded in-memory history.
- JSON profiles for selected applications/domains.
- Network diagnostics (DNS resolution) and Zapret component checks.
- GitHub Releases version check for `SpaceX-bit/Zapret-app`.
- Self-Repair integrity checks that report missing components without changing system files.
- GitHub Actions workflow: compilation, tests and Windows release build.

### Notes
The release checker reports the latest GitHub release but does not silently download or replace executables. Before enabling automatic installation, publish signed release artifacts and a SHA-256 checksum manifest. Diagnostics and repair checks are read-only apart from creating the local `profiles` directory.
