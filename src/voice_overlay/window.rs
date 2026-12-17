//! Hosts the official Discord widget on a separate native event loop.
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    platform::run_return::EventLoopExtRunReturn,
    window::{Window, WindowBuilder},
};
use tokio::sync::oneshot;
use wry::{NewWindowResponse, WebView, WebViewBuilder};

#[cfg(target_os = "linux")]
use tao::platform::unix::{EventLoopBuilderExtUnix, WindowBuilderExtUnix, WindowExtUnix};
#[cfg(windows)]
use tao::platform::windows::{EventLoopBuilderExtWindows, WindowBuilderExtWindows};
#[cfg(target_os = "linux")]
use wry::WebViewBuilderExtUnix;

enum Command {
    Set(Option<reqwest::Url>, oneshot::Sender<Result<(), String>>),
    Stop,
}

#[derive(Default)]
pub(crate) struct VoiceWindow {
    proxy: Option<EventLoopProxy<Command>>,
    pub(crate) visible: bool,
    pub(crate) busy: bool,
}

impl VoiceWindow {
    pub(crate) fn set(
        &mut self,
        url: Option<reqwest::Url>,
    ) -> Result<oneshot::Receiver<Result<(), String>>, String> {
        let (send, receive) = oneshot::channel();
        let command = Command::Set(url, send);
        if self.proxy.is_none() {
            let (ready, started) = std::sync::mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("streamkit-window".into())
                .spawn(move || {
                    let mut event_loop = EventLoopBuilder::with_user_event()
                        .with_any_thread(true)
                        .build();
                    if ready.send(event_loop.create_proxy()).is_err() {
                        return;
                    }
                    let mut overlay = None;
                    event_loop.run_return(move |event, target, control| {
                        *control = ControlFlow::Wait;
                        match event {
                            Event::UserEvent(Command::Set(url, reply)) => {
                                let result = url.map(|url| open(target, url)).transpose();
                                let _ = reply.send(result.map(|next| {
                                    drop(overlay.take());
                                    overlay = next;
                                }));
                            }
                            Event::UserEvent(Command::Stop) => {
                                drop(overlay.take());
                                *control = ControlFlow::Exit;
                            }
                            _ => {}
                        }
                    });
                })
                .map_err(|error| error.to_string())?;
            self.proxy = Some(started.recv().map_err(|error| error.to_string())?);
        }
        if let Some(proxy) = &self.proxy {
            proxy
                .send_event(command)
                .map_err(|error| error.to_string())?;
        }
        self.busy = true;
        Ok(receive)
    }
}

impl Drop for VoiceWindow {
    fn drop(&mut self) {
        if let Some(proxy) = &self.proxy {
            let _ = proxy.send_event(Command::Stop);
        }
    }
}

fn open(
    target: &EventLoopWindowTarget<Command>,
    url: reqwest::Url,
) -> Result<(WebView, Window), String> {
    let window = WindowBuilder::new()
        .with_title("Radianite Discord Voice Overlay")
        .with_inner_size(LogicalSize::new(360., 540.))
        .with_visible(false)
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_focused(false)
        .with_focusable(false)
        .with_skip_taskbar(true)
        .build(target)
        .map_err(|error| error.to_string())?;
    if let Some(monitor) = target.primary_monitor() {
        let origin = monitor.position();
        let offset = (24. * monitor.scale_factor()).round() as i32;
        window.set_outer_position(PhysicalPosition::new(origin.x + offset, origin.y + offset));
    }

    let allowed = url.clone();
    let builder = WebViewBuilder::new()
        .with_url(url.as_str())
        .with_transparent(true)
        .with_navigation_handler(move |destination| {
            reqwest::Url::parse(&destination).is_ok_and(|destination| destination == allowed)
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_initialization_script(
            "document.addEventListener('DOMContentLoaded', () => {
                const style = document.createElement('style');
                style.textContent = 'html, body { background: transparent !important; margin: 0; }';
                document.head.append(style);
            }, { once: true });",
        );
    #[cfg(target_os = "linux")]
    let webview = builder.build_gtk(window.default_vbox().ok_or("Missing overlay container")?);
    #[cfg(windows)]
    let webview = builder.build(&window);
    let webview = webview.map_err(|error| error.to_string())?;
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::WidgetExt;

        let widget = window.gtk_window();
        widget.realize();
        widget.input_shape_combine_region(Some(&gtk::cairo::Region::create()));
    }
    #[cfg(windows)]
    window
        .set_ignore_cursor_events(true)
        .map_err(|error| error.to_string())?;
    window.set_visible(true);
    Ok((webview, window))
}
