use gpui_kit::{Asset, Img, ObjectFit, RenderImage};

use super::*;
use crate::riot::state::RpcPreview;

pub(super) fn artwork_urls(preview: Option<&RpcPreview>) -> [Option<&String>; 2] {
    [
        preview.and_then(|preview| preview.large_image_url.as_ref()),
        preview.and_then(|preview| preview.small_image_url.as_ref()),
    ]
}

pub(super) fn card(
    preview: &RpcPreview,
    mark: &Arc<Image>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let [large, small] = artwork_urls(Some(preview)).map(|url| {
        url.and_then(|url| window.use_asset::<PreviewArtwork>(url, cx))
            .flatten()
    });
    let elapsed = preview.started_at.map(|started_at| {
        window.use_keyed_state(("discord-elapsed", started_at as u64), cx, |_, cx| {
            Elapsed::new(started_at, cx)
        })
    });
    let image = |art: Option<Arc<RenderImage>>, size: f32| -> Img {
        art.map_or_else(|| img(mark.clone()), img)
            .size(px(size))
            .object_fit(ObjectFit::Cover)
    };

    column()
        .gap(px(7.5))
        .p(px(11.25))
        .rounded(px(8.))
        .border_1()
        .border_color(rgba(0xffffff0d))
        .bg(rgb(0x232428))
        .child(
            note(text("discord.playing").to_uppercase())
                .text_color(rgb(0xb5bac1))
                .text_size(px(9.75))
                .line_height(px(14.))
                .font_weight(FontWeight::BOLD),
        )
        .child(
            div()
                .flex()
                .gap_3()
                .child(
                    div()
                        .relative()
                        .size(px(52.5))
                        .flex_shrink_0()
                        .child(
                            row()
                                .size_full()
                                .justify_center()
                                .rounded(px(8.))
                                .overflow_hidden()
                                .bg(rgb(0x1a1b1e))
                                .child(if large.is_some() {
                                    image(large, 52.5).rounded(px(8.))
                                } else {
                                    image(None, 37.5).rounded(px(6.))
                                }),
                        )
                        .child(
                            row()
                                .absolute()
                                .bottom(px(-3.75))
                                .right(px(-3.75))
                                .size(px(28.))
                                .justify_center()
                                .rounded_full()
                                .bg(rgb(0x232428))
                                .child(image(small, 22.5).rounded_full()),
                        ),
                )
                .child(
                    column()
                        .min_w_0()
                        .flex_1()
                        .text_size(px(10.5))
                        .line_height(px(15.))
                        .text_color(rgb(0xb5bac1))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(13.125))
                                .line_height(px(19.))
                                .text_color(rgb(0xffffff))
                                .truncate()
                                .child(preview.name.clone()),
                        )
                        .child(div().truncate().child(preview.details.clone()))
                        .child(div().truncate().child(preview.state.clone()))
                        .children(elapsed),
                ),
        )
}

struct Elapsed {
    started_at: i64,
    _tick: Task<()>,
}

impl Elapsed {
    fn new(started_at: i64, cx: &mut Context<Self>) -> Self {
        let executor = cx.background_executor().clone();
        let tick = cx.spawn(async move |view, cx| loop {
            let elapsed = chrono::Utc::now()
                .timestamp_millis()
                .saturating_sub(started_at);
            executor
                .timer(Duration::from_millis(1000 - elapsed.max(0) as u64 % 1000))
                .await;
            if view.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        });
        Self {
            started_at,
            _tick: tick,
        }
    }
}

impl Render for Elapsed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let elapsed = chrono::Utc::now()
            .timestamp_millis()
            .saturating_sub(self.started_at)
            .max(0) as u64
            / 1000;
        let (hours, minutes, seconds) = (elapsed / 3600, elapsed / 60 % 60, elapsed % 60);
        let time = if hours == 0 {
            format!("{minutes:02}:{seconds:02}")
        } else {
            format!("{hours:02}:{minutes:02}:{seconds:02}")
        };
        row()
            .mt(px(2.))
            .gap_1()
            .text_color(rgb(0x23a55a))
            .child(icon(IconName::Gamepad2).size(px(13.125)).flex_shrink_0())
            .child(mono(cx).text_size(px(12.)).line_height(px(17.)).child(time))
    }
}

pub(super) struct PreviewArtwork;

impl Asset for PreviewArtwork {
    type Source = String;
    type Output = Option<Arc<RenderImage>>;

    fn load(
        url: String,
        cx: &mut App,
    ) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        let desktop = cx.global::<Desktop>();
        let cache = desktop.state.content_cache();
        let download = desktop
            .runtime
            .spawn(async move { cache.cache_public_image(&url).await });
        async move {
            let path = download.await.ok()??;
            let mut pixels = image::open(path).ok()?.into_rgba8();
            for pixel in pixels.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
        }
    }
}
