mod discord_preview;
mod match_view;
pub(crate) mod preferences;
mod release_notes;

use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui_kit::{
    assets::IconName,
    base::{transition, Interpolate, Presence, Transition},
    component::{
        button::{Button, ButtonVariants as _},
        ActiveTheme as _, Disableable as _, Icon, Sizable as _,
    },
    div, img,
    prelude::*,
    px, rgb, rgba, Animation, AnimationExt as _, AnyElement, App, ClipboardItem, Context, Div,
    ElementId, FontWeight, Image, ImageFormat, IntoElement, Render, Rgba, SharedString, Task,
    Window,
};

use crate::{
    releases,
    riot::{
        state::{AppSnapshot, CoreStatusKind, DiagnosticSnapshot},
        valorant_client::ValorantPresentation,
    },
    ui_text::text,
    Desktop, VERSION,
};

pub const BACKGROUND: u32 = 0x050505;
pub const FOREGROUND: u32 = 0xf1f2f4;
pub const PRIMARY: u32 = 0xff6572;
pub const MUTED: u32 = 0xb2b4bf;
pub const BORDER: u32 = 0xffffff21;
const CARD: u32 = 0x0d0d0f;
const SUCCESS: u32 = 0x54c87d;

pub struct Dashboard {
    snapshot: Option<AppSnapshot>,
    settings_dialog: gpui_kit::Entity<preferences::SettingsDialog>,
    release_notes: gpui_kit::Entity<release_notes::ReleaseNotes>,
    mark: Arc<Image>,
    title_mark: Arc<Image>,
    presentation: Option<ValorantPresentation>,
    artwork_key: Option<ArtworkKey>,
    artwork_task: Option<Task<()>>,
    artwork_request: Option<tokio::task::AbortHandle>,
    release: Option<releases::Release>,
    update_message: SharedString,
    last_update_check: Option<SharedString>,
    checking: bool,
    monitor_busy: bool,
    copied: bool,
    voice_error: Option<SharedString>,
    error: Option<SharedString>,
    _updates: Task<()>,
}

#[derive(Clone, PartialEq, Eq)]
struct ArtworkKey {
    locale: String,
    agent: Option<String>,
    map: Option<String>,
    tier: Option<u32>,
}

