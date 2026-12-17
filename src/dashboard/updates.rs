use chrono::{DateTime, Local};
use gpui_kit::Entity;

use crate::riot::state::LocalizedMessage;

use super::*;

#[derive(Default)]
pub(crate) struct Updater {
    state: State,
    release: Option<releases::Release>,
    last_checked: Option<DateTime<Local>>,
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Checking,
    Current,
    Available,
    #[cfg(all(windows, target_arch = "x86_64"))]
    Installing {
        progress: f32,
        message: LocalizedMessage,
    },
    Error(String),
}

impl Updater {
    pub(super) fn check_on_start(&mut self, cx: &mut Context<Self>) {
        if matches!(self.state, State::Idle) {
            self.check(cx);
        }
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.state = State::Checking;
        let task = cx.global::<Desktop>().runtime.spawn(releases::check());
        cx.spawn(async move |updater, cx| {
            let result = task
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = updater.update(cx, |updater, cx| {
                updater.last_checked = Some(Local::now());
                updater.state = match result {
                    Ok(release) => {
                        updater.release = release;
                        if updater.release.is_some() {
                            State::Available
                        } else {
                            State::Current
                        }
                    }
                    Err(error) => {
                        updater.release = None;
                        State::Error(error)
                    }
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn busy(&self) -> bool {
        match self.state {
            State::Checking => true,
            #[cfg(all(windows, target_arch = "x86_64"))]
            State::Installing { .. } => true,
            _ => false,
        }
    }

    fn can_install(&self) -> bool {
        #[cfg(all(windows, target_arch = "x86_64"))]
        return !self.busy()
            && self
                .release
                .as_ref()
                .is_some_and(|release| release.installer.is_some());
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        false
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    fn install(&mut self, cx: &mut Context<Self>) {
        if !self.can_install() {
            return;
        }
        let Some(release) = self.release.clone() else {
            return;
        };
        self.state = State::Installing {
            progress: 0.,
            message: with_arg("updates.installing", "version", release.tag_name.clone()),
        };
        let (send, receive) = async_channel::unbounded();
        let task = cx.global::<Desktop>().runtime.spawn(async move {
            releases::download(release, move |progress| {
                let _ = send.try_send(progress);
            })
            .await
        });
        cx.spawn(async move |updater, cx| {
            while let Ok(progress) = receive.recv().await {
                if updater
                    .update(cx, |updater, cx| {
                        updater.state = install_progress(progress);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = task
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = updater.update(cx, |updater, cx| {
                match result.and_then(|installer| installer.launch()) {
                    Ok(()) => {
                        if let Some(main) = cx.global::<Desktop>().main {
                            let _ = main.update(cx, |_, window, cx| {
                                crate::window_state::remember(window, cx)
                            });
                        }
                        cx.quit();
                    }
                    Err(error) => {
                        updater.state = State::Error(error);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn status(&self) -> (SharedString, u32) {
        match &self.state {
            State::Idle => (text("updates.state.idle"), MUTED),
            State::Checking => (text("updates.state.checking"), MUTED),
            State::Current => (text("updates.state.current"), SUCCESS),
            State::Available => (
                self.release.as_ref().map_or_else(
                    || text("updates.state.available"),
                    |release| {
                        crate::ui_text::message(&with_arg(
                            "updates.availableShort",
                            "version",
                            release.tag_name.trim_start_matches('v').to_owned(),
                        ))
                    },
                ),
                PRIMARY,
            ),
            #[cfg(all(windows, target_arch = "x86_64"))]
            State::Installing { .. } => (text("updates.state.installing"), PRIMARY),
            State::Error(_) => (text("updates.state.error"), PRIMARY),
        }
    }

    fn message(&self) -> Option<LocalizedMessage> {
        match &self.state {
            State::Idle => None,
            State::Checking => Some(LocalizedMessage::key("updates.checking")),
            State::Current => Some(LocalizedMessage::key("updates.current")),
            State::Available if !releases::CAN_INSTALL => None,
            State::Available => self
                .release
                .as_ref()
                .map(|release| with_arg("updates.available", "version", release.tag_name.clone())),
            #[cfg(all(windows, target_arch = "x86_64"))]
            State::Installing { message, .. } => Some(message.clone()),
            State::Error(error) => Some(LocalizedMessage::technical(
                "updates.state.error",
                error.clone(),
            )),
        }
    }
}

fn with_arg(key: &str, arg: &str, value: String) -> LocalizedMessage {
    let mut message = LocalizedMessage::key(key);
    message.args.insert(arg.to_owned(), value);
    message
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install_progress(progress: releases::DownloadProgress) -> State {
    match progress {
        releases::DownloadProgress::Receiving { bytes, total } => {
            let format_size = |bytes| format!("{:.1} MiB", bytes as f64 / (1024. * 1024.));
            let size = format_size(bytes);
            if let Some(total) = total.filter(|total| *total > 0) {
                let mut message = with_arg("updates.downloadedOf", "downloaded", size);
                message.args.insert("total".into(), format_size(total));
                State::Installing {
                    progress: (bytes as f32 / total as f32).min(0.99),
                    message,
                }
            } else {
                State::Installing {
                    progress: 0.35,
                    message: with_arg("updates.downloaded", "downloaded", size),
                }
            }
        }
        releases::DownloadProgress::Verifying => State::Installing {
            progress: 0.99,
            message: LocalizedMessage::key("updates.verifying"),
        },
    }
}

fn last_checked(checked: Option<DateTime<Local>>) -> SharedString {
    let Some(checked) = checked else {
        return text("updates.never");
    };
    let now = Local::now();
    let minutes = now.signed_duration_since(checked).num_minutes();
    let days = now
        .date_naive()
        .signed_duration_since(checked.date_naive())
        .num_days();
    text(match (minutes, days) {
        (..=0, _) => "updates.relativeTime.justNow",
        (1, _) => "updates.relativeTime.minuteAgo",
        (2..=59, _) => "updates.relativeTime.whileAgo",
        (_, 0) => "updates.relativeTime.today",
        (_, 1) => "updates.relativeTime.yesterday",
        _ => return checked.format("%Y-%m-%d").to_string().into(),
    })
}

pub(super) fn card(notes: &Entity<release_notes::ReleaseNotes>, cx: &App) -> Div {
    let handle = &cx.global::<Desktop>().updater;
    let updater = handle.read(cx);
    let (status, color) = updater.status();
    let item = |name, label, value: Div| {
        row()
            .justify_between()
            .gap_2()
            .min_h(px(30.))
            .text_sm()
            .child(
                row()
                    .min_w_0()
                    .gap_2()
                    .child(icon(name).text_color(rgb(MUTED)))
                    .child(text(label)),
            )
            .child(value)
    };
    let release_row =
        |id, name, label, version: SharedString, release: Option<releases::Release>| {
            let notes = notes.clone();
            gpui_kit::base::Button::new(id)
                .w_full()
                .rounded_md()
                .cursor_pointer()
                .hover(|button| button.bg(rgba(0xffffff0a)))
                .focus_visible(|button| button.bg(rgba(0xffffff15)))
                .accessibility_label(format!("{} {version}", text(label)))
                .child(item(
                    name,
                    label,
                    row()
                        .gap_1()
                        .child(mono(cx).child(version))
                        .child(icon(IconName::ExternalLink).text_color(rgb(MUTED))),
                ))
                .on_click(move |_, window, cx| {
                    notes.update(cx, |notes, cx| notes.open(release.clone(), window, cx));
                })
        };

    let card = panel_shell()
        .flex_1()
        .gap(px(7.))
        .child(panel_header("updates.title", icon(IconName::Rocket)))
        .child(
            column()
                .child(release_row(
                    "current-release",
                    IconName::Tag,
                    "updates.currentVersion",
                    VERSION.into(),
                    None,
                ))
                .child(
                    item(
                        IconName::Rocket,
                        "updates.status",
                        div()
                            .text_color(rgb(color))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(status),
                    )
                    .border_t_1()
                    .border_color(rgba(0xffffff15)),
                )
                .child(
                    item(
                        IconName::Clock,
                        "updates.lastChecked",
                        mono(cx).child(last_checked(updater.last_checked)),
                    )
                    .border_t_1()
                    .border_color(rgba(0xffffff15)),
                )
                .when_some(updater.release.as_ref(), |content, release| {
                    content
                        .child(
                            release_row(
                                "latest-release",
                                IconName::Sparkles,
                                "updates.latestVersion",
                                release.tag_name.clone().into(),
                                Some(release.clone()),
                            )
                            .border_t_1()
                            .border_color(rgba(0xffffff15)),
                        )
                        .when_some(release.published_at, |content, date| {
                            content.child(
                                item(
                                    IconName::Calendar,
                                    "updates.released",
                                    mono(cx).child(
                                        date.with_timezone(&Local).format("%Y-%m-%d").to_string(),
                                    ),
                                )
                                .border_t_1()
                                .border_color(rgba(0xffffff15)),
                            )
                        })
                }),
        );

    #[cfg(all(windows, target_arch = "x86_64"))]
    let card = card.when(matches!(updater.state, State::Installing { .. }), |card| {
        let State::Installing { progress, .. } = updater.state else {
            return card;
        };
        card.child(
            div()
                .h_1p5()
                .w_full()
                .rounded_full()
                .bg(rgba(BORDER))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(gpui_kit::relative(progress))
                        .rounded_full()
                        .bg(rgb(PRIMARY)),
                ),
        )
    });

    let install = action_button("install-update")
        .primary()
        .flex_1()
        .icon(icon(IconName::Download))
        .label(text("updates.install"))
        .disabled(!updater.can_install());
    #[cfg(all(windows, target_arch = "x86_64"))]
    let install = install.on_click({
        let handle = handle.clone();
        move |_, _, cx| handle.update(cx, Updater::install)
    });

    card.children(
        updater
            .message()
            .map(|message| note(crate::ui_text::message(&message))),
    )
    .children(
        updater
            .release
            .as_ref()
            .and_then(|release| release.body.as_deref())
            .map(str::trim)
            .filter(|body| !body.is_empty())
            .map(|body| {
                column()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgba(BORDER))
                    .child(
                        row()
                            .gap_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(icon(IconName::Sparkles).text_color(rgb(PRIMARY)))
                            .child(text("updates.whatsNew")),
                    )
                    .child(note(body.lines().take(3).collect::<Vec<_>>().join("\n")).line_clamp(3))
            }),
    )
    .child(
        row()
            .gap_2()
            .child(
                icon(IconName::ShieldCheck).text_color(rgb(if releases::CAN_INSTALL {
                    SUCCESS
                } else {
                    MUTED
                })),
            )
            .child(note(text(if releases::CAN_INSTALL {
                "updates.signed"
            } else {
                "updates.installUnsupported"
            }))),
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
                    .loading(matches!(updater.state, State::Checking))
                    .disabled(updater.busy())
                    .on_click({
                        let handle = handle.clone();
                        move |_, _, cx| handle.update(cx, Updater::check)
                    }),
            )
            .child(install),
    )
}
