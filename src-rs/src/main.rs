#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_state;
mod dashboard;
#[cfg(debug_assertions)]
mod dev_mode;
mod discord_rpc;
mod localization;
mod overlay;
mod releases;
mod riot;
mod settings;
mod single_instance;
mod support;
mod tray;
mod ui_text;
mod voice_overlay;
mod window_state;

rust_i18n::i18n!("locales", fallback = "en-US");

use std::{borrow::Cow, path::PathBuf, sync::Arc, time::Instant};

use app_state::AppState;
use dashboard::{Dashboard, DashboardSurface};
use gpui_kit::{
    px, size, AnyWindowHandle, App, AppContext as _, Bounds, Global, QuitMode, TitlebarOptions,
    WindowBounds, WindowDecorations, WindowOptions,
};
use settings::{Settings, APP_ID};
use tray::TrayAction;

pub(crate) const ICON: &[u8] = include_bytes!("../icons/64x64.png");
pub(crate) const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

struct Desktop {
    #[cfg(any(windows, target_os = "linux"))]
    voice_window: voice_overlay::window::VoiceWindow,
    runtime: tokio::runtime::Handle,
    state: AppState,
    updater: gpui_kit::Entity<dashboard::updates::Updater>,
    settings: Settings,
    settings_path: PathBuf,
    started: Instant,
    tray: Option<tray::Tray>,
    main: Option<AnyWindowHandle>,
    opening: bool,
    ui_initialized: bool,
}

impl Global for Desktop {}

impl Desktop {
    fn to_tray(&self) -> bool {
        self.tray.is_some() && self.settings.low_resource_mode
    }

    fn quit_mode(&self) -> QuitMode {
        if self.to_tray() {
            QuitMode::Explicit
        } else {
            QuitMode::LastWindowClosed
        }
    }
}

fn main() {
    let background = std::env::args().skip(1).any(|arg| arg == "--background");
    let data = dirs::data_dir()
        .expect("application data directory")
        .join(APP_ID);
    let cache = dirs::cache_dir()
        .unwrap_or_else(|| data.join("cache"))
        .join(APP_ID);
    let settings_path = data.join("settings.json");
    let (settings, settings_error) = match Settings::load(&settings_path) {
        Ok(settings) => (settings, None),
        Err(error) => (
            Settings::default(),
            Some(format!("Could not read settings: {error}")),
        ),
    };
    rust_i18n::set_locale(&localization::resolve_ui_locale(&settings.ui_locale));
    let state = AppState::new();
    state.configure_public_cache(cache, env!("CARGO_PKG_VERSION").into());

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("start backend runtime");
    let handle = runtime.handle().clone();
    let (send, receive) = async_channel::unbounded();
    match single_instance::start(&runtime, &data, background, send.clone()) {
        Ok(true) => {}
        Ok(false) => return,
        Err(error) => {
            eprintln!("Single-instance listener: {error}");
            return;
        }
    }
    let (shutdown, stopped) = tokio::sync::oneshot::channel();
    let worker = std::thread::spawn({
        let state = state.clone();
        let settings = settings.clone();
        move || {
            runtime.block_on(async move {
                let startup = tokio::spawn({
                    let state = state.clone();
                    async move {
                        state.start_overlay_server().await;
                        #[cfg(debug_assertions)]
                        if std::env::args().any(|arg| arg == "--mock") {
                            let mut settings = settings;
                            settings.enable_rpc_on_start = false;
                            settings.apply(&state, None).await;
                            state.set_dev_mode(true).await;
                            return;
                        }
                        settings.apply(&state, None).await;
                        state.start_monitor().await;
                    }
                });
                let _ = stopped.await;
                startup.abort();
                let _ = startup.await;
                state.stop_monitor().await;
                state.set_rpc_enabled(false).await;
            })
        }
    });

    gpui_kit::application()
        .with_assets(AppAssets)
        .run(move |cx| {
            let tray = match tray::create(send, decode_app_icon()) {
                Ok(tray) => Some(tray),
                Err(error) => {
                    eprintln!("System tray: {error}");
                    None
                }
            };
            let open_at_start = !background || tray.is_none();
            let desktop = Desktop {
                #[cfg(any(windows, target_os = "linux"))]
                voice_window: Default::default(),
                runtime: handle,
                state,
                updater: cx.new(|_| dashboard::updates::Updater::default()),
                settings,
                settings_path,
                started: Instant::now(),
                tray,
                main: None,
                opening: false,
                ui_initialized: false,
            };
            let quit_mode = if open_at_start {
                desktop.quit_mode()
            } else {
                QuitMode::Explicit
            };
            cx.set_quit_mode(quit_mode);
            cx.set_global(desktop);
            cx.on_window_closed(|cx, _| {
                let main = cx.global::<Desktop>().main;
                if main.is_some_and(|main| !cx.windows().contains(&main)) {
                    cx.global_mut::<Desktop>().main = None;
                }
            })
            .detach();
            cx.spawn(async move |cx| {
                while let Ok(action) = receive.recv().await {
                    cx.update(|cx| match action {
                        TrayAction::Show => show_dashboard(None, cx),
                        TrayAction::Quit => {
                            if let Some(main) = cx.global::<Desktop>().main {
                                let _ = main
                                    .update(cx, |_, window, cx| window_state::remember(window, cx));
                            }
                            cx.quit();
                        }
                    });
                }
            })
            .detach();
            if open_at_start {
                show_dashboard(settings_error, cx);
            }
        });
    let _ = shutdown.send(());
    let _ = worker.join();
}

