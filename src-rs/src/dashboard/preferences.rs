use gpui_kit::{
    component::{
        menu::{DropdownMenu as _, PopupMenuItem},
        switch::Switch,
    },
    ElementId, WeakEntity,
};

use super::*;
use crate::{
    localization::{resolve_ui_locale, ui_locales, SYSTEM_LOCALE},
    settings::{Settings, OVERLAY_THEMES},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    General,
    Appearance,
    Overlay,
    Discord,
    Voice,
    Updates,
    Support,
    Donate,
    About,
}

impl Page {
    const ALL: [Self; 9] = [
        Self::General,
        Self::Appearance,
        Self::Overlay,
        Self::Discord,
        Self::Voice,
        Self::Updates,
        Self::Support,
        Self::Donate,
        Self::About,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::General => "settings.nav.general",
            Self::Appearance => "settings.nav.appearance",
            Self::Overlay => "settings.nav.overlay",
            Self::Discord => "settings.nav.discord",
            Self::Voice => "voice.settingsTitle",
            Self::Updates => "updates.title",
            Self::Support => "settings.supportTitle",
            Self::Donate => "settings.nav.donate",
            Self::About => "settings.nav.about",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Discord | Self::Voice => discord_icon(),
            Self::Overlay => obs_icon(),
            Self::General => icon(IconName::Settings),
            Self::Appearance => icon(IconName::Palette),
            Self::Updates => icon(IconName::RefreshCw),
            Self::Support => icon(IconName::ShieldCheck),
            Self::Donate => icon(IconName::Heart),
            Self::About => icon(IconName::Info),
        }
    }
}