impl Dashboard {
    pub fn new(
        error: Option<String>,
        settings_dialog: gpui_kit::Entity<preferences::SettingsDialog>,
        cx: &mut Context<Self>,
    ) -> Self {
        let desktop = cx.global::<Desktop>();
        let runtime = desktop.runtime.clone();
        let state = desktop.state.clone();
        let mut updates = state.subscribe();
        let task = cx.spawn(async move |view, cx| loop {
            let snapshot = runtime
                .spawn({
                    let state = state.clone();
                    async move { state.app_snapshot().await }
                })
                .await;
            let Ok(snapshot) = snapshot else { break };
            if view
                .update(cx, |view, cx| {
                    view.release_discord_artwork(snapshot.rpc_status.preview.as_ref(), cx);
                    view.snapshot = Some(snapshot);
                    view.refresh_artwork(cx);
                    cx.notify();
                })
                .is_err()
            {
                break;
            }
            if updates.changed().await.is_err() {
                break;
            }
        });
        let auto_check = desktop.settings.automatic_update_checks;
        let mut dashboard = Self {
            snapshot: None,
            settings_dialog,
            release_notes: cx.new(release_notes::ReleaseNotes::new),
            mark: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../icons/128x128.png").to_vec(),
            )),
            title_mark: Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../assets/app-mark.svg").to_vec(),
            )),
            presentation: None,
            artwork_key: None,
            artwork_task: None,
            artwork_request: None,
            release: None,
            update_message: text("updates.state.idle"),
            last_update_check: None,
            checking: false,
            monitor_busy: false,
            copied: false,
            voice_error: None,
            error: error.map(Into::into),
            _updates: task,
        };
        cx.on_release(|dashboard, cx| {
            if let Some(request) = dashboard.artwork_request.take() {
                request.abort();
            }
            dashboard.release_artwork(cx);
            dashboard.release_discord_artwork(None, cx);
            gpui_kit::ImageSource::from(dashboard.mark.clone()).remove_asset(cx);
            gpui_kit::ImageSource::from(dashboard.title_mark.clone()).remove_asset(cx);
        })
        .detach();
        if auto_check {
            dashboard.check_updates(cx);
        }
        dashboard
    }

    fn refresh_artwork(&mut self, cx: &mut Context<Self>) {
        let key = self
            .snapshot
            .as_ref()
            .and_then(|state| state.live_snapshot.as_ref())
            .map(|snapshot| ArtworkKey {
                locale: rust_i18n::locale().to_string(),
                agent: snapshot.agent_id.clone(),
                map: snapshot.map_id.clone(),
                tier: snapshot.rank.as_ref().and_then(|rank| rank.tier),
            });
        if key == self.artwork_key {
            return;
        }
        self.artwork_key = key.clone();
        if let Some(request) = self.artwork_request.take() {
            request.abort();
        }
        self.release_artwork(cx);
        self.artwork_task = key.map(|key| {
            let desktop = cx.global::<Desktop>();
            let state = desktop.state.clone();
            let task = desktop.runtime.spawn(async move {
                state
                    .valorant_presentation(
                        &key.locale,
                        key.agent.as_deref(),
                        key.map.as_deref(),
                        key.tier,
                    )
                    .await
                    .ok()
            });
            self.artwork_request = Some(task.abort_handle());
            cx.spawn(async move |view, cx| {
                if let Ok(presentation) = task.await {
                    let _ = view.update(cx, |view, cx| {
                        view.presentation = presentation;
                        cx.notify();
                    });
                }
            })
        });
    }

    fn release_artwork(&mut self, cx: &mut App) {
        if let Some(art) = self.presentation.take() {
            if let Some(path) = art
                .map_splash_url
                .filter(|path| !path.starts_with("https://"))
            {
                cx.remove_asset::<match_view::CoverMap>(&PathBuf::from(path));
            }
            for path in [art.agent_portrait_url, art.rank_icon_url]
                .into_iter()
                .flatten()
            {
                if !path.starts_with("https://") {
                    gpui_kit::ImageSource::from(PathBuf::from(path)).remove_asset(cx);
                }
            }
        }
    }

    fn release_discord_artwork(&self, next: Option<&crate::riot::state::RpcPreview>, cx: &mut App) {
        let current = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.rpc_status.preview.as_ref());
        let next_urls = discord_preview::artwork_urls(next);
        for url in discord_preview::artwork_urls(current).into_iter().flatten() {
            if !next_urls.contains(&Some(url)) {
                cx.remove_asset::<discord_preview::PreviewArtwork>(url);
            }
        }
    }

    fn change_monitor(&mut self, start: bool, restart: bool, cx: &mut Context<Self>) {
        if self.monitor_busy {
            return;
        }
        self.monitor_busy = true;
        let desktop = cx.global::<Desktop>();
        let state = desktop.state.clone();
        let task = desktop.runtime.spawn(async move {
            if restart || !start {
                state.stop_monitor().await;
            }
            if start {
                state.start_monitor().await;
            }
        });
        cx.spawn(async move |view, cx| {
            let _ = task.await;
            let _ = view.update(cx, |view, cx| {
                view.monitor_busy = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        self.checking = true;
        self.update_message = text("updates.state.checking");
        let task = cx.global::<Desktop>().runtime.spawn(releases::check());
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.checking = false;
                view.last_update_check =
                    Some(chrono::Local::now().format("%H:%M:%S").to_string().into());
                view.release = match result {
                    Ok(Ok(release)) => {
                        view.update_message = text(if release.is_some() {
                            "updates.state.available"
                        } else {
                            "updates.state.current"
                        });
                        release
                    }
                    _ => {
                        view.update_message = text("updates.state.error");
                        None
                    }
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle_rpc(&self, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let enabled = !snapshot.rpc_status.enabled;
        let desktop = cx.global::<Desktop>();
        let state = desktop.state.clone();
        desktop
            .runtime
            .spawn(async move { state.set_rpc_enabled(enabled).await });
    }

    fn title_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let status = self
            .snapshot
            .as_ref()
            .map(|snapshot| &snapshot.diagnostics.status);
        let monitored = status.is_some_and(|status| status.monitored);
        let monitor = Button::new("monitor")
            .small()
            .h(px(25.))
            .text_size(px(11.25))
            .disabled(self.monitor_busy || status.is_none())
            .loading(self.monitor_busy)
            .label(text(if monitored {
                "titleBar.stopMonitoring"
            } else {
                "titleBar.startMonitoring"
            }))
            .icon(icon(if monitored {
                IconName::CircleStop
            } else {
                IconName::Play
            }))
            .map(|button| {
                if monitored {
                    button.secondary()
                } else {
                    button.primary()
                }
            })
            .on_click(
                cx.listener(move |view, _, _, cx| view.change_monitor(!monitored, false, cx)),
            );

        row()
            .h(px(45.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgba(BORDER))
            .px_3()
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .gap_3()
                    .map(|drag_region| {
                        #[cfg(windows)]
                        return drag_region.window_control_area(gpui_kit::WindowControlArea::Drag);
                        #[cfg(not(windows))]
                        drag_region.on_mouse_down(gpui_kit::MouseButton::Left, |_, window, _| {
                            window.start_window_move()
                        })
                    })
                    .child(img(self.title_mark.clone()).size(px(26.25)))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Radianite"),
                    )
                    .child(mono(cx).text_xs().text_color(rgb(MUTED)).child(VERSION))
                    .children(status.map(|status| status_pill(&status.kind, true, window, cx))),
            )
            .child(
                row()
                    .gap_2()
                    .child(
                        tool_button(
                            "settings",
                            IconName::Settings,
                            text("titleBar.openSettings"),
                        )
                        .on_click(cx.listener(
                            |dashboard, _, window, cx| {
                                let view = cx.weak_entity();
                                dashboard.settings_dialog.update(cx, |settings, cx| {
                                    settings.open(view, window, cx);
                                });
                            },
                        )),
                    )
                    .child(
                        Button::new("refresh")
                            .small()
                            .h(px(25.))
                            .text_size(px(11.25))
                            .outline()
                            .icon(icon(IconName::RefreshCw))
                            .label(text("titleBar.refresh"))
                            .disabled(!monitored || self.monitor_busy)
                            .on_click(|_, _, cx| cx.global::<Desktop>().state.refresh_monitor()),
                    )
                    .child(monitor)
                    .child(
                        row()
                            .ml_2()
                            .pl_2()
                            .border_l_1()
                            .border_color(rgba(BORDER))
                            .child(
                                tool_button("minimize", IconName::Minus, text("titleBar.minimize"))
                                    .on_click(|_, window, cx| {
                                        if cx.global::<Desktop>().to_tray() {
                                            crate::window_state::remember(window, cx);
                                            window.remove_window();
                                        } else {
                                            window.minimize_window();
                                        }
                                    }),
                            )
                            .child(
                                tool_button("close", IconName::X, text("titleBar.close")).on_click(
                                    |_, window, cx| {
                                        crate::window_state::remember(window, cx);
                                        window.remove_window();
                                    },
                                ),
                            ),
                    ),
            )
    }

    fn diagnostics(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let diagnostics = self.snapshot.as_ref().map(|state| &state.diagnostics);
        let checks = [
            (
                "core.riotConnected",
                diagnostics.is_some_and(|value| value.local_api_ready),
            ),
            (
                "core.valorantRunning",
                diagnostics.is_some_and(|value| value.valorant_session_present),
            ),
            ("core.accountReady", diagnostics.is_some_and(account_ready)),
        ];
        panel("core.title", IconName::Activity).child(
            column().children(
                checks
                    .into_iter()
                    .enumerate()
                    .map(|(index, (label, ready))| {
                        let color = status_color(
                            ("diagnostic-status", index),
                            if ready { SUCCESS } else { MUTED },
                            window,
                            cx,
                        );
                        row()
                            .justify_between()
                            .gap_2()
                            .py_2()
                            .text_sm()
                            .line_height(px(20.))
                            .when(index > 0, |row| row.border_t_1().border_color(rgba(BORDER)))
                            .child(
                                row()
                                    .gap_2()
                                    .child(
                                        icon(if ready {
                                            IconName::CircleCheck
                                        } else {
                                            IconName::CircleX
                                        })
                                        .text_color(color),
                                    )
                                    .child(text(label)),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(color)
                                    .child(text(if ready {
                                        "common.ready"
                                    } else {
                                        "common.notReady"
                                    })),
                            )
                    }),
            ),
        )
    }

    fn obs(&self, cx: &mut Context<Self>) -> Div {
        let settings = &cx.global::<Desktop>().settings;
        let url = self
            .snapshot
            .as_ref()
            .and_then(|state| state.overlay_status.url.clone());
        let preview_available = url.is_some();
        let copy = action_button("copy-obs")
            .outline()
            .icon(icon(if self.copied {
                IconName::Check
            } else {
                IconName::Copy
            }))
            .label(text("overlay.copyUrl"))
            .disabled(url.is_none())
            .on_click(cx.listener(move |view, _, _, cx| {
                if let Some(url) = &url {
                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                    view.copied = true;
                    cx.notify();
                    let timer = cx.background_executor().timer(Duration::from_millis(1500));
                    cx.spawn(async move |view, cx| {
                        timer.await;
                        let _ = view.update(cx, |view, cx| {
                            view.copied = false;
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }));
        panel_shell()
            .gap(px(8.5))
            .child(panel_header("overlay.title", obs_icon()).child(
                row().gap(px(4.)).child(copy).child(
                    tool_button("obs-help", IconName::Info, text("overlay.help")).size(px(26.)),
                ),
            ))
            .child(
                row()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(preferences::theme_selector(
                        "obs-theme",
                        settings,
                        cx,
                    )))
                    .child(preferences::switch_row(
                        "obs-privacy",
                        "settings.overlayHideDetails",
                        settings.overlay_hide_details,
                        |settings, value| settings.overlay_hide_details = value,
                        cx,
                    )),
            )
            .child(
                row()
                    .gap_1()
                    .child(note(text("overlay.suggestedSize")))
                    .child(mono(cx).text_size(px(11.25)).child("720 × 200")),
            )
            .child(if preview_available {
                fade_in(self.obs_preview(settings), "obs-preview", cx)
            } else {
                row()
                    .justify_center()
                    .h(px(125.))
                    .rounded(px(6.))
                    .bg(rgb(0x101012))
                    .gap_2()
                    .child(obs_icon())
                    .child(note(text("overlay.previewUnavailable")))
                    .into_any_element()
            })
    }

    fn obs_preview(&self, settings: &crate::settings::Settings) -> Div {
        let (background, tint, muted, accent, foreground) = match settings.overlay_theme.as_str() {
            "catppuccin" => (0x181825, 0x313244, 0xa6adc8, 0xcba6f7, 0xcdd6f4),
            "evergreen" => (0x102a23, 0x173c31, 0x9fbd91, 0x88ad78, 0xf4f1e8),
            "solarized" => (0x073642, 0x0b4650, 0x93a1a1, 0xb58900, 0xeee8d5),
            "porcelain" => (0xf4f7f4, 0xdce6e5, 0x4b5c5b, 0x527c76, 0x243533),
            "rose" => (0x29202d, 0x4a2e40, 0xd9aac2, 0xf7a5c4, 0xfff1f6),
            _ => (0x171927, 0x25283c, 0xa9add2, 0xc878f0, 0xf2f0ff),
        };
        let snapshot = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.live_snapshot.as_ref());
        let rank = snapshot.and_then(|snapshot| snapshot.rank.as_ref());
        let rank_name = rank.and_then(|rank| rank.tier_name.as_deref());
        let rating = rank.and_then(|rank| rank.ranked_rating);
        let rank_icon = self
            .presentation
            .as_ref()
            .and_then(|art| local_art(art.rank_icon_url.as_deref()));
        let player = snapshot.and_then(|snapshot| snapshot.player.game_name.as_deref());
        let fallback = rust_i18n::t!("overlay.waitingRank").into_owned();
        let headline = rank_name.map_or_else(
            || "RADIANITE".to_owned(),
            |rank| {
                rating.map_or_else(
                    || rank.to_uppercase(),
                    |rr| format!("{}  {rr} RR", rank.to_uppercase()),
                )
            },
        );
        let condensed = settings.overlay_hide_details;
        row()
            .h(px(125.))
            .px(px(11.25))
            .justify_center()
            .bg(rgb(0x202020))
            .rounded(px(7.))
            .child(
                row()
                    .w_full()
                    .h(px(if condensed { 61. } else { 98. }))
                    .justify_center()
                    .px_3()
                    .gap(px(17.))
                    .bg(gpui_kit::linear_gradient(
                        135.,
                        gpui_kit::linear_color_stop(rgb(background), 0.),
                        gpui_kit::linear_color_stop(rgb(tint), 1.),
                    ))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(rgba((muted << 8) | 0x56))
                    .text_color(rgb(foreground))
                    .font_family(".SystemUIFont")
                    .child(
                        rank_icon
                            .unwrap_or_else(|| img(self.mark.clone()))
                            .size(px(if condensed { 45. } else { 74. }))
                            .rounded(px(18.)),
                    )
                    .child(
                        column()
                            .items_center()
                            .min_w_0()
                            .when(rank_name.is_none(), |copy| {
                                copy.child(
                                    div()
                                        .text_size(px(8.5))
                                        .line_height(px(13.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(muted))
                                        .child("P O W E R E D   B Y"),
                                )
                            })
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(if condensed { 20. } else { 24. }))
                                    .line_height(px(34.))
                                    .font_weight(FontWeight::BLACK)
                                    .child(headline),
                            )
                            .when(!condensed, |copy| {
                                copy.child(
                                    row()
                                        .mt(px(8.))
                                        .gap(px(6.))
                                        .text_size(px(11.25))
                                        .line_height(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(icon(IconName::Activity).text_color(rgb(accent)))
                                        .child(
                                            div()
                                                .truncate()
                                                .child(player.unwrap_or(&fallback).to_owned()),
                                        ),
                                )
                            }),
                    ),
            )
    }

    fn discord(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let status = self.snapshot.as_ref().map(|snapshot| &snapshot.rpc_status);
        let enabled = status.is_some_and(|status| status.enabled);
        let connected = status.is_some_and(|status| status.connected);
        let can_toggle = status.is_some_and(|status| status.configured || status.enabled);
        let preview = status.and_then(|status| status.preview.as_ref());
        let color = status_color(
            "discord-connection",
            if connected { SUCCESS } else { MUTED },
            window,
            cx,
        );
        panel_shell()
            .flex_1()
            .gap(px(9.))
            .child(
                panel_header("discord.title", discord_icon()).child(
                    action_button("rpc")
                        .outline()
                        .icon(icon(if enabled {
                            IconName::CircleStop
                        } else {
                            IconName::Play
                        }))
                        .label(text(if enabled {
                            "common.disable"
                        } else {
                            "common.enable"
                        }))
                        .disabled(!can_toggle)
                        .on_click(cx.listener(|view, _, _, cx| view.toggle_rpc(cx))),
                ),
            )
            .child(
                row()
                    .gap_2()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color)
                    .child(dot(color))
                    .child(text(if connected {
                        "common.connected"
                    } else {
                        "common.disconnected"
                    })),
            )
            .child(note(text("discord.friendsSee")))
            .child(preview.map_or_else(
                || {
                    div()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgba(BORDER))
                        .bg(rgb(0x1a1b1e))
                        .p(px(11.25))
                        .text_sm()
                        .line_height(px(19.))
                        .text_color(rgb(MUTED))
                        .child(text(if can_toggle {
                            "discord.noMatch"
                        } else {
                            "discord.notConfigured"
                        }))
                        .into_any_element()
                },
                |preview| {
                    let card = discord_preview::card(preview, &self.mark, window, cx);
                    fade_in(card, "discord-preview", cx)
                },
            ))
    }

    fn paste_streamkit_link(&mut self, cx: &mut Context<Self>) {
        let url = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .and_then(|text| crate::voice_overlay::parse_streamkit_url(&text));
        self.voice_error = match url {
            Some(url) => {
                let desktop = cx.global_mut::<Desktop>();
                let mut settings = desktop.settings.clone();
                settings.stream_kit_url = Some(url.into());
                match settings.save(&desktop.settings_path) {
                    Ok(()) => {
                        desktop.settings = settings;
                        None
                    }
                    Err(error) => {
                        Some(format!("Could not save the StreamKit link: {error}").into())
                    }
                }
            }
            None => {
                Some("Copy an official Discord StreamKit voice widget link, then try again.".into())
            }
        };
        cx.notify();
    }

    #[cfg(any(windows, target_os = "linux"))]
    fn toggle_voice_window(&mut self, cx: &mut Context<Self>) {
        let desktop = cx.global_mut::<Desktop>();
        let visible = !desktop.voice_window.visible;
        let url = if visible {
            let Some(url) = desktop
                .settings
                .stream_kit_url
                .as_deref()
                .and_then(crate::voice_overlay::parse_streamkit_url)
            else {
                self.voice_error = Some("Paste a valid StreamKit voice widget link first.".into());
                cx.notify();
                return;
            };
            Some(url)
        } else {
            None
        };
        let reply = match desktop.voice_window.set(url) {
            Ok(reply) => reply,
            Err(error) => {
                self.voice_error =
                    Some(format!("Could not open the voice overlay: {error}").into());
                cx.notify();
                return;
            }
        };
        self.voice_error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = reply.await.unwrap_or_else(|error| Err(error.to_string()));
            cx.update(|cx| {
                let window = &mut cx.global_mut::<Desktop>().voice_window;
                window.busy = false;
                if result.is_ok() {
                    window.visible = visible;
                }
                let _ = view.update(cx, |view, cx| {
                    view.voice_error = result
                        .err()
                        .map(|error| format!("Could not open the voice overlay: {error}").into());
                    cx.notify();
                });
                cx.refresh_windows();
            });
        })
        .detach();
    }

    fn voice(&self, cx: &mut Context<Self>) -> Div {
        let linked = cx.global::<Desktop>().settings.stream_kit_url.is_some();
        #[cfg(any(windows, target_os = "linux"))]
        let (visible, busy) = {
            let window = &cx.global::<Desktop>().voice_window;
            (window.visible, window.busy)
        };
        #[cfg(not(any(windows, target_os = "linux")))]
        let visible = false;
        #[cfg(any(windows, target_os = "linux"))]
        let toggle = (linked || visible).then(|| {
            action_button("streamkit-toggle")
                .secondary()
                .label(text(if visible {
                    "voice.hideOnScreen"
                } else {
                    "voice.showOnScreen"
                }))
                .disabled(busy)
                .loading(busy)
                .on_click(cx.listener(|view, _, _, cx| view.toggle_voice_window(cx)))
        });
        #[cfg(not(any(windows, target_os = "linux")))]
        let toggle: Option<Button> = None;
        panel_shell()
            .flex_1()
            .child(panel_header("voice.streamKitTitle", discord_icon()))
            .child(
                row()
                    .flex_1()
                    .min_h(px(120.))
                    .gap(px(11.25))
                    .p(px(11.25))
                    .rounded(px(6.))
                    .bg(rgb(0x141416))
                    .child(
                        row()
                            .size(px(33.75))
                            .flex_shrink_0()
                            .justify_center()
                            .rounded(px(6.))
                            .bg(rgb(0x1c1c1f))
                            .child(discord_icon()),
                    )
                    .child(
                        column()
                            .min_w_0()
                            .gap(px(2.))
                            .text_xs()
                            .child(div().font_weight(FontWeight::MEDIUM).child(if visible {
                                text("voice.streamKitVisible")
                            } else if linked {
                                text("voice.streamKitReady")
                            } else {
                                text("voice.streamKitEmpty")
                            }))
                            .child(
                                note(if visible {
                                    text("voice.streamKitWaiting")
                                } else if linked {
                                    text("voice.streamKitHiddenHint")
                                } else {
                                    text("voice.streamKitInstructions")
                                })
                                .line_height(px(18.)),
                            ),
                    ),
            )
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .children(toggle)
                    .child(
                        action_button("streamkit")
                            .secondary()
                            .label(text("voice.streamKitOpen"))
                            .on_click(|_, _, cx| {
                                cx.open_url("https://streamkit.discord.com/overlay")
                            }),
                    )
                    .child(
                        action_button("streamkit-paste")
                            .ghost()
                            .label(text("voice.streamKitChangeLink"))
                            .on_click(cx.listener(|view, _, _, cx| view.paste_streamkit_link(cx))),
                    ),
            )
            .children(self.voice_error.clone().map(note))
    }

    fn updates(&self, cx: &mut Context<Self>) -> Div {
        let version = self
            .release
            .as_ref()
            .map(|release| release.tag_name.clone());
        let item = |name, label, value: SharedString| {
            row()
                .justify_between()
                .gap_2()
                .min_h(px(30.))
                .text_sm()
                .child(
                    row()
                        .gap_2()
                        .child(icon(name).text_color(rgb(MUTED)))
                        .child(text(label)),
                )
                .child(mono(cx).child(value))
        };
        panel_shell()
            .flex_1()
            .gap(px(7.))
            .child(panel_header("updates.title", icon(IconName::Rocket)))
            .child(
                column()
                    .child(
                        item(IconName::Tag, "updates.currentVersion", VERSION.into())
                            .id("current-release")
                            .cursor_pointer()
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.release_notes
                                    .update(cx, |notes, cx| notes.open(None, window, cx));
                            })),
                    )
                    .children(version.map(|version| {
                        item(IconName::Sparkles, "updates.latestVersion", version.into())
                            .id("latest-release")
                            .cursor_pointer()
                            .on_click(cx.listener(|view, _, window, cx| {
                                if let Some(release) = view.release.clone() {
                                    view.release_notes.update(cx, |notes, cx| {
                                        notes.open(Some(release), window, cx)
                                    });
                                }
                            }))
                    }))
                    .child(
                        item(
                            IconName::Rocket,
                            "updates.status",
                            self.update_message.clone(),
                        )
                        .border_t_1()
                        .border_color(rgba(0xffffff15)),
                    )
                    .child(
                        item(
                            IconName::Clock,
                            "updates.lastChecked",
                            self.last_update_check
                                .clone()
                                .unwrap_or_else(|| text("updates.never")),
                        )
                        .border_t_1()
                        .border_color(rgba(0xffffff15)),
                    ),
            )
            .child(note(self.update_message.clone()))
            .children(
                self.release
                    .as_ref()
                    .and_then(|release| release.body.as_deref())
                    .and_then(|body| body.lines().find(|line| !line.is_empty()))
                    .map(|summary| note(summary.to_owned()).truncate()),
            )
            .child(
                row()
                    .gap_2()
                    .child(icon(IconName::ShieldCheck).text_color(rgb(SUCCESS)))
                    .child(note("Signed installation is pending for native builds.")),
            )
            .child(
                row()
                    .gap_2()
                    .child(
                        action_button("check-updates")
                            .outline()
                            .flex_1()
                            .icon(icon(IconName::RefreshCw))
                            .label(text("updates.check"))
                            .disabled(self.checking)
                            .loading(self.checking)
                            .on_click(cx.listener(|view, _, _, cx| view.check_updates(cx))),
                    )
                    .child(
                        action_button("open-releases")
                            .primary()
                            .flex_1()
                            .icon(icon(IconName::Download))
                            .label(text("updates.install"))
                            .disabled(true),
                    ),
            )
    }

    fn footer(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let elapsed = cx.global::<Desktop>().started.elapsed().as_secs();
        let time = format!(
            "{:02}:{:02}:{:02}",
            elapsed / 3600,
            elapsed / 60 % 60,
            elapsed % 60
        );
        let snapshot = self.snapshot.as_ref();
        let sync = snapshot
            .and_then(|snapshot| {
                chrono::DateTime::parse_from_rfc3339(&snapshot.diagnostics.updated_at).ok()
            })
            .map(|time| {
                let age = (chrono::Utc::now().timestamp() - time.timestamp()).max(0);
                if age == 1 {
                    "1 second ago".to_owned()
                } else if age < 60 {
                    format!("{age} seconds ago")
                } else {
                    time.with_timezone(&chrono::Local)
                        .format("%H:%M:%S")
                        .to_string()
                }
            })
            .unwrap_or_else(|| text("common.notAvailable").to_string());
        row()
            .h(px(37.))
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgba(BORDER))
            .px(px(15.))
            .gap(px(18.75))
            .children(
                snapshot.map(|snapshot| {
                    status_pill(&snapshot.diagnostics.status.kind, false, window, cx)
                }),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(note(text("statusBar.lastSync")))
                    .child(div().text_xs().child(sync)),
            )
            .child(
                row()
                    .gap(px(6.))
                    .ml_auto()
                    .child(icon(IconName::Clock).text_color(rgb(MUTED)))
                    .child(note(text("statusBar.uptime")))
                    .child(mono(cx).text_xs().child(time)),
            )
    }
}

