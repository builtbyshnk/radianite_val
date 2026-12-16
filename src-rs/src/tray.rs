use async_channel::Sender;

#[derive(Copy, Clone)]
pub enum TrayAction {
    Show,
    Quit,
}

#[cfg(target_os = "linux")]
pub type Tray = ksni::blocking::Handle<LinuxTray>;

#[cfg(target_os = "linux")]
pub struct LinuxTray {
    actions: Sender<TrayAction>,
    icon: ksni::Icon,
}

#[cfg(target_os = "linux")]
impl ksni::Tray for LinuxTray {
    fn id(&self) -> String {
        "radianite".into()
    }

    fn title(&self) -> String {
        "Radianite".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![self.icon.clone()]
    }

    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.actions.try_send(TrayAction::Show);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        [
            (rust_i18n::t!("tray.show"), TrayAction::Show),
            (rust_i18n::t!("tray.quit"), TrayAction::Quit),
        ]
        .into_iter()
        .map(|(label, action)| {
            StandardItem {
                label: label.into_owned(),
                activate: Box::new(move |tray: &mut Self| {
                    let _ = tray.actions.try_send(action);
                }),
                ..Default::default()
            }
            .into()
        })
        .collect()
    }
}

#[cfg(target_os = "linux")]
pub fn create(actions: Sender<TrayAction>, icon: image::RgbaImage) -> Result<Tray, String> {
    use ksni::blocking::TrayMethods;
    let (width, height) = icon.dimensions();
    let mut data = icon.into_raw();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    LinuxTray {
        actions,
        icon: ksni::Icon {
            width: width as i32,
            height: height as i32,
            data,
        },
    }
    .spawn()
    .map_err(|err| err.to_string())
}

#[cfg(windows)]
pub type Tray = tray_icon::TrayIcon;

#[cfg(windows)]
pub fn create(actions: Sender<TrayAction>, image: image::RgbaImage) -> Result<Tray, String> {
    use tray_icon::{
        menu::{Menu, MenuEvent, MenuItem},
        Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
    };
    let menu = Menu::new();
    let show = MenuItem::with_id("show", rust_i18n::t!("tray.show"), true, None);
    let quit = MenuItem::with_id("quit", rust_i18n::t!("tray.quit"), true, None);
    menu.append_items(&[&show, &quit])
        .map_err(|err| err.to_string())?;
    let (width, height) = image.dimensions();
    let icon = Icon::from_rgba(image.into_raw(), width, height).map_err(|err| err.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon(icon)
        .with_tooltip("Radianite")
        .with_menu_on_left_click(false)
        .build()
        .map_err(|err| err.to_string())?;
    let menu_actions = actions.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        let action = match event.id.as_ref() {
            "show" => TrayAction::Show,
            "quit" => TrayAction::Quit,
            _ => return,
        };
        let _ = menu_actions.try_send(action);
    })));
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            let _ = actions.try_send(TrayAction::Show);
        }
    }));
    Ok(tray)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub type Tray = ();

#[cfg(not(any(windows, target_os = "linux")))]
pub fn create(_: Sender<TrayAction>, _: image::RgbaImage) -> Result<Tray, String> {
    Err("The system tray is unavailable on this platform".into())
}
