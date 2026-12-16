#[cfg(any(windows, target_os = "linux"))]
pub(crate) mod window;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub fn parse_streamkit_url(input: &str) -> Option<reqwest::Url> {
    let input = input.trim();
    if input.len() > 2048 {
        return None;
    }
    let mut url = reqwest::Url::parse(input).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("streamkit.discord.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let segments: Vec<_> = url.path_segments()?.collect();
    let ["overlay", "voice", guild, channel] = segments.as_slice() else {
        return None;
    };
    if ![guild, channel]
        .into_iter()
        .all(|id| !id.is_empty() && id.len() <= 20 && id.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    url.set_fragment(None);
    Some(url)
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_only_official_streamkit_voice_links() {
        let link = "https://streamkit.discord.com/overlay/voice/123/456";
        let url = parse_streamkit_url(&format!("  {link}?hide_names=true#preview  ")).unwrap();
        assert_eq!(url.as_str(), format!("{link}?hide_names=true"));
        for invalid in [
            "",
            "https://discord.gg/channel",
            "https://streamkit.discord.com.example/overlay/voice/123/456",
            "https://streamkit.discord.com/overlay/chat/123/456",
            "https://streamkit.discord.com/overlay/voice/123/channel",
        ] {
            assert!(parse_streamkit_url(invalid).is_none());
        }
    }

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
}