pub(crate) struct DashboardSurface(
    pub gpui_kit::Entity<Dashboard>,
    pub gpui_kit::Entity<preferences::SettingsDialog>,
);

impl Render for DashboardSurface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = interface_scale(cx);
        window.set_rem_size(px(scale));
        div()
            .size_full()
            .child(
                self.0
                    .clone()
                    .cached(gpui_kit::StyleRefinement::default().size_full()),
            )
            .child(self.1.clone())
            .child(self.0.read(cx).release_notes.clone())
    }
}

fn interface_scale(cx: &App) -> f32 {
    match cx.global::<Desktop>().settings.interface_scale.as_str() {
        "compact" => 14.,
        "comfortable" => 16.,
        _ => 15.,
    }
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = interface_scale(cx);
        column()
            .size_full()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(FOREGROUND))
            .font_family(cx.theme().font_family.clone())
            .text_size(px(scale))
            .line_height(px(1.45 * scale))
            .child(self.title_bar(window, cx))
            .child(
                div()
                    .id("dashboard-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_3()
                    .child(
                        column()
                            .gap_3()
                            .w_full()
                            .max_w(px(1400.))
                            .mx_auto()
                            .children(
                                self.error
                                    .clone()
                                    .map(|error| note(error).text_color(rgb(PRIMARY))),
                            )
                            .child(
                                div().flex().gap_3().child(self.match_panel(cx)).child(
                                    column()
                                        .gap(px(9.5))
                                        .min_w(px(330.))
                                        .flex_basis(gpui_kit::relative(0.3825))
                                        .child(self.diagnostics(window, cx))
                                        .child(self.obs(cx)),
                                ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_3()
                                    .child(self.discord(window, cx))
                                    .child(self.voice(cx))
                                    .child(self.updates(cx)),
                            ),
                    ),
            )
            .child(self.footer(window, cx))
    }
}

