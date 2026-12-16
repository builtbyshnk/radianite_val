use gpui_kit::{canvas, point, size, Asset, ObjectFit, PathBuilder, RenderImage, SharedString};

use super::*;
use crate::{
    riot::state::{LiveSnapshot, MatchPhase},
    ui_text::lookup,
};

impl Dashboard {
    pub(super) fn match_panel(&self, cx: &App) -> AnyElement {
        let snapshot = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.live_snapshot.as_ref());
        let facts = MatchFacts::new(snapshot, self.presentation.as_ref());
        let panel = column()
            .flex_1()
            .min_w_0()
            .rounded(px(8.))
            .border_1()
            .border_color(rgba(BORDER))
            .bg(rgb(CARD))
            .overflow_hidden();
        let art = self.presentation.as_ref();
        let rank_art = art.and_then(|art| local_art(art.rank_icon_url.as_deref()));
        let agent_art = art.and_then(|art| local_art(art.agent_portrait_url.as_deref()));
        if snapshot.is_some_and(|snapshot| {
            matches!(
                snapshot.phase,
                MatchPhase::Pregame | MatchPhase::Ingame | MatchPhase::Range
            )
        }) {
            let map_path = art
                .and_then(|art| art.map_splash_url.as_deref())
                .filter(|path| !path.starts_with("https://"))
                .map(PathBuf::from);
            return fade_in(
                panel.child(
                    canvas(
                        move |bounds, window, cx| {
                            let map_art = map_path
                                .as_ref()
                                .and_then(|path| window.use_asset::<CoverMap>(path, cx))
                                .flatten()
                                .map(img);
                            let mut cover =
                                live_cover(facts, map_art, agent_art, rank_art, bounds.size)
                                    .into_any_element();
                            cover.prepaint_as_root(
                                bounds.origin,
                                size(bounds.size.width.into(), bounds.size.height.into()),
                                window,
                                cx,
                            );
                            cover
                        },
                        |_, mut cover, window, cx| cover.paint(window, cx),
                    )
                    .w_full()
                    .flex_grow(1.)
                    .aspect_ratio(16. / 9.)
                    .overflow_hidden(),
                ),
                "live-match-cover",
                cx,
            );
        }

        let (title, description) = match snapshot.map(|snapshot| &snapshot.phase) {
            None => ("match.waitingTitle", "match.waitingDescription"),
            Some(MatchPhase::Matchmaking) => ("match.findingTitle", "match.findingDescription"),
            Some(MatchPhase::Menus) => ("match.menusTitle", "match.menusDescription"),
            Some(_) => ("match.serviceTitle", "match.serviceDescription"),
        };
        panel
            .child(fade_in(
                column()
                    .min_h(px(172.))
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap_3()
                    .child(img(self.mark.clone()).size(px(37.5)).rounded(px(8.)))
                    .child(
                        column()
                            .items_center()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(text(title)))
                            .child(note(text(description)).text_sm().line_height(px(18.75))),
                    ),
                title,
                cx,
            ))
            .child(fact_row(
                [
                    ("match.player", facts.player, IconName::User),
                    ("match.queue", facts.queue, IconName::Gamepad2),
                    ("match.party", facts.party, IconName::Users),
                    ("match.score", facts.score, IconName::Trophy),
                    ("match.agent", facts.agent, IconName::Contact),
                    ("match.map", facts.map, IconName::Map),
                ],
                cx,
            ))
            .child(fact_row(
                [
                    ("match.phase", facts.phase, IconName::Hourglass),
                    ("match.rank", facts.rank, IconName::Medal),
                    ("match.rr", facts.rr, IconName::ChartNoAxesColumn),
                    ("match.region", facts.region, IconName::Globe),
                ],
                cx,
            ))
            .into_any_element()
    }
}

