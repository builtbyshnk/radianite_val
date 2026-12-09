//! StreamKit overlay settings and VALORANT player matching.
pub(crate) mod streamkit;

use crate::app_state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::json;
use serde_json::Value;
use std::collections::BTreeMap;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, State, WebviewWindow};
use tauri_plugin_store::StoreExt;
#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ScreenPosition {
    TopLeft,
    TopRight,
    #[default]
    LeftCenter,
    RightCenter,
    BottomLeft,
    BottomRight,
}

impl ScreenPosition {
    fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::LeftCenter => "left-center",
            Self::RightCenter => "right-center",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
        }
    }
}

fn screen_bounds(
    position: ScreenPosition,
    origin: (f64, f64),
    screen: (f64, f64),
) -> (LogicalPosition<f64>, LogicalSize<f64>) {
    let width = 360.0_f64.min((screen.0 - 32.0).max(1.0));
    let height = 600.0_f64.min((screen.1 - 32.0).max(1.0));
    let x = match position {
        ScreenPosition::TopRight | ScreenPosition::RightCenter | ScreenPosition::BottomRight => {
            screen.0 - width - 16.0
        }
        _ => 16.0,
    };
    let y = match position {
        ScreenPosition::LeftCenter | ScreenPosition::RightCenter => (screen.1 - height) / 2.0,
        ScreenPosition::BottomLeft | ScreenPosition::BottomRight => screen.1 - height - 16.0,
        _ => 16.0,
    };
    (
        LogicalPosition::new(origin.0 + x, origin.1 + y),
        LogicalSize::new(width, height),
    )
}