fn row() -> Div {
    div().flex().items_center()
}
fn column() -> Div {
    div().flex().flex_col()
}
fn note(value: impl Into<SharedString>) -> Div {
    div().text_xs().text_color(rgb(MUTED)).child(value.into())
}
fn mono(cx: &App) -> Div {
    div()
        .font_family(cx.theme().mono_font_family.clone())
        .font_weight(FontWeight::SEMIBOLD)
}
fn discord_icon() -> Icon {
    Icon::default()
        .data(include_bytes!("../assets/discord/discord-symbol-white.svg"))
        .small()
}
fn obs_icon() -> Icon {
    Icon::default()
        .data(include_bytes!("../assets/obs-studio.svg"))
        .small()
}
fn icon(name: IconName) -> Icon {
    let asset: &[u8] = match name {
        IconName::Activity => include_bytes!("../assets/solar/bold-pulse.svg"),
        IconName::CircleCheck => include_bytes!("../assets/solar/bold-check-circle.svg"),
        IconName::CircleX => include_bytes!("../assets/solar/bold-close-circle.svg"),
        IconName::User => include_bytes!("../assets/solar/bold-user.svg"),
        IconName::Gamepad2 => include_bytes!("../assets/solar/bold-gamepad.svg"),
        IconName::Users => include_bytes!("../assets/solar/bold-users-group-rounded.svg"),
        IconName::Trophy => include_bytes!("../assets/solar/bold-cup.svg"),
        IconName::Contact => include_bytes!("../assets/solar/bold-user-id.svg"),
        IconName::Map => include_bytes!("../assets/solar/bold-map.svg"),
        IconName::Hourglass => include_bytes!("../assets/solar/bold-hourglass.svg"),
        IconName::Medal => include_bytes!("../assets/solar/bold-medal-star.svg"),
        IconName::ChartNoAxesColumn => include_bytes!("../assets/solar/bold-chart-2.svg"),
        IconName::Globe => include_bytes!("../assets/solar/bold-globe.svg"),
        IconName::RefreshCw => include_bytes!("../assets/solar/bold-refresh.svg"),
        IconName::Settings => include_bytes!("../assets/solar/bold-settings.svg"),
        IconName::Minus => include_bytes!("../assets/solar/linear-minus.svg"),
        IconName::X => include_bytes!("../assets/solar/linear-close.svg"),
        IconName::Play => include_bytes!("../assets/solar/bold-play.svg"),
        IconName::CircleStop => include_bytes!("../assets/solar/bold-stop-circle.svg"),
        IconName::Copy => include_bytes!("../assets/solar/bold-copy.svg"),
        IconName::Rocket => include_bytes!("../assets/solar/bold-rocket.svg"),
        IconName::Clock => include_bytes!("../assets/solar/bold-clock-circle.svg"),
        IconName::Tag => include_bytes!("../assets/solar/bold-tag.svg"),
        IconName::ShieldCheck => include_bytes!("../assets/solar/bold-shield-check.svg"),
        IconName::Heart => include_bytes!("../assets/solar/bold-heart.svg"),
        IconName::Info => include_bytes!("../assets/solar/bold-info-circle.svg"),
        IconName::Palette => include_bytes!("../assets/solar/bold-palette.svg"),
        IconName::Download => include_bytes!("../assets/solar/bold-download.svg"),
        _ => return Icon::default().path(name.path()).small(),
    };
    Icon::default().data(asset).small()
}
fn dot(color: Rgba) -> Div {
    div().size(px(6.)).flex_shrink_0().rounded_full().bg(color)
}
fn tool_button(id: &'static str, name: IconName, label: SharedString) -> Button {
    Button::new(id)
        .small()
        .size(px(30.))
        .ghost()
        .icon(icon(name))
        .tooltip(label)
}
fn action_button(id: &'static str) -> Button {
    Button::new(id).small().h(px(25.)).text_size(px(11.25))
}
fn panel_shell() -> Div {
    column()
        .min_w_0()
        .rounded(px(9.))
        .border_1()
        .border_color(rgba(0xffffff18))
        .bg(rgb(CARD))
        .px(px(13.125))
        .py(px(11.25))
        .gap(px(11.25))
}
fn panel_header(title: &str, symbol: Icon) -> Div {
    row().justify_between().gap_2().min_h(px(20.)).child(
        row()
            .gap(px(8.))
            .min_w_0()
            .child(symbol.text_color(rgb(MUTED)))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(text(title)),
            ),
    )
}
fn panel(title: &str, name: IconName) -> Div {
    panel_shell().child(panel_header(title, icon(name)))
}
#[derive(Clone, PartialEq)]
struct StatusColor(Rgba);