fn live_cover(
    facts: MatchFacts,
    map_art: Option<gpui_kit::Img>,
    agent_art: Option<gpui_kit::Img>,
    rank_art: Option<gpui_kit::Img>,
    bounds: gpui_kit::Size<gpui_kit::Pixels>,
) -> Div {
    const PAPER: u32 = 0xf5ecd9;
    const INK: u32 = 0x252321;
    const CORNER_RADIUS: f32 = 7.;
    const DISPLAY_FONT: &str = "Lexend ExtraBold";
    let unit = bounds.width / 100.;
    // Keep the portrait anchored on the left when the sidebar stretches a narrow card.
    let portrait_height = bounds.width * (9. / 16.);
    let narrow = bounds.width <= px(480.);
    let map = facts.map.to_uppercase();
    let wide_map = facts
        .map
        .chars()
        .any(|ch| !(' '..='\u{024f}').contains(&ch));
    let map_size = unit
        * ((if wide_map { 84. } else { 123. }) / facts.map.chars().count().max(1) as f32)
            .min(if narrow { 19. } else { 24. });
    let byline_size = unit
        * (58. / (facts.player.chars().count() + facts.agent.chars().count() + 3) as f32).min(4.8);
    let score_size =
        unit * (50. / facts.score.chars().filter(|ch| *ch != ' ').count().max(1) as f32).min(12.);
    let badge_size = (unit * 1.7).clamp(px(9.), px(14.));
    let facts_size = (unit * 1.3).clamp(px(9.), px(12.));
    let context_size = (unit * 1.35).clamp(px(9.), px(11.));
    let icon_size = unit * 2.3;
    let rank_icon = rank_art
        .map(|image| image.size(icon_size).flex_shrink_0().into_any_element())
        .unwrap_or_else(|| icon(IconName::Medal).size(icon_size).into_any_element());

    div()
        .relative()
        .w(bounds.width)
        .h(bounds.height)
        .overflow_hidden()
        .bg(rgb(0x262321))
        .text_color(rgb(PAPER))
        .children(map_art.map(|image| {
            image
                .absolute()
                .inset_0()
                .size_full()
                .rounded(px(CORNER_RADIUS))
                .object_fit(ObjectFit::Cover)
        }))
        .child(
            div()
                .absolute()
                .top(bounds.height * 0.025)
                .left(unit * 3.5)
                .right(unit * 3.5)
                .text_center()
                .whitespace_nowrap()
                .font_family(DISPLAY_FONT)
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_size(map_size)
                .line_height(map_size * 0.9)
                .child(map),
        )
        .children(agent_art.map(|image| {
            image
                .absolute()
                .top(portrait_height * -0.21)
                .left(unit * -46.)
                .h(portrait_height * 2.4)
        }))
        .child(
            row()
                .absolute()
                .right_0()
                .top(bounds.height * 0.023)
                .max_w(unit * 48.)
                .gap(unit * 0.8)
                .px(unit * 1.8)
                .py(unit * 0.6)
                .bg(rgb(PRIMARY))
                .text_size(badge_size)
                .line_height(badge_size * 1.3)
                .font_family(DISPLAY_FONT)
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(0xffffff))
                .child(
                    div()
                        .size(badge_size * 0.7)
                        .rounded_full()
                        .bg(rgb(0xffffff)),
                )
                .child(text("match.live")),
        )
        .child(
            column()
                .absolute()
                .bottom_0()
                .right_0()
                .w(unit * if narrow { 54. } else { 50. })
                .font_family(DISPLAY_FONT)
                .font_weight(FontWeight::EXTRA_BOLD)
                .child(
                    row()
                        .mx(unit * 3.)
                        .mb(unit * 1.8)
                        .pb(unit * 1.2)
                        .justify_center()
                        .gap(unit * 1.4)
                        .border_b(px(2.))
                        .border_color(rgb(PRIMARY))
                        .text_size(byline_size)
                        .line_height(byline_size * 1.3)
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(facts.player.to_uppercase()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(byline_size * 0.85)
                                .text_color(rgb(PRIMARY))
                                .child("×"),
                        )
                        .child(div().min_w_0().truncate().child(facts.agent.to_uppercase())),
                )
                .child(
                    column()
                        .relative()
                        .pt(unit * 0.6)
                        .pb(unit)
                        .px(unit * 3.)
                        .text_color(rgb(INK))
                        .child(
                            canvas(
                                |_, _, _| (),
                                |bounds, _, window, _| {
                                    let mut shape = PathBuilder::fill();
                                    shape.move_to(
                                        bounds.origin + point(bounds.size.width * 0.15, px(0.)),
                                    );
                                    shape.line_to(bounds.top_right());
                                    let corner = bounds.bottom_right();
                                    shape.line_to(corner - point(px(0.), px(CORNER_RADIUS)));
                                    shape.curve_to(
                                        corner - point(px(CORNER_RADIUS), px(0.)),
                                        corner,
                                    );
                                    shape.line_to(bounds.bottom_left());
                                    shape.close();
                                    if let Ok(path) = shape.build() {
                                        window.paint_path(path, rgb(PAPER));
                                    }
                                },
                            )
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .right_0()
                            .left(unit * -6.),
                        )
                        .child(
                            row()
                                .h(unit * 10.)
                                .justify_center()
                                .whitespace_nowrap()
                                .text_size(score_size)
                                .line_height(score_size * 1.15)
                                .child(facts.score),
                        )
                        .child(
                            row()
                                .mt(unit * 0.8)
                                .pt(unit * 0.8)
                                .border_t_1()
                                .border_color(rgba(0x252321a6))
                                .justify_center()
                                .gap(unit)
                                .when(narrow, |facts| facts.flex_wrap())
                                .text_size(facts_size)
                                .line_height(facts_size * 1.4)
                                .child(
                                    row()
                                        .min_w_0()
                                        .gap(unit * 0.6)
                                        .child(rank_icon)
                                        .child(div().truncate().child(facts.rank.to_uppercase())),
                                )
                                .child(
                                    div()
                                        .pl(unit)
                                        .border_l_1()
                                        .border_color(rgba(0x25232173))
                                        .whitespace_nowrap()
                                        .child(format!("{} RR", facts.rr)),
                                )
                                .child(
                                    row()
                                        .justify_center()
                                        .when(narrow, |region| region.w_full())
                                        .when(!narrow, |region| {
                                            region
                                                .pl(unit)
                                                .border_l_1()
                                                .border_color(rgba(0x25232173))
                                        })
                                        .min_w_0()
                                        .gap(unit * 0.6)
                                        .child(
                                            icon(IconName::Globe).size(icon_size).flex_shrink_0(),
                                        )
                                        .child(div().truncate().child(facts.region.to_uppercase())),
                                ),
                        ),
                ),
        )
        .child(
            row()
                .absolute()
                .bottom(unit * 1.6)
                .left(unit * 2.5)
                .max_w(unit * 39.)
                .flex_wrap()
                .gap_x(unit)
                .gap_y(unit * 0.2)
                .text_size(context_size)
                .line_height(context_size * 1.5)
                .child(div().min_w_0().truncate().child(facts.queue))
                .child(
                    div()
                        .pl(unit)
                        .border_l_1()
                        .border_color(rgba(0xf5ecd973))
                        .whitespace_nowrap()
                        .child(format!("{} {}", text("match.party"), facts.party)),
                )
                .child(
                    div()
                        .when(narrow, |phase| phase.w_full())
                        .when(!narrow, |phase| {
                            phase.pl(unit).border_l_1().border_color(rgba(0xf5ecd973))
                        })
                        .child(facts.phase),
                ),
        )
}

