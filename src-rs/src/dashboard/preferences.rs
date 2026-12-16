use gpui_kit::{
    base::{
        spring, Dialog, Easing, LogicalStyledExt as _, Presence, Switch as BaseSwitch,
        TextSelection, Transition,
    },
    component::{
        menu::{DropdownMenu as _, PopupMenuItem},
        switch::Switch,
    },
    rems, AnyElement, Bounds, Element, ElementId, FocusHandle, GlobalElementId, InspectorElementId,
    LayoutId, MouseButton, Pixels, Rems, WeakEntity, WeakFocusHandle,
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

const SETTINGS_DURATION: Duration = Duration::from_millis(150);
const SETTINGS_START_SCALE: f32 = 0.95;
const SETTINGS_REM: f32 = 15.;

pub(crate) struct SettingsDialog {
    dashboard: Option<WeakEntity<Dashboard>>,
    page: Page,
    open: bool,
    focus: FocusHandle,
    previous_focus: Option<WeakFocusHandle>,
}

impl SettingsDialog {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            dashboard: None,
            page: Page::General,
            open: false,
            focus: cx.focus_handle(),
            previous_focus: None,
        }
    }

    pub(super) fn open(
        &mut self,
        dashboard: WeakEntity<Dashboard>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open {
            return;
        }
        self.dashboard = Some(dashboard);
        self.page = Page::General;
        self.open = true;
        self.previous_focus = window.focused(cx).map(|handle| handle.downgrade());
        self.focus.focus(window, cx);
        TextSelection::clear(window, cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        if let Some(focus) = self.previous_focus.take().and_then(|focus| focus.upgrade()) {
            focus.focus(window, cx);
        } else {
            window.blur(cx);
        }
        TextSelection::clear(window, cx);
        cx.notify();
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dashboard) = self.dashboard.as_ref() else {
            return div().into_any_element();
        };
        let motion = &cx.theme().motion;
        let ease = motion.easing_enter.clone();
        let sample = Presence::new("settings-dialog", self.open)
            .transition(Transition::new(motion.duration_normal).ease(move |t| ease.sample(t)))
            .sample(window, cx);
        if !sample.should_render() {
            return div().into_any_element();
        }
        let opacity = sample.progress.clamp(0., 1.);
        let scale = SETTINGS_START_SCALE + (1. - SETTINGS_START_SCALE) * opacity;
        let active = self.page;
        let sidebar = column()
            .w(settings_length(195.))
            .flex_shrink_0()
            .bg(rgb(0x0c0c0e))
            .border_r_1()
            .border_color(rgba(0xffffff1c))
            .p(settings_length(11.25))
            .gap(settings_length(3.75))
            .child(
                div()
                    .px(settings_length(9.375))
                    .py(settings_length(7.5))
                    .text_size(settings_length(13.125))
                    .text_color(rgb(MUTED))
                    .font_weight(FontWeight::MEDIUM)
                    .child(text("settings.title")),
            )
            .children(Page::ALL.into_iter().map(|page| {
                Button::new(page.title())
                    .ghost()
                    .small()
                    .h(settings_length(31.))
                    .w_full()
                    .px(settings_length(9.375))
                    .when(page == active, |button| button.bg(rgb(0x202023)))
                    .accessibility_label(text(page.title()))
                    .child(
                        row()
                            .w_full()
                            .gap(settings_length(9.375))
                            .min_w_0()
                            .text_color(rgb(if page == active { FOREGROUND } else { MUTED }))
                            .child(
                                row()
                                    .size(settings_length(15.))
                                    .justify_center()
                                    .flex_shrink_0()
                                    .child(page.icon()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(settings_length(11.25))
                                    .line_height(settings_length(15.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(text(page.title())),
                            ),
                    )
                    .on_click(cx.listener(move |settings, _, _, cx| {
                        if settings.page != page {
                            settings.page = page;
                            cx.notify();
                        }
                    }))
            }));
        let body = div()
            .relative()
            .flex()
            .size_full()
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
                    .child(page_content(active, dashboard, cx)),
            )
            .child(
                div()
                    .absolute()
                    .top(settings_length(7.5))
                    .right(settings_length(7.5))
                    .child(
                        Button::new("close-settings")
                            .small()
                            .size(settings_length(30.))
                            .ghost()
                            .icon(icon(IconName::X))
                            .tooltip(text("titleBar.close"))
                            .accessibility_label(text("titleBar.close"))
                            .on_click(
                                cx.listener(|settings, _, window, cx| settings.close(window, cx)),
                            ),
                    ),
            );

        let viewport = window.viewport_size();
        let width = px(844.).min(viewport.width - px(32.)) * scale;
        let height = (viewport.height.min(px(600.)) - px(30.)) * scale;
        let popup = column()
            .relative()
            .w(width)
            .h(height)
            .rounded(px(13.125) * scale)
            .border(px(2.) * scale)
            .border_color(rgb(0x49494b))
            .bg(rgb(0x111113))
            .shadow_lg()
            .overflow_hidden()
            .occlude()
            .opacity(opacity)
            .child(ScaledSettings {
                child: body.into_any_element(),
                rem_size: px(SETTINGS_REM) * scale,
            })
            .when(!self.open, |popup| {
                popup.child(div().absolute().inset_0().occlude())
            });
        let dialog = cx.weak_entity();
        Dialog::new(cx)
            .accessibility_label(text("settings.title"))
            .focus_handle(self.focus.clone())
            .close_on_escape(self.open)
            .close_on_backdrop_press(false)
            .on_ok(|_, _, _| false)
            .request_close(move |_, window, cx| {
                let _ = dialog.update(cx, |dialog, cx| dialog.close(window, cx));
            })
            .backdrop(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(rgba(0x00000099).opacity(opacity))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|settings, _, window, cx| {
                            cx.stop_propagation();
                            if settings.open {
                                settings.close(window, cx);
                            }
                        }),
                    ),
            )
            .popup(popup)
            .into_any_element()
    }
}