impl Interpolate for StatusColor {
    fn interpolate(&self, target: &Self, progress: f32) -> Self {
        Self(gpui_kit::Interpolate::interpolate(
            self.0, target.0, progress,
        ))
    }
}

fn status_color(id: impl Into<ElementId>, color: u32, window: &mut Window, cx: &mut App) -> Rgba {
    let motion = &cx.theme().motion;
    let policy = Transition::new(motion.duration_normal).easing(motion.easing_move.clone());
    transition(id.into(), StatusColor(rgb(color)), policy, window, cx).0
}

fn dialog_progress(id: &'static str, open: bool, window: &mut Window, cx: &mut App) -> Option<f32> {
    let motion = &cx.theme().motion;
    let sample = Presence::new(id, open)
        .transition(Transition::new(motion.duration_normal).easing(motion.easing_move.clone()))
        .sample(window, cx);
    sample
        .should_render()
        .then_some(sample.progress.clamp(0., 1.))
}

fn dialog_popup(popup: Div, progress: f32, open: bool) -> Div {
    popup
        .relative()
        .top(px(7. * (1. - progress)))
        .opacity(progress)
        .occlude()
        .when(!open, |popup| {
            popup.child(div().absolute().inset_0().occlude())
        })
}

fn dialog_backdrop(progress: f32) -> Div {
    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(0x00000099).opacity(progress))
}

