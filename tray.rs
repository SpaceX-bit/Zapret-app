//! Значок в системном трее (только Windows).

use eframe::egui::Context;

pub enum TrayCmd {
    Show,
    Toggle,
    Quit,
}

#[cfg(windows)]
pub struct Tray {
    _icon: tray_icon::TrayIcon,
    rx: std::sync::mpsc::Receiver<TrayCmd>,
}

#[cfg(windows)]
impl Tray {
    /// Создаёт значок. Вызывать из главного потока, когда окно уже создано.
    pub fn new(ctx: Context) -> Option<Self> {
        use tray_icon::menu::{Menu, MenuEvent, MenuItem};
        use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

        let (tx, rx) = std::sync::mpsc::channel();

        let menu = Menu::new();
        let show = MenuItem::new("Открыть окно", true, None);
        let toggle = MenuItem::new("Подключить / отключить", true, None);
        let quit = MenuItem::new("Выход", true, None);
        menu.append_items(&[&show, &toggle, &quit]).ok()?;
        let (show_id, toggle_id, quit_id) =
            (show.id().clone(), toggle.id().clone(), quit.id().clone());

        let (menu_tx, menu_ctx) = (tx.clone(), ctx.clone());
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let cmd = if event.id == show_id {
                TrayCmd::Show
            } else if event.id == toggle_id {
                TrayCmd::Toggle
            } else if event.id == quit_id {
                TrayCmd::Quit
            } else {
                return;
            };
            let _ = menu_tx.send(cmd);
            menu_ctx.request_repaint();
        }));

        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = tx.send(TrayCmd::Show);
                ctx.request_repaint();
            }
        }));

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Zapret App")
            .with_icon(make_icon()?)
            .build()
            .ok()?;
        Some(Self { _icon: icon, rx })
    }

    /// Команды, пришедшие из меню трея с прошлого опроса.
    pub fn poll(&self) -> Vec<TrayCmd> {
        self.rx.try_iter().collect()
    }
}

/// Фиолетовый скруглённый квадрат с белой буквой Z, нарисованный по пикселям.
#[cfg(windows)]
fn make_icon() -> Option<tray_icon::Icon> {
    const N: i32 = 32;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            // скругление углов радиусом 8
            let dx = (x.min(N - 1 - x) - 8).min(0);
            let dy = (y.min(N - 1 - y) - 8).min(0);
            let inside = dx * dx + dy * dy <= 64;

            let top = (8..=10).contains(&y) && (9..=22).contains(&x);
            let bottom = (21..=23).contains(&y) && (9..=22).contains(&x);
            // диагональ из правого верхнего в левый нижний угол буквы
            let diag = (11..=20).contains(&y) && (x - (31 - y)).abs() <= 1;
            let letter = top || bottom || diag;

            let px: [u8; 4] = match (inside, letter) {
                (false, _) => [0, 0, 0, 0],
                (true, true) => [255, 255, 255, 255],
                (true, false) => [124, 108, 255, 255],
            };
            rgba.extend_from_slice(&px);
        }
    }
    tray_icon::Icon::from_rgba(rgba, N as u32, N as u32).ok()
}

/// На других системах трея нет: программа просто работает с обычным окном.
#[cfg(not(windows))]
pub struct Tray;

#[cfg(not(windows))]
impl Tray {
    pub fn new(_ctx: Context) -> Option<Self> {
        None
    }

    pub fn poll(&self) -> Vec<TrayCmd> {
        Vec::new()
    }
}