fn show_dashboard(error: Option<String>, cx: &mut App) {
    let desktop = cx.global::<Desktop>();
    if desktop.opening {
        return;
    }
    if let Some(main) = desktop.main {
        if main
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
        {
            return;
        }
    }

    if !cx.global::<Desktop>().ui_initialized {
        gpui_kit::init(cx);
        configure_theme(cx);
        dashboard::preferences::set_motion(cx.global::<Desktop>().settings.reduce_motion, cx);
        cx.global_mut::<Desktop>().ui_initialized = true;
    }
    cx.global_mut::<Desktop>().opening = true;
    cx.set_quit_mode(cx.global::<Desktop>().quit_mode());
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("Radianite".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        app_id: Some(APP_ID.to_owned()),
        icon: Some(Arc::new(decode_app_icon())),
        window_bounds: Some(WindowBounds::Windowed(
            window_state::restore(cx)
                .unwrap_or_else(|| Bounds::centered(None, size(px(1280.), px(775.)), cx)),
        )),
        window_min_size: Some(size(px(960.), px(640.))),
        window_decorations: Some(WindowDecorations::Client),
        app_owns_titlebar_drag: true,
        ..Default::default()
    };
    let open = gpui_kit::open_window(options, cx, |window, cx| {
        window.on_window_should_close(cx, |window, cx| {
            window_state::remember(window, cx);
            true
        });
        let settings = cx.new(dashboard::preferences::SettingsDialog::new);
        let dashboard = cx.new(|cx| Dashboard::new(error, settings.clone(), cx));
        cx.new(|_| DashboardSurface(dashboard, settings))
    });
    cx.spawn(async move |cx| {
        let result = open.await;
        cx.update(|cx| {
            let desktop = cx.global_mut::<Desktop>();
            desktop.opening = false;
            match result {
                Ok((window, _)) => desktop.main = Some(window),
                Err(error) => {
                    eprintln!("Could not open the dashboard: {error}");
                    if desktop.tray.is_none() {
                        cx.quit();
                    }
                }
            }
        });
    })
    .detach();
}

fn decode_app_icon() -> image::RgbaImage {
    image::load_from_memory_with_format(ICON, image::ImageFormat::Png)
        .expect("embedded Radianite icon is a PNG")
        .into_rgba8()
}

gpui_kit::assets::icon_assets!(
    DashboardIcons,
    [
        Palette,
        ShieldCheck,
        Heart,
        Info,
        CircleStop,
        Clock,
        Rocket,
        Tag,
        Sparkles,
        Activity,
        ChartNoAxesColumn,
        CircleCheck,
        CircleX,
        Check,
        ChevronDown,
        Contact,
        Copy,
        Download,
        Gamepad2,
        Globe,
        Hourglass,
        Map,
        Medal,
        MessagesSquare,
        Mic,
        Minus,
        Play,
        Radio,
        RefreshCw,
        Settings,
        Square,
        Trophy,
        User,
        Users,
        X,
    ]
);

struct AppAssets;

impl gpui_kit::AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if let Some(icon) = DashboardIcons.load(path)? {
            Ok(Some(icon))
        } else {
            gpui_kit::assets::Assets.load(path)
        }
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<gpui_kit::SharedString>> {
        let mut assets = gpui_kit::assets::Assets.list(path)?;
        assets.extend(DashboardIcons.list(path)?);
        assets.sort();
        assets.dedup();
        Ok(assets)
    }
}

fn configure_theme(cx: &mut App) {
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::{rgb, rgba};
    let fonts = vec![
        Cow::Borrowed(include_bytes!("../fonts/Lexend-Latin.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../fonts/Lexend-Latin-ExtraBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../fonts/SourceCodePro-Latin-Semibold.ttf").as_slice()),
    ];
    let fonts_loaded = cx.text_system().add_fonts(fonts).is_ok();
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.colors.background = rgb(dashboard::BACKGROUND).into();
        theme.colors.foreground = rgb(dashboard::FOREGROUND).into();
        theme.colors.popover = rgb(0x111113).into();
        theme.colors.popover_foreground = theme.colors.foreground;
        theme.colors.primary = rgb(dashboard::PRIMARY).into();
        theme.colors.primary_foreground = rgb(0xffffff).into();
        theme.colors.secondary = rgb(0x1c1c1f).into();
        theme.colors.secondary_foreground = theme.colors.foreground;
        theme.colors.muted = theme.colors.secondary;
        theme.colors.muted_foreground = rgb(dashboard::MUTED).into();
        theme.colors.border = rgba(dashboard::BORDER).into();
        theme.colors.ring = theme.colors.primary;
        theme.colors.switch = rgb(0x414143).into();
        theme.colors.switch_thumb = rgb(dashboard::FOREGROUND).into();
        theme.colors.overlay = rgba(0x00000099).into();
        theme.font_size = px(15.);
        theme.radius = px(8.);
        if fonts_loaded {
            theme.font_family = "Lexend".into();
            theme.mono_font_family = "Source Code Pro".into();
        }
    });
}