fn fade_in(element: Div, id: impl Into<ElementId>, cx: &App) -> AnyElement {
    let motion = &cx.theme().motion;
    if motion.duration_fast.is_zero() {
        return element.into_any_element();
    }
    let easing = motion.easing_enter.clone();
    element
        .with_animation(
            id,
            Animation::new(motion.duration_fast).with_easing(move |t| easing.sample(t)),
            |element, progress| element.opacity(0.55 + 0.45 * progress),
        )
        .into_any_element()
}

fn status_pill(
    kind: &CoreStatusKind,
    colored_text: bool,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    use CoreStatusKind::*;
    let (key, color) = match kind {
        NoRiotInstall => ("noRiotInstall", PRIMARY),
        RiotClientClosed => ("riotClientClosed", MUTED),
        RiotClientOnly => ("riotClientOnly", SUCCESS),
        ValorantLaunching => ("valorantLaunching", 0xf1c15e),
        ValorantReady => ("valorantReady", SUCCESS),
        AuthExpired => ("authExpired", PRIMARY),
        Disconnected => ("disconnected", MUTED),
        Degraded => ("degraded", 0xf1c15e),
        Error => ("error", PRIMARY),
    };
    let channel = if colored_text {
        "title-status"
    } else {
        "footer-status"
    };
    let color = status_color(channel, color, window, cx);
    row()
        .gap_1()
        .text_xs()
        .text_color(if colored_text { color } else { rgb(FOREGROUND) })
        .child(dot(color))
        .child(text(&format!("status.pill.{key}")))
}
fn account_ready(value: &DiagnosticSnapshot) -> bool {
    value.access_token_ready && value.entitlement_token_ready
}
fn local_art(path: Option<&str>) -> Option<gpui_kit::Img> {
    path.filter(|path| !path.starts_with("https://"))
        .map(|path| img(PathBuf::from(path)))
}