pub(super) struct CoverMap;

impl Asset for CoverMap {
    type Source = PathBuf;
    type Output = Option<Arc<RenderImage>>;

    #[allow(
        clippy::manual_async_fn,
        reason = "App must stay out of the Send future"
    )]
    fn load(
        path: PathBuf,
        _: &mut App,
    ) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        async move {
            let mut image = image::ImageReader::open(path)
                .ok()?
                .with_guessed_format()
                .ok()?
                .decode()
                .ok()?
                .into_rgba8();
            for pixel in image.pixels_mut() {
                let [r, g, b, a] = pixel.0;
                let (r, g, b) = (f32::from(r), f32::from(g), f32::from(b));
                // The Tauri cover used sepia(0.25) saturate(0.9) brightness(1.05).
                let r_sepia = (0.84825 * r + 0.19225 * g + 0.04725 * b).min(255.);
                let g_sepia = (0.08725 * r + 0.9215 * g + 0.042 * b).min(255.);
                let b_sepia = (0.068 * r + 0.1335 * g + 0.78275 * b).min(255.);
                let luma = 0.213 * r_sepia + 0.715 * g_sepia + 0.072 * b_sepia;
                let adjust = |channel: f32| ((0.9 * channel + 0.1 * luma) * 1.05_f32).round() as u8;
                pixel.0 = [adjust(b_sepia), adjust(g_sepia), adjust(r_sepia), a];
            }
            Some(Arc::new(RenderImage::new([image::Frame::new(image)])))
        }
    }
}

