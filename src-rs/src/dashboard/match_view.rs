use gpui_kit::{ObjectFit, SharedString};

use super::*;
use crate::{
    riot::state::{LiveSnapshot, MatchPhase},
    ui_text::lookup,
};

impl Dashboard {
    pub(super) fn match_panel(&self, cx: &App) -> Div {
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
        let map_art = art.and_then(|art| local_art(art.map_splash_url.as_deref()));
        let rank_art = art.and_then(|art| local_art(art.rank_icon_url.as_deref()));
        let agent_art = art.and_then(|art| local_art(art.agent_portrait_url.as_deref()));
        if snapshot.is_some_and(|snapshot| {
            matches!(
                snapshot.phase,
                MatchPhase::Pregame | MatchPhase::Ingame | MatchPhase::Range
            )
        }) {
            let map_size = (720. / facts.map.chars().count().max(1) as f32).clamp(34., 124.);
            return panel.child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(310.))
                    .overflow_hidden()
                    .bg(rgb(0x262321))
                    .text_color(rgb(0xf5ecd9))
                    .children(map_art.map(|image| {
                        image
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                    }))
                    .child(div().absolute().inset_0().bg(rgba(0x12100d52)))
                    .child(
                        div()
                            .absolute()
                            .top_2()
                            .left_0()
                            .right_0()
                            .text_center()
                            .text_size(px(map_size))
                            .line_height(px(map_size))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child(facts.map.to_uppercase()),
                    )
                    .children(agent_art.map(|image| {
                        image
                            .absolute()
                            .bottom(px(-124.))
                            .left(px(-224.))
                            .h(gpui_kit::relative(1.92))
                            .w(gpui_kit::relative(1.32))
                            .object_fit(ObjectFit::Contain)
                    }))
                    .child(
                        div()
                            .absolute()
                            .right_0()
                            .top_3()
                            .bg(rgb(PRIMARY))
                            .px_3()
                            .py_1()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffffff))
                            .child(text("match.live")),
                    )
                    .child(
                        column()
                            .absolute()
                            .bottom_0()
                            .right_0()
                            .w(gpui_kit::relative(0.52))
                            .items_center()
                            .child(
                                div()
                                    .mx_4()
                                    .mb_2()
                                    .pb_1()
                                    .truncate()
                                    .border_b_1()
                                    .border_color(rgb(PRIMARY))
                                    .font_weight(FontWeight::BOLD)
                                    .child(
                                        format!("{} × {}", facts.player, facts.agent)
                                            .to_uppercase(),
                                    ),
                            )
                            .child(
                                column()
                                    .items_center()
                                    .w_full()
                                    .px_3()
                                    .py_3()
                                    .gap_2()
                                    .bg(rgb(0xf5ecd9))
                                    .text_color(rgb(0x252321))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::EXTRA_BOLD)
                                            .text_size(px(54.))
                                            .line_height(px(58.))
                                            .child(facts.score),
                                    )
                                    .child(
                                        row()
                                            .gap_2()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .children(rank_art.map(|image| image.size(px(18.))))
                                            .child(facts.rank)
                                            .child(format!("{} RR", facts.rr))
                                            .child(facts.region),
                                    ),
                            ),
                    )
                    .child(
                        row()
                            .absolute()
                            .bottom_3()
                            .left_3()
                            .w(gpui_kit::relative(0.45))
                            .gap_2()
                            .text_xs()
                            .child(facts.queue)
                            .child(facts.party)
                            .child(facts.phase),
                    ),
            );
        }

        let (title, description) = match snapshot.map(|snapshot| &snapshot.phase) {
            None => ("match.waitingTitle", "match.waitingDescription"),
            Some(MatchPhase::Matchmaking) => ("match.findingTitle", "match.findingDescription"),
            Some(MatchPhase::Menus) => ("match.menusTitle", "match.menusDescription"),
            Some(_) => ("match.serviceTitle", "match.serviceDescription"),
        };
        panel
            .child(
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
            )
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