pub(super) fn open(window: &mut Window, cx: &mut Context<Dashboard>) {
    let view = cx.weak_entity();
    let selected = std::rc::Rc::new(std::cell::Cell::new(Page::General));
    window.open_dialog(cx, move |dialog, window, cx| {
        let active = selected.get();
        let sidebar = column()
            .w(px(195.))
            .flex_shrink_0()
            .bg(rgb(0x0c0c0e))
            .border_r_1()
            .border_color(rgba(0xffffff1c))
            .p(px(11.25))
            .gap(px(3.75))
            .child(
                div()
                    .px(px(9.375))
                    .py(px(7.5))
                    .text_size(px(13.125))
                    .text_color(rgb(MUTED))
                    .font_weight(FontWeight::MEDIUM)
                    .child(text("settings.title")),
            )
            .children(Page::ALL.into_iter().map(|page| {
                let selected = selected.clone();
                Button::new(page.title())
                    .ghost()
                    .small()
                    .h(px(31.))
                    .w_full()
                    .px(px(9.375))
                    .when(page == active, |button| button.bg(rgb(0x202023)))
                    .accessibility_label(text(page.title()))
                    .child(
                        row()
                            .w_full()
                            .gap(px(9.375))
                            .min_w_0()
                            .text_color(rgb(if page == active { FOREGROUND } else { MUTED }))
                            .child(
                                row()
                                    .size(px(15.))
                                    .justify_center()
                                    .flex_shrink_0()
                                    .child(page.icon()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.25))
                                    .line_height(px(15.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(text(page.title())),
                            ),
                    )
                    .on_click(move |_, _, cx| {
                        selected.set(page);
                        cx.refresh_windows();
                    })
            }));
        let height = window.viewport_size().height.min(px(600.)) - px(30.);
        let body = div()
            .relative()
            .flex()
            .h(height)
            .w_full()
            .overflow_hidden()
            .font_family(cx.theme().font_family.clone())
            .text_color(rgb(FOREGROUND))
            .child(sidebar)
            .child(
                div()
                    .id(("settings-pages", active as usize))
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .child(page_content(active, &view, cx)),
            )
            .child(
                div().absolute().top(px(7.5)).right(px(7.5)).child(
                    tool_button("close-settings", IconName::X, text("titleBar.close"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                ),
            );
        dialog
            .width(px(844.))
            .centered()
            .p_0()
            .rounded(px(13.125))
            .border_2()
            .border_color(rgb(0x49494b))
            .bg(rgb(0x111113))
            .close_button(false)
            .child(body)
    });
}

fn page_content(page: Page, view: &WeakEntity<Dashboard>, cx: &mut App) -> Div {
    let desktop = cx.global::<Desktop>();
    let tray_available = desktop.tray.is_some();
    let settings = desktop.settings.clone();
    let description = match page {
        Page::General => "settings.generalDescription",
        Page::Appearance => "settings.appearanceDescription",
        Page::Overlay => "settings.overlayDescription",
        Page::Discord => "settings.rpcDescription",
        Page::Voice => "voice.settingsDescription",
        Page::Updates => "settings.updatesDescription",
        Page::Support => "settings.supportDescription",
        Page::Donate => "settings.donateDescription",
        Page::About => "settings.aboutDescription",
    };
    let title = match page {
        Page::Appearance => "settings.appearanceTitle",
        Page::Overlay => "overlay.title",
        Page::About => "settings.aboutTitle",
        _ => page.title(),
    };
    let header = column()
        .gap(px(5.625))
        .child(
            div()
                .text_size(px(15.))
                .line_height(px(18.75))
                .font_weight(FontWeight::MEDIUM)
                .child(text(title)),
        )
        .child(note(text(description)).line_height(px(15.)));
    let handle = view.upgrade();
    let dashboard = handle.as_ref().map(|view| view.read(cx));
    let snapshot = dashboard.and_then(|view| view.snapshot.as_ref());
    let url = snapshot.and_then(|snapshot| snapshot.overlay_status.url.clone());

    let body = match page {
        Page::General => column()
            .gap(px(11.25))
            .child(preference(
                "settings.appLanguage",
                "settings.appLanguageDescription",
                locale_selector("ui-locale", &settings.ui_locale, true, view.clone()),
            ))
            .child(toggle_preference(
                "autostart",
                "settings.runAtBoot",
                settings.run_at_boot,
                !tray_available,
                |settings, value| settings.run_at_boot = value,
                view,
            ))
            .child(preference(
                "settings.closeBehavior",
                "settings.closeBehaviorDescription",
                options(
                    "tray",
                    if settings.low_resource_mode {
                        "tray"
                    } else {
                        "quit"
                    },
                    &[
                        ("tray", "settings.closeBehaviorTray"),
                        ("quit", "settings.closeBehaviorQuit"),
                    ],
                    !tray_available,
                    view,
                    |settings, value| settings.low_resource_mode = value == "tray",
                ),
            ))
            .child(toggle_preference(
                "remember-window",
                "settings.rememberWindowState",
                settings.remember_window_state,
                false,
                |settings, value| settings.remember_window_state = value,
                view,
            ))
            .children(development_row(cx)),
        Page::Appearance => column()
            .gap(px(11.25))
            .child(preference(
                "settings.interfaceScale",
                "settings.interfaceScaleDescription",
                options(
                    "scale",
                    &settings.interface_scale,
                    &[
                        ("compact", "settings.interfaceScaleCompact"),
                        ("default", "settings.interfaceScaleDefault"),
                        ("comfortable", "settings.interfaceScaleComfortable"),
                    ],
                    false,
                    view,
                    |settings, value| settings.interface_scale = value.to_owned(),
                ),
            ))
            .child(toggle_preference(
                "motion",
                "settings.reduceMotion",
                settings.reduce_motion,
                false,
                |settings, value| settings.reduce_motion = value,
                view,
            )),
        Page::Overlay => column()
            .gap(px(11.25))
            .child(note(text("overlay.sourceUrl")))
            .child(
                mono(cx)
                    .p_2()
                    .text_xs()
                    .border_1()
                    .border_color(rgba(BORDER))
                    .rounded(px(6.))
                    .child(
                        url.clone()
                            .map(SharedString::from)
                            .unwrap_or_else(|| text("overlay.notRunning")),
                    ),
            )
            .child(
                row()
                    .gap_2()
                    .child(
                        Button::new("settings-copy-obs")
                            .outline()
                            .small()
                            .label(text("overlay.copyUrl"))
                            .disabled(url.is_none())
                            .on_click({
                                let url = url.clone();
                                move |_, _, cx| {
                                    if let Some(url) = &url {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            url.clone(),
                                        ));
                                    }
                                }
                            }),
                    )
                    .child(
                        Button::new("open-obs")
                            .outline()
                            .small()
                            .label(text("common.open"))
                            .disabled(url.is_none())
                            .on_click(move |_, _, cx| {
                                if let Some(url) = &url {
                                    cx.open_url(url);
                                }
                            }),
                    ),
            )
            .child(note(format!("{} 720 × 200", text("overlay.suggestedSize"))))
            .child(preference(
                "overlay.theme",
                "settings.overlayThemeDescription",
                build_theme_selector("settings-theme", &settings, view.clone(), false),
            ))
            .child(toggle_preference(
                "overlay-privacy",
                "settings.overlayHideDetails",
                settings.overlay_hide_details,
                false,
                |settings, value| settings.overlay_hide_details = value,
                view,
            )),
        Page::Discord => column()
            .gap(px(11.25))
            .child(preference(
                "settings.rpcEnabled",
                "settings.rpcEnabledDescription",
                Switch::new("rpc-enabled")
                    .small()
                    .checked(snapshot.is_some_and(|snapshot| snapshot.rpc_status.enabled))
                    .disabled(!snapshot.is_some_and(|snapshot| snapshot.rpc_status.configured))
                    .accessibility_label(text("settings.rpcEnabled"))
                    .on_change({
                        let view = view.clone();
                        move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| view.toggle_rpc(cx));
                        }
                    }),
            ))
            .child(preference(
                "settings.rpcLanguage",
                "settings.rpcLanguageDescription",
                locale_selector("rpc-locale", &settings.rpc_locale, false, view.clone()),
            ))
            .children(
                [
                    (
                        "rpc-start",
                        "settings.enableRpcOnStart",
                        settings.enable_rpc_on_start,
                        (|s: &mut Settings, value| s.enable_rpc_on_start = value)
                            as fn(&mut Settings, bool),
                    ),
                    (
                        "rpc-rank",
                        "settings.rpcHideRank",
                        settings.rpc_hide_rank,
                        |s, v| s.rpc_hide_rank = v,
                    ),
                    (
                        "rpc-party",
                        "settings.rpcHideParty",
                        settings.rpc_hide_party,
                        |s, v| s.rpc_hide_party = v,
                    ),
                    (
                        "rpc-elapsed",
                        "settings.rpcHideElapsed",
                        settings.rpc_hide_elapsed,
                        |s, v| s.rpc_hide_elapsed = v,
                    ),
                ]
                .into_iter()
                .map(|(id, label, checked, setter)| {
                    toggle_preference(id, label, checked, false, setter, view)
                }),
            ),
        Page::Voice => column()
            .gap_3()
            .child(note(
                "On-screen voice overlay is unavailable in the native build.",
            ))
            .child(external(
                "streamkit-settings",
                "Open Discord StreamKit".into(),
                "https://streamkit.discord.com/overlay",
            )),
        Page::Updates => column()
            .gap_3()
            .child(toggle_preference(
                "updates",
                "settings.automaticUpdateChecks",
                settings.automatic_update_checks,
                false,
                |s, v| s.automatic_update_checks = v,
                view,
            ))
            .child(note(dashboard.map_or_else(
                || text("updates.state.idle"),
                |view| view.update_message.clone(),
            )))
            .child(
                row()
                    .gap_2()
                    .child(
                        Button::new("check-settings")
                            .small()
                            .outline()
                            .label(text("updates.check"))
                            .disabled(dashboard.is_some_and(|view| view.checking))
                            .on_click({
                                let view = view.clone();
                                move |_, _, cx| {
                                    let _ = view.update(cx, |view, cx| view.check_updates(cx));
                                }
                            }),
                    )
                    .child(external(
                        "releases-settings",
                        text("updates.viewOnGitHub"),
                        releases::URL,
                    )),
            ),
        Page::Support => column()
            .gap_4()
            .children(
                snapshot
                    .map(|state| note(crate::ui_text::message(&state.diagnostics.status.message))),
            )
            .child(note(text("settings.restartMonitorDescription")))
            .child(
                Button::new("restart-settings")
                    .small()
                    .outline()
                    .label(text("settings.restartMonitor"))
                    .on_click({
                        let view = view.clone();
                        move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| view.change_monitor(true, true, cx));
                        }
                    }),
            )
            .child(note(text("settings.supportReportDescription")))
            .child(
                row()
                    .gap_2()
                    .child(
                        Button::new("copy-support")
                            .small()
                            .outline()
                            .label(text("settings.copySupportReport"))
                            .on_click({
                                let view = view.clone();
                                move |_, _, cx| {
                                    let report = view.upgrade().and_then(|view| {
                                        view.read(cx).snapshot.as_ref().map(|snapshot| {
                                            crate::support::support_report(
                                                snapshot,
                                                env!("CARGO_PKG_VERSION"),
                                            )
                                        })
                                    });
                                    if let Some(report) = report.and_then(|report| {
                                        serde_json::to_string_pretty(&report).ok()
                                    }) {
                                        cx.write_to_clipboard(ClipboardItem::new_string(report));
                                    }
                                }
                            }),
                    )
                    .child(external(
                        "report-issue",
                        text("settings.reportIssue"),
                        "https://github.com/builtbyshnk/radianite_val/issues",
                    )),
            ),
        Page::Donate => column()
            .gap_4()
            .child(note(text("settings.upiDescription")))
            .child(mono(cx).child("radcolor@upi"))
            .child(
                Button::new("upi-copy")
                    .small()
                    .outline()
                    .label(text("settings.copyUpiId"))
                    .on_click(|_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string("radcolor@upi".into()))
                    }),
            )
            .child(external(
                "razorpay",
                text("settings.donateWithRazorpay"),
                "https://razorpay.me/@shashankbaghel705",
            ))
            .child(external(
                "sponsors",
                text("settings.sponsorOnGithub"),
                "https://github.com/sponsors/radcolor",
            )),
        Page::About => column()
            .gap_3()
            .child(preference(
                "settings.version",
                "common.appName",
                mono(cx).child(VERSION),
            ))
            .child(preference(
                "settings.license",
                "",
                mono(cx).child("GPL-3.0-only"),
            ))
            .child(
                row()
                    .gap_2()
                    .child(external(
                        "repository",
                        text("settings.repository"),
                        "https://github.com/builtbyshnk/radianite_val",
                    ))
                    .child(external(
                        "website",
                        text("settings.website"),
                        "https://get.radcolor.dev/radianite",
                    )),
            ),
    };
    column()
        .p(px(26.25))
        .gap(px(26.25))
        .child(header)
        .child(body)
}