fn fact_row<const N: usize>(facts: [(&str, SharedString, IconName); N], _: &App) -> Div {
    row()
        .border_t_1()
        .border_color(rgba(BORDER))
        .gap_2()
        .px_4()
        .py_3()
        .children(facts.into_iter().map(|(label, value, name)| {
            row()
                .flex_1()
                .min_w_0()
                .gap(px(9.375))
                .child(
                    row()
                        .size(px(18.75))
                        .flex_shrink_0()
                        .justify_center()
                        .child(icon(name).text_color(rgb(MUTED))),
                )
                .child(
                    column()
                        .min_w_0()
                        .flex_1()
                        .child(note(text(label)).line_height(px(15.)).truncate())
                        .child(
                            div()
                                .text_sm()
                                .line_height(px(18.75))
                                .font_weight(FontWeight::MEDIUM)
                                .when(label == "match.phase", |value| {
                                    value.text_color(rgb(PRIMARY))
                                })
                                .truncate()
                                .child(value),
                        ),
                )
        }))
}

struct MatchFacts {
    player: SharedString,
    queue: SharedString,
    party: SharedString,
    score: SharedString,
    agent: SharedString,
    map: SharedString,
    phase: SharedString,
    rank: SharedString,
    rr: SharedString,
    region: SharedString,
}

impl MatchFacts {
    fn new(snapshot: Option<&LiveSnapshot>, art: Option<&ValorantPresentation>) -> Self {
        fn field(value: Option<&String>) -> SharedString {
            value.map_or_else(|| text("common.notAvailable"), |value| value.clone().into())
        }
        fn translated(prefix: &str, value: Option<&String>) -> SharedString {
            value.map_or_else(
                || field(None),
                |value| {
                    lookup(&format!("{prefix}.{value}")).unwrap_or_else(|| value.clone().into())
                },
            )
        }
        let rank = snapshot.and_then(|value| value.rank.as_ref());
        Self {
            player: field(snapshot.and_then(|value| value.player.game_name.as_ref())),
            queue: translated(
                "match.queueLabel",
                snapshot.and_then(|value| value.queue_key.as_ref().or(value.queue_id.as_ref())),
            ),
            party: snapshot
                .and_then(|value| {
                    value.party.size.map(|size| {
                        format!("{size} / {}", value.party.max_size.unwrap_or(size)).into()
                    })
                })
                .unwrap_or_else(|| field(None)),
            score: snapshot
                .and_then(|value| {
                    value
                        .score
                        .as_ref()
                        .map(|score| format!("{} – {}", score.ally, score.enemy).into())
                })
                .unwrap_or_else(|| field(None)),
            agent: field(
                art.and_then(|value| value.agent_name.as_ref())
                    .or_else(|| snapshot.and_then(|value| value.agent_name.as_ref())),
            ),
            map: field(
                art.and_then(|value| value.map_name.as_ref())
                    .or_else(|| snapshot.and_then(|value| value.map_name.as_ref())),
            ),
            phase: snapshot.map_or_else(
                || field(None),
                |value| {
                    text(match value.phase {
                        MatchPhase::Menus => "match.phaseLabel.menus",
                        MatchPhase::Matchmaking => "match.phaseLabel.matchmaking",
                        MatchPhase::Pregame => "match.phaseLabel.pregame",
                        MatchPhase::Ingame => "match.phaseLabel.ingame",
                        MatchPhase::Replay => "match.phaseLabel.replay",
                        MatchPhase::Range => "match.phaseLabel.range",
                        MatchPhase::Unknown => "match.phaseLabel.unknown",
                    })
                },
            ),
            rank: art
                .and_then(|value| value.rank_name.as_ref())
                .or_else(|| rank.and_then(|value| value.tier_name.as_ref()))
                .map_or_else(|| text("match.unranked"), |name| name.clone().into()),
            rr: rank
                .and_then(|value| value.ranked_rating)
                .map_or_else(|| field(None), |rr| rr.to_string().into()),
            region: translated(
                "match.regionLabel",
                snapshot.and_then(|value| value.region.as_ref()),
            ),
        }
    }
}