fn saved_screen_position(app: &AppHandle) -> Result<ScreenPosition, String> {
    let store = app
        .store("voice-mappings.json")
        .map_err(|_| "Could not open voice settings")?;
    Ok(store
        .get("screenPosition")
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

fn position_screen_window(window: &WebviewWindow, position: ScreenPosition) -> Result<(), String> {
    let monitor = window
        .primary_monitor()
        .map_err(|_| "Could not read monitor")?
        .ok_or("No monitor available")?;
    let scale = monitor.scale_factor();
    let origin = monitor.position().to_logical::<f64>(scale);
    let size = monitor.size().to_logical::<f64>(scale);
    let (origin, size) = screen_bounds(position, (origin.x, origin.y), (size.width, size.height));
    window
        .set_size(size)
        .map_err(|_| "Could not resize the voice overlay")?;
    window
        .set_position(origin)
        .map_err(|_| "Could not position the voice overlay")?;
    Ok(())
}

#[tauri::command]
pub fn voice_get_screen_position(app: AppHandle) -> Result<ScreenPosition, String> {
    saved_screen_position(&app)
}

#[tauri::command]
pub async fn voice_set_screen_position(
    app: AppHandle,
    state: State<'_, AppState>,
    position: ScreenPosition,
) -> Result<(), String> {
    let _guard = state.lock_settings().await;
    if let Some(window) = app.get_webview_window(streamkit::WINDOW_LABEL) {
        streamkit::position_window(&window, position)?;
    }
    let store = app
        .store("voice-mappings.json")
        .map_err(|_| "Could not open voice settings")?;
    store.set("screenPosition", json!(position));
    store
        .save()
        .map_err(|_| "Could not save overlay position".into())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Teammate {
    pub id: String,
    pub name: Option<String>,
    pub agent_id: Option<String>,
    pub is_self: bool,
}

pub fn extract_teammates(value: &Value, self_id: &str) -> Vec<Teammate> {
    let pregame = value.pointer("/AllyTeam/Players").and_then(Value::as_array);
    let Some(players) = pregame.or_else(|| value["Players"].as_array()) else {
        return Vec::new();
    };
    let team = players
        .iter()
        .find(|p| p["Subject"] == self_id)
        .and_then(|p| p["TeamID"].as_str());
    players
        .iter()
        .filter(|p| {
            pregame.is_some() || p["Subject"] == self_id || team.is_some_and(|t| p["TeamID"] == t)
        })
        .filter_map(|p| {
            Some(Teammate {
                id: p["Subject"].as_str()?.to_string(),
                name: None,
                agent_id: p["CharacterID"]
                    .as_str()
                    .filter(|id| valid_agent_id(id))
                    .map(str::to_string),
                is_self: p["Subject"] == self_id,
            })
        })
        .collect()
}

fn valid_agent_id(id: &str) -> bool {
    id.len() == 36
        && id != "00000000-0000-0000-0000-000000000000"
        && id.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

#[derive(Clone, Serialize)]
struct VoiceUser {
    id: String,
    name: String,
    speaking: bool,
}

#[derive(Clone, Default)]
pub struct VoiceOverlay {
    streamkit: streamkit::StreamKit,
}

fn match_player<'a>(
    user: &VoiceUser,
    self_id: &str,
    players: &'a [Teammate],
    mappings: &BTreeMap<String, String>,
) -> Option<&'a Teammate> {
    if user.id == self_id {
        return players.iter().find(|p| p.is_self);
    }
    if let Some(id) = mappings.get(&user.id) {
        return players.iter().find(|p| &p.id == id);
    }
    let mut matches = players.iter().filter(|p| !p.is_self).filter(|p| {
        p.name.as_deref().is_some_and(|name| {
            let short = name.split('#').next().unwrap_or(name);
            [name, short]
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&user.name))
        })
    });
    let first = matches.next();
    if matches.next().is_some() {
        None
    } else {
        first
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn screen_positions_anchor_to_monitor_edges_and_center() {
        use super::{screen_bounds, ScreenPosition::*};
        for (position, x, y) in [
            (TopLeft, 16.0, 16.0),
            (TopRight, 1544.0, 16.0),
            (LeftCenter, 16.0, 240.0),
            (RightCenter, 1544.0, 240.0),
            (BottomLeft, 16.0, 464.0),
            (BottomRight, 1544.0, 464.0),
        ] {
            let (origin, size) = screen_bounds(position, (-1920.0, 100.0), (1920.0, 1080.0));
            assert_eq!((origin.x, origin.y), (x - 1920.0, y + 100.0));
            assert_eq!((size.width, size.height), (360.0, 600.0));
        }
        let (origin, size) = screen_bounds(BottomRight, (0.0, 0.0), (320.0, 480.0));
        assert_eq!((origin.x, origin.y), (16.0, 16.0));
        assert_eq!((size.width, size.height), (288.0, 448.0));
    }

    #[test]
    fn saved_screen_positions_round_trip_and_reject_unknown_values() {
        use super::ScreenPosition;
        for value in [
            "top-left",
            "top-right",
            "left-center",
            "right-center",
            "bottom-left",
            "bottom-right",
        ] {
            let position: ScreenPosition = serde_json::from_value(json!(value)).unwrap();
            assert_eq!(serde_json::to_value(position).unwrap(), json!(value));
            assert_eq!(position.as_str(), value);
        }
        assert!(serde_json::from_value::<ScreenPosition>(json!("outside-screen")).is_err());
        assert_eq!(ScreenPosition::default(), ScreenPosition::LeftCenter);
    }

    use super::*;

    const AGENT: &str = "add6443a-41bd-e414-f6ad-e58d267f4e95";

    #[test]
    fn teammates_exclude_enemies_and_unselected_agents() {
        let data = json!({"Players": [
            {"Subject": "self", "TeamID": "Blue", "CharacterID": AGENT},
            {"Subject": "friend", "TeamID": "Blue", "CharacterID": "00000000-0000-0000-0000-000000000000"},
            {"Subject": "enemy", "TeamID": "Red", "CharacterID": AGENT}
        ]});
        let players = extract_teammates(&data, "self");
        assert_eq!(players.len(), 2);
        assert!(players[0].is_self);
        assert!(players[1].agent_id.is_none());
        assert!(extract_teammates(&data, "missing").is_empty());
        assert_eq!(
            extract_teammates(&json!({"AllyTeam": {"Players": data["Players"]}}), "self").len(),
            3
        );
    }

    #[test]
    fn matching_uses_stable_ids_and_rejects_ambiguous_or_partial_names() {
        let user = VoiceUser {
            id: "123".into(),
            name: "Alex".into(),
            speaking: false,
        };
        let mut players = vec![Teammate {
            id: "one".into(),
            name: Some("Alex#111".into()),
            agent_id: Some(AGENT.into()),
            is_self: false,
        }];
        let mut mappings = BTreeMap::new();
        assert_eq!(
            match_player(&user, "999", &players, &mappings).unwrap().id,
            "one"
        );
        players.push(Teammate {
            id: "two".into(),
            name: Some("Alex#222".into()),
            agent_id: None,
            is_self: false,
        });
        assert!(match_player(&user, "999", &players, &mappings).is_none());
        mappings.insert("123".into(), "two".into());
        assert_eq!(
            match_player(&user, "999", &players, &mappings).unwrap().id,
            "two"
        );
        mappings.insert("123".into(), "absent".into());
        assert!(match_player(&user, "999", &players, &mappings).is_none());
        players[0].is_self = true;
        assert_eq!(
            match_player(&user, "123", &players, &mappings).unwrap().id,
            "one"
        );
        mappings.clear();
        players[1].name = Some("Alexander#222".into());
        assert!(match_player(&user, "999", &players, &mappings).is_none());
    }
}

#[tauri::command]
pub async fn voice_set_mapping(
    app: AppHandle,
    state: State<'_, AppState>,
    discord_id: String,
    player_id: Option<String>,
) -> Result<(), String> {
    let _guard = state.lock_settings().await;
    if discord_id.is_empty() || !discord_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Invalid Discord user".into());
    }
    let store = app
        .store("voice-mappings.json")
        .map_err(|_| "Could not open voice mappings")?;
    let mut mappings: BTreeMap<String, String> = store
        .get("mappings")
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    if let Some(id) = player_id {
        if !state
            .live_snapshot()
            .await
            .is_some_and(|s| s.teammates.iter().any(|p| p.id == id))
        {
            return Err("That player is no longer in the current match".into());
        }
        mappings.insert(discord_id, id);
    } else {
        mappings.remove(&discord_id);
    }
    store.set("mappings", json!(mappings));
    store
        .save()
        .map_err(|_| "Could not save voice mappings".into())
}