fn settings_length(pixels: f32) -> Rems {
    rems(pixels / SETTINGS_REM)
}

struct ScaledSettings {
    child: AnyElement,
    rem_size: Pixels,
}

impl Element for ScaledSettings {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout = window.with_rem_size(Some(self.rem_size), |window| {
            self.child.request_layout(window, cx)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_rem_size(Some(self.rem_size), |window| {
            self.child.prepaint(window, cx)
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_rem_size(Some(self.rem_size), |window| self.child.paint(window, cx));
    }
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
        .gap(settings_length(5.625))
        .child(
            div()
                .text_size(settings_length(15.))
                .line_height(settings_length(18.75))
                .font_weight(FontWeight::MEDIUM)
                .child(text(title)),
        )
        .child(note(text(description)).line_height(settings_length(15.)));
    let handle = view.upgrade();
    let dashboard = handle.as_ref().map(|view| view.read(cx));
    let snapshot = dashboard.and_then(|view| view.snapshot.as_ref());
    let url = snapshot.and_then(|snapshot| snapshot.overlay_status.url.clone());

    let body = match page {
        Page::General => column()
            .gap(settings_length(11.25))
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
            .gap(settings_length(11.25))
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
            .gap(settings_length(11.25))
            .child(note(text("overlay.sourceUrl")))
            .child(
                mono(cx)
                    .p_2()
                    .text_xs()
                    .border_1()
                    .border_color(rgba(BORDER))
                    .rounded(settings_length(6.))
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
            .gap(settings_length(11.25))
            .child(preference(
                "settings.rpcEnabled",
                "settings.rpcEnabledDescription",
                settings_switch(
                    "rpc-enabled",
                    snapshot.is_some_and(|snapshot| snapshot.rpc_status.enabled),
                    true,
                )
                .disabled(!snapshot.is_some_and(|snapshot| snapshot.rpc_status.configured))
                .accessibility_label(text("settings.rpcEnabled"))
                .on_change({
                    let view = view.clone();
                    move |_, _, _, cx| {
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
                "Use the Discord Voice Overlay card on the dashboard to show or hide the widget.",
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
        .p(settings_length(26.25))
        .gap(settings_length(26.25))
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
            settings_switch("development-mock", desktop.state.dev_mode(), false)
                .accessibility_label(text("settings.devMode"))
                .on_change(|enabled, _, _, cx| {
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
        .gap(settings_length(15.))
        .px(settings_length(3.75))
        .py(settings_length(15.))
        .border_b_1()
        .border_color(rgba(BORDER))
        .child(
            column()
                .min_w_0()
                .flex_1()
                .gap(settings_length(3.75))
                .child(
                    div()
                        .text_size(settings_length(11.25))
                        .line_height(settings_length(15.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(text(title)),
                )
                .when(!description.is_empty(), |labels| {
                    labels.child(
                        note(text(description))
                            .text_size(settings_length(11.25))
                            .line_height(settings_length(15.)),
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
        settings_switch(id, checked, false)
            .disabled(disabled)
            .accessibility_label(text(label))
            .on_change(move |value, _, _, cx| {
                update(&view, cx, |settings| setter(settings, value))
            }),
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
        .h(settings_length(32.))
        .min_w(settings_length(135.))
        .text_size(settings_length(13.125))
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
        .when(fill, |button| {
            button.w_full().h(px(32.)).text_size(px(13.125))
        })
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
    select_button(id, locale_label(&current))
        .min_w(settings_length(165.))
        .dropdown_menu(move |menu, _, _| {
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

// Use the native switch interaction with a track and thumb measured in the
// same units as the rest of the popup.
fn settings_switch(id: &'static str, checked: bool, small: bool) -> BaseSwitch {
    let (width, height, thumb) = if small {
        (28., 16., 12.)
    } else {
        (36., 20., 16.)
    };
    BaseSwitch::new(id)
        .checked(checked)
        .relative()
        .w(settings_length(width))
        .h(settings_length(height))
        .rounded_full()
        .bg(rgb(0x414143))
        .border_1()
        .border_color(rgba(0x00000000))
        .focus_visible(|style| style.border_color(rgb(FOREGROUND)))
        .styles(|styles| {
            styles
                .checked(|style| style.bg(rgb(PRIMARY)))
                .disabled(|style| {
                    style.bg(rgb(if checked { PRIMARY } else { 0x414143 }).opacity(0.5))
                })
        })
        .child(SettingsThumb {
            id,
            checked,
            size: thumb,
            travel: width - thumb - 4.,
        })
}

#[derive(IntoElement)]
struct SettingsThumb {
    id: &'static str,
    checked: bool,
    size: f32,
    travel: f32,
}

impl gpui_kit::RenderOnce for SettingsThumb {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let offset = spring(
            (self.id, "settings-thumb"),
            if self.checked { 1. } else { 0. },
            cx.theme().motion.spring_move,
            window,
            cx,
        );
        div()
            .absolute()
            .top(settings_length(1.))
            .inset_s(settings_length(1. + self.travel * offset), cx)
            .size(settings_length(self.size))
            .rounded_full()
            .bg(rgb(0xf5f5f5))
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
    let previous_motion = previous.reduce_motion;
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
    if reduced_motion != previous_motion {
        set_motion(reduced_motion, cx);
    }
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
        motion.duration_normal = SETTINGS_DURATION;
        motion.easing_enter = Easing::cubic_bezier(0., 0., 0.2, 1.).expect("valid ease-out curve");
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