fn development_row(cx: &App) -> Option<Div> {
    #[cfg(debug_assertions)]
    {
        let desktop = cx.global::<Desktop>();
        Some(preference(
            "settings.devMode",
            "settings.devModeDescription",
            Switch::new("development-mock")
                .checked(desktop.state.dev_mode())
                .accessibility_label(text("settings.devMode"))
                .on_change(|enabled, _, cx| {
                    let enabled = *enabled;
                    let desktop = cx.global::<Desktop>();
                    let state = desktop.state.clone();
                    desktop
                        .runtime
                        .spawn(async move { state.set_dev_mode(enabled).await });
                }),
        ))
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = cx;
        None
    }
}

fn preference(title: &str, description: &str, control: impl IntoElement) -> Div {
    row()
        .justify_between()
        .gap(px(15.))
        .px(px(3.75))
        .py(px(15.))
        .border_b_1()
        .border_color(rgba(BORDER))
        .child(
            column()
                .min_w_0()
                .flex_1()
                .gap(px(3.75))
                .child(
                    div()
                        .text_size(px(11.25))
                        .line_height(px(15.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(text(title)),
                )
                .when(!description.is_empty(), |labels| {
                    labels.child(
                        note(text(description))
                            .text_size(px(11.25))
                            .line_height(px(15.)),
                    )
                }),
        )
        .child(control)
}

fn toggle_preference(
    id: &'static str,
    label: &'static str,
    checked: bool,
    disabled: bool,
    setter: fn(&mut Settings, bool),
    view: &WeakEntity<Dashboard>,
) -> Div {
    let view = view.clone();
    preference(
        label,
        &format!("{label}Description"),
        Switch::new(id)
            .checked(checked)
            .disabled(disabled)
            .accessibility_label(text(label))
            .on_change(move |value, _, cx| update(&view, cx, |settings| setter(settings, *value))),
    )
}

fn options(
    id: &'static str,
    value: &str,
    choices: &'static [(&str, &str)],
    disabled: bool,
    view: &WeakEntity<Dashboard>,
    setter: fn(&mut Settings, &str),
) -> impl IntoElement + use<> {
    let selected = value.to_owned();
    let view = view.clone();
    let label = choices
        .iter()
        .find(|(value, _)| *value == selected)
        .map_or_else(|| text("common.notAvailable"), |(_, label)| text(label));
    select_button(id, label)
        .disabled(disabled)
        .dropdown_menu(move |menu, _, _| {
            choices.iter().fold(menu, |menu, &(value, label)| {
                let view = view.clone();
                menu.item(
                    PopupMenuItem::new(text(label))
                        .checked(value == selected)
                        .on_click(move |_, _, cx| {
                            update(&view, cx, |settings| setter(settings, value))
                        }),
                )
            })
        })
}

fn select_button(id: &'static str, label: SharedString) -> Button {
    Button::new(id)
        .small()
        .outline()
        .h(px(32.))
        .min_w(px(135.))
        .text_size(px(13.125))
        .child(
            row()
                .justify_between()
                .gap_2()
                .w_full()
                .child(div().truncate().child(label))
                .child(icon(IconName::ChevronDown).text_color(rgb(MUTED))),
        )
}

fn external(id: &'static str, label: SharedString, url: &'static str) -> Button {
    Button::new(id)
        .small()
        .outline()
        .label(label)
        .on_click(move |_, _, cx| cx.open_url(url))
}

pub(super) fn theme_selector(
    id: &'static str,
    settings: &Settings,
    cx: &Context<Dashboard>,
) -> impl IntoElement + use<> {
    build_theme_selector(id, settings, cx.weak_entity(), true)
}

fn build_theme_selector(
    id: &'static str,
    settings: &Settings,
    view: WeakEntity<Dashboard>,
    fill: bool,
) -> impl IntoElement + use<> {
    let selected = settings.overlay_theme.clone();
    select_button(id, theme_label(&selected).into())
        .when(fill, |button| button.w_full())
        .dropdown_menu(move |menu, _, _| {
            OVERLAY_THEMES.into_iter().fold(menu, |menu, theme| {
                let view = view.clone();
                menu.item(
                    PopupMenuItem::new(theme_label(theme))
                        .checked(theme == selected)
                        .on_click(move |_, _, cx| {
                            update(&view, cx, |settings| {
                                settings.overlay_theme = theme.to_owned()
                            })
                        }),
                )
            })
        })
}

fn theme_label(theme: &str) -> String {
    match theme {
        "catppuccin" => "Catppuccin",
        "evergreen" => "Evergreen Veil",
        "solarized" => "Solarized Circuit",
        "porcelain" => "Porcelain Tide",
        "rose" => "Rosé Quartz",
        _ => "Nightfall",
    }
    .into()
}

fn locale_selector(
    id: &'static str,
    current: &str,
    ui: bool,
    view: WeakEntity<Dashboard>,
) -> impl IntoElement + use<> {
    let current = current.to_owned();
    let options = if ui {
        std::iter::once(SYSTEM_LOCALE.to_owned())
            .chain(ui_locales())
            .collect::<Vec<_>>()
    } else {
        let mut tags = rust_i18n::available_locales!()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        tags.sort();
        tags
    };
    select_button(id, locale_label(&current))
        .min_w(px(165.))
        .dropdown_menu(move |menu, _, _| {
            options.iter().fold(menu, |menu, locale| {
                let view = view.clone();
                let selected = locale == &current;
                let locale = locale.clone();
                menu.item(
                    PopupMenuItem::new(locale_label(&locale))
                        .checked(selected)
                        .on_click(move |_, _, cx| {
                            update(&view, cx, |settings| {
                                if ui {
                                    settings.ui_locale = locale.clone();
                                } else {
                                    settings.rpc_locale = locale.clone();
                                }
                            })
                        }),
                )
            })
        })
}

fn locale_label(locale: &str) -> SharedString {
    if locale == SYSTEM_LOCALE {
        text("settings.systemLanguage")
    } else {
        crate::localization::native_name(locale)
            .unwrap_or(locale)
            .to_owned()
            .into()
    }
}

pub(super) fn switch_row(
    id: &'static str,
    label: &'static str,
    checked: bool,
    setter: fn(&mut Settings, bool),
    cx: &Context<Dashboard>,
) -> Div {
    setting_switch(id, label, checked, false, setter, cx.weak_entity())
        .flex_1()
        .rounded(px(6.))
        .border_1()
        .border_color(rgba(BORDER))
        .px_2()
}

fn setting_switch(
    id: impl Into<ElementId>,
    key: &str,
    checked: bool,
    disabled: bool,
    setter: fn(&mut Settings, bool),
    view: WeakEntity<Dashboard>,
) -> Div {
    let label = text(key);
    row()
        .justify_between()
        .gap_2()
        .min_h(px(28.))
        .text_xs()
        .child(div().truncate().child(label.clone()))
        .child(
            Switch::new(id)
                .small()
                .checked(checked)
                .disabled(disabled)
                .accessibility_label(label)
                .on_change(move |value, _, cx| {
                    update(&view, cx, |settings| setter(settings, *value))
                }),
        )
}

fn update(view: &WeakEntity<Dashboard>, cx: &mut App, edit: impl FnOnce(&mut Settings)) {
    let desktop = cx.global_mut::<Desktop>();
    let previous = desktop.settings.clone();
    let mut settings = previous.clone();
    edit(&mut settings);
    let autostart_changed = settings.run_at_boot != previous.run_at_boot;
    if autostart_changed {
        if let Err(error) = crate::settings::set_autostart(settings.run_at_boot) {
            report_error(view, cx, format!("Could not change autostart: {error}"));
            return;
        }
    }
    if let Err(error) = settings.save(&desktop.settings_path) {
        if autostart_changed {
            let _ = crate::settings::set_autostart(previous.run_at_boot);
        }
        report_error(view, cx, format!("Could not save settings: {error}"));
        return;
    }
    let locale_changed = settings.ui_locale != previous.ui_locale;
    if locale_changed {
        rust_i18n::set_locale(&resolve_ui_locale(&settings.ui_locale));
    }
    desktop.settings = settings.clone();
    let state = desktop.state.clone();
    desktop.runtime.spawn(async move {
        settings.apply(&state, Some(&previous)).await;
    });
    let mode = desktop.quit_mode();
    let reduced_motion = desktop.settings.reduce_motion;
    cx.set_quit_mode(mode);
    set_motion(reduced_motion, cx);
    let _ = view.update(cx, |view, cx| {
        if locale_changed {
            view.update_message = text("updates.state.idle");
            view.refresh_artwork(cx);
        }
        cx.notify();
    });
    cx.refresh_windows();
}

fn report_error(view: &WeakEntity<Dashboard>, cx: &mut App, error: String) {
    let _ = view.update(cx, |view, cx| {
        view.error = Some(error.into());
        cx.notify();
    });
}

pub(crate) fn set_motion(reduced: bool, cx: &mut App) {
    use gpui_kit::component::{MotionTokens, Theme};
    Theme::update(cx, |theme| {
        let mut motion = MotionTokens::default();
        if reduced {
            motion.duration_fast = Duration::ZERO;
            motion.duration_normal = Duration::ZERO;
            motion.duration_slow = Duration::ZERO;
            motion.distance_short = gpui_kit::rems(0.);
            motion.distance_medium = gpui_kit::rems(0.);
            motion.spring_move = motion.spring_move.with_travel(false);
            motion.spring_control = motion.spring_control.with_travel(false);
        }
        theme.motion = motion;
    });
}
