use gpui_kit::{
    base::{Dialog, TextSelection},
    component::{
        spinner::Spinner,
        text::{MarkdownExtensions, TextView},
    },
    FocusHandle, WeakFocusHandle,
};

use super::*;

pub(super) struct ReleaseNotes {
    open: bool,
    version: Option<SharedString>,
    notes: Option<Result<releases::Release, String>>,
    request: Option<(Task<()>, tokio::task::AbortHandle)>,
    focus: FocusHandle,
    previous_focus: Option<WeakFocusHandle>,
}

impl ReleaseNotes {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            open: false,
            version: None,
            notes: None,
            request: None,
            focus: cx.focus_handle(),
            previous_focus: None,
        }
    }

    pub(super) fn open(
        &mut self,
        release: Option<releases::Release>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open {
            return;
        }
        self.open = true;
        self.version = Some(
            release
                .as_ref()
                .map_or(VERSION, |release| &release.tag_name)
                .into(),
        );
        self.previous_focus = window.focused(cx).map(|focus| focus.downgrade());
        self.focus.focus(window, cx);
        self.notes = release.map(Ok);
        if self.notes.is_none() {
            let task = cx.global::<Desktop>().runtime.spawn(releases::notes());
            let abort = task.abort_handle();
            self.request = Some((
                cx.spawn(async move |dialog, cx| {
                    let notes = task
                        .await
                        .map_err(|error| error.to_string())
                        .and_then(|result| result);
                    let _ = dialog.update(cx, |dialog, cx| {
                        dialog.notes = Some(notes);
                        cx.notify();
                    });
                }),
                abort,
            ));
        }
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        if let Some((_, abort)) = self.request.take() {
            abort.abort();
        }
        if let Some(focus) = self.previous_focus.take().and_then(|focus| focus.upgrade()) {
            focus.focus(window, cx);
        } else {
            window.blur(cx);
        }
        TextSelection::clear(window, cx);
        cx.notify();
    }
}

impl Render for ReleaseNotes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(progress) = dialog_progress("release-notes-dialog", self.open, window, cx) else {
            self.version = None;
            self.notes = None;
            return div().into_any_element();
        };
        let Some(version) = &self.version else {
            return div().into_any_element();
        };
        let title: SharedString = text("updates.releaseNotesTitle")
            .replace("{{version}}", version.trim_start_matches('v'))
            .into();
        let url = format!("{}/tag/{version}", releases::URL);
        let description = self
            .notes
            .as_ref()
            .and_then(|notes| notes.as_ref().ok())
            .and_then(|notes| notes.published_at)
            .map(|date| date.format("%Y-%m-%d").to_string().into())
            .unwrap_or_else(|| text("updates.releaseNotesDescription"));
        let viewport = window.viewport_size();
        let popup = column()
            .w(px(844.).min(viewport.width - px(32.)))
            .h(px(570.).min(viewport.height - px(32.)))
            .rounded(px(13.))
            .border_1()
            .border_color(rgba(BORDER))
            .bg(rgb(0x111113))
            .text_color(rgb(FOREGROUND))
            .shadow_lg()
            .overflow_hidden()
            .child(
                row()
                    .gap_3()
                    .px_6()
                    .py_4()
                    .border_b_1()
                    .border_color(rgba(BORDER))
                    .child(
                        row()
                            .size_9()
                            .justify_center()
                            .rounded_lg()
                            .bg(rgba(0xff65721a))
                            .child(icon(IconName::Rocket).text_color(rgb(PRIMARY))),
                    )
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                            .child(note(description)),
                    )
                    .child(
                        action_button("release-github")
                            .outline()
                            .icon(icon(IconName::ExternalLink))
                            .label(text("updates.viewOnGitHub"))
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                    .child(
                        tool_button("release-close", IconName::X, text("titleBar.close"))
                            .on_click(cx.listener(|view, _, window, cx| view.close(window, cx))),
                    ),
            )
            .child(
                div()
                    .id("release-notes-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_6()
                    .child(match &self.notes {
                        Some(Ok(notes)) => {
                            let body = notes
                                .body
                                .as_deref()
                                .map(str::trim)
                                .filter(|body| !body.is_empty());
                            let markdown = TextView::markdown(
                                "release-notes-body",
                                body.map(SharedString::from)
                                    .unwrap_or_else(|| text("updates.noReleaseNotes")),
                            )
                            .markdown_extensions(MarkdownExtensions::default().raw_html(false))
                            .on_link_click(|url, _, _, cx| {
                                if url.starts_with("https://") || url.starts_with("http://") {
                                    cx.open_url(url);
                                }
                            })
                            .text_sm();
                            fade_in(div().child(markdown), "release-notes-loaded", cx)
                        }
                        None => row()
                            .h(px(195.))
                            .justify_center()
                            .gap_2()
                            .child(Spinner::new().small())
                            .child(note(text("updates.loadingReleaseNotes")))
                            .into_any_element(),
                        Some(Err(_)) => row()
                            .h(px(195.))
                            .justify_center()
                            .child(note(text("updates.releaseNotesError")))
                            .into_any_element(),
                    }),
            );
        let dialog = cx.weak_entity();
        Dialog::new(cx)
            .layer(1, true)
            .accessibility_label(title)
            .focus_handle(self.focus.clone())
            .close_on_escape(self.open)
            .close_on_backdrop_press(false)
            .on_ok(|_, _, _| false)
            .request_close(move |_, window, cx| {
                let _ = dialog.update(cx, |view, cx| view.close(window, cx));
            })
            .backdrop(dialog_backdrop(progress).on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|view, _, window, cx| {
                    cx.stop_propagation();
                    view.close(window, cx);
                }),
            ))
            .popup(dialog_popup(popup, progress, self.open))
            .into_any_element()
    }
}
