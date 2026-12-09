//! The official StreamKit page handles Discord authorization and speaking state.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use tauri::{
    webview::NewWindowResponse, window::Color, AppHandle, Manager, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_store::StoreExt;
use tokio::{
    sync::{oneshot, RwLock},
    time::{sleep, timeout},
};

use super::{
    match_player, position_screen_window, saved_screen_position, valid_agent_id, ScreenPosition,
    Teammate, VoiceUser,
};
use crate::{app_state::AppState, riot::state::MatchPhase};

pub(crate) const WINDOW_LABEL: &str = "streamkit-voice-screen";
pub(crate) const SETUP_LABEL: &str = "streamkit-setup";
const SETUP_URL: &str = "https://streamkit.discord.com/overlay";
const START_SETUP: &str = include_str!("streamkit-setup.js");
const STORE: &str = "voice-mappings.json";
const URL_KEY: &str = "streamKitUrl";
const CHANNEL_KEY: &str = "streamKitChannel";
const SETUP_CONFIRM_PREFIX: &str = "Radianite StreamKit selection: ";
const MAX_PORTRAIT_BYTES: usize = 512 * 1024;
const WIDGET_SCRIPT: &str = include_str!("streamkit.js");

#[derive(Clone, Default)]
pub(super) struct StreamKit {
    participants: Arc<RwLock<Vec<VoiceUser>>>,
    task: Arc<tokio::sync::Mutex<Option<tauri::async_runtime::JoinHandle<()>>>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StreamKitView {
    url: Option<String>,
    channel: Option<ChannelSelection>,
    visible: bool,
    participants: Vec<VoiceUser>,
    teammates: Vec<Teammate>,
    mappings: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
struct ChannelSelection {
    url: String,
    server: String,
    channel: String,
}

#[derive(Deserialize)]
struct WidgetParticipant {
    id: String,
    name: String,
    speaking: bool,
    owner: bool,
}

#[derive(Deserialize)]
struct WidgetSnapshot {
    participants: Vec<WidgetParticipant>,
    styled: bool,
}

fn discord_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 20 && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_voice_url(url: &Url) -> bool {
    if url.scheme() != "https"
        || url.host_str() != Some("streamkit.discord.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    let parts: Vec<_> = url.path().split('/').collect();
    matches!(parts.as_slice(), ["", "overlay", "voice", guild, channel]
        if discord_id(guild) && discord_id(channel))
}

fn parse_voice_url(input: &str) -> Result<Url, String> {
    let input = input.trim();
    if input.len() <= 2048 {
        if let Ok(mut url) = Url::parse(input) {
            if is_voice_url(&url) {
                url.set_fragment(None);
                // Radianite needs the whole roster, including quiet users and their names.
                let options: Vec<_> = url
                    .query_pairs()
                    .into_owned()
                    .filter(|(key, _)| key != "hide_names" && key != "limit_speaking")
                    .collect();
                url.set_query(None);
                if !options.is_empty() {
                    url.query_pairs_mut().extend_pairs(options);
                }
                return Ok(url);
            }
        }
    }
    Err("Paste an official Discord StreamKit voice widget link.".into())
}

pub(super) fn position_window(
    window: &WebviewWindow,
    position: ScreenPosition,
) -> Result<(), String> {
    position_screen_window(window, position)?;
    window
        .eval(format!(
            "document.documentElement.dataset.radianitePosition = {:?};",
            position.as_str()
        ))
        .map_err(|_| "Could not align StreamKit".into())
}

fn saved_mappings(app: &AppHandle) -> Result<BTreeMap<String, String>, String> {
    Ok(app
        .store(STORE)
        .map_err(|_| "Could not open voice settings")?
        .get("mappings")
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

#[tauri::command]
pub(crate) async fn streamkit_open_setup(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let _guard = state.lock_settings().await;
    if let Some(window) = app.get_webview_window(SETUP_LABEL) {
        return window
            .set_focus()
            .map_err(|_| "Could not focus StreamKit setup".into());
    }
    let url = Url::parse(SETUP_URL).expect("valid StreamKit setup URL");
    let allowed_url = url.clone();
    WebviewWindowBuilder::new(&app, SETUP_LABEL, WebviewUrl::External(url))
        .on_navigation(move |url| url == &allowed_url)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .initialization_script(START_SETUP)
        .on_document_title_changed(|window, title| {
            let Some(data) = title.strip_prefix(SETUP_CONFIRM_PREFIX) else {
                return;
            };
            if data.len() > 4096 || !window.url().is_ok_and(|url| url.as_str() == SETUP_URL) {
                return;
            }
            let Ok(selection) = serde_json::from_str::<ChannelSelection>(data) else {
                return;
            };
            tauri::async_runtime::spawn(async move {
                let app = window.app_handle();
                let state = app.state::<AppState>();
                match show_overlay(app, &state, &selection.url, Some(&selection)).await {
                    Ok(_) => {
                        let _ = window.close();
                    }
                    Err(error) => {
                        if let Ok(error) = serde_json::to_string(&error) {
                            let _ = window
                                .eval(format!("window.radianiteStreamKitSetupError?.({error});"));
                        }
                    }
                }
            });
        })
        .title("Discord StreamKit Setup")
        .inner_size(1000.0, 760.0)
        .build()
        .map_err(|_| "Could not open StreamKit setup".to_string())?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn streamkit_get_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StreamKitView, String> {
    let store = app
        .store(STORE)
        .map_err(|_| "Could not open voice settings")?;
    let url = store
        .get(URL_KEY)
        .and_then(|value| value.as_str().map(str::to_string));
    let channel = store
        .get(CHANNEL_KEY)
        .and_then(|value| serde_json::from_value::<ChannelSelection>(value).ok())
        .filter(|selection| Some(&selection.url) == url.as_ref());
    Ok(StreamKitView {
        url,
        channel,
        visible: app
            .get_webview_window(WINDOW_LABEL)
            .is_some_and(|window| window.is_visible().unwrap_or(false)),
        participants: state.voice.streamkit.participants.read().await.clone(),
        teammates: state
            .live_snapshot()
            .await
            .filter(|snapshot| snapshot.is_valid)
            .map(|snapshot| snapshot.teammates)
            .unwrap_or_default(),
        mappings: saved_mappings(&app)?,
    })
}

#[tauri::command]
pub(crate) async fn streamkit_show(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
) -> Result<String, String> {
    show_overlay(&app, &state, &url, None).await
}

async fn show_overlay(
    app: &AppHandle,
    state: &AppState,
    url: &str,
    selection: Option<&ChannelSelection>,
) -> Result<String, String> {
    let url = parse_voice_url(url)?;
    let _guard = state.lock_settings().await;
    let kit = &state.voice.streamkit;
    let mut task = kit.task.lock().await;
    let store = app
        .store(STORE)
        .map_err(|_| "Could not open voice settings")?;
    let position = saved_screen_position(app)?;
    let client = Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Could not initialize the portrait downloader")?;

    let window = if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        window
            .navigate(url.clone())
            .map_err(|_| "Could not load the StreamKit link")?;
        window
    } else {
        WebviewWindowBuilder::new(app, WINDOW_LABEL, WebviewUrl::External(url.clone()))
            // This remote window has no Tauri capability. Keep its navigation on voice widgets.
            .on_navigation(is_voice_url)
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .initialization_script(WIDGET_SCRIPT)
            .title("Radianite StreamKit Overlay")
            .inner_size(360.0, 600.0)
            .decorations(false)
            .transparent(true)
            .background_color(Color(0, 0, 0, 0))
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .focusable(false)
            .visible(false)
            .build()
            .map_err(|_| "Could not create the StreamKit overlay window")?
    };
    if let Some(previous) = task.take() {
        previous.abort();
        let _ = previous.await;
    }
    kit.participants.write().await.clear();
    let result: Result<(), String> = (|| {
        position_window(&window, position)?;
        window
            .set_ignore_cursor_events(true)
            .map_err(|_| "Could not enable click-through")?;
        window
            .show()
            .map_err(|_| "Could not show the StreamKit overlay")?;
        let link_changed =
            store.get(URL_KEY).as_ref().and_then(|old| old.as_str()) != Some(url.as_str());
        store.set(URL_KEY, url.as_str());
        if let Some(selection) = selection {
            store.set(
                CHANNEL_KEY,
                serde_json::json!({
                    "url": url.as_str(),
                    "server": selection.server.chars().take(100).collect::<String>(),
                    "channel": selection.channel.chars().take(100).collect::<String>(),
                }),
            );
        } else if link_changed {
            store.delete(CHANNEL_KEY);
        }
        store
            .save()
            .map_err(|_| "Could not save the StreamKit link".into())
    })();
    if result.is_err() {
        let _ = window.close();
        result?;
    }
    let state = state.clone();
    *task = Some(tauri::async_runtime::spawn(update_widget(
        window, state, client, position,
    )));
    Ok(url.to_string())
}

#[tauri::command]
pub(crate) async fn streamkit_hide(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let _guard = state.lock_settings().await;
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        window
            .close()
            .map_err(|_| "Could not close the StreamKit overlay")?;
    }
    let kit = &state.voice.streamkit;
    if let Some(task) = kit.task.lock().await.take() {
        task.abort();
        let _ = task.await;
    }
    kit.participants.write().await.clear();
    Ok(())
}

async fn read_widget(window: &WebviewWindow, position: ScreenPosition) -> Option<WidgetSnapshot> {
    let (send, receive) = oneshot::channel();
    let send = std::sync::Mutex::new(Some(send));
    window
        .eval_with_callback(
            format!("window.radianiteStreamKit?.read({:?})", position.as_str()),
            move |result| {
                if let Ok(mut sender) = send.lock() {
                    if let Some(sender) = sender.take() {
                        let _ = sender.send(result);
                    }
                }
            },
        )
        .ok()?;
    let result = timeout(Duration::from_secs(2), receive).await.ok()?.ok()?;
    if result.len() > 32 * 1024 {
        return None;
    }
    serde_json::from_str(&result).ok()
}

async fn update_widget(
    window: WebviewWindow,
    state: AppState,
    client: Client,
    initial_position: ScreenPosition,
) {
    let kit = &state.voice.streamkit;
    let mut cached = BTreeMap::new();
    let mut agent_content = None;
    let (mut applied_agents, mut applied_names) = (BTreeMap::new(), BTreeMap::new());
    while window.is_visible().unwrap_or(false) {
        let position = saved_screen_position(window.app_handle()).unwrap_or(initial_position);
        let Some(WidgetSnapshot {
            participants: rows,
            styled,
        }) = read_widget(&window, position).await
        else {
            kit.participants.write().await.clear();
            sleep(Duration::from_secs(1)).await;
            continue;
        };
        let self_id = rows
            .iter()
            .find(|row| row.owner && discord_id(&row.id))
            .map(|row| row.id.clone())
            .unwrap_or_default();
        let users: Vec<_> = rows
            .into_iter()
            .filter(|row| discord_id(&row.id))
            .map(|row| VoiceUser {
                id: row.id,
                name: row.name,
                speaking: row.speaking,
            })
            .collect();
        *kit.participants.write().await = users.clone();

        let snapshot = state.live_snapshot().await;
        let players = snapshot
            .as_ref()
            .filter(|snapshot| {
                snapshot.is_valid
                    && matches!(
                        snapshot.phase,
                        MatchPhase::Pregame | MatchPhase::Ingame | MatchPhase::Range
                    )
            })
            .map(|snapshot| snapshot.teammates.as_slice())
            .unwrap_or_default();
        let mappings = saved_mappings(window.app_handle()).unwrap_or_default();
        let mut next = BTreeMap::new();
        for user in &users {
            let Some(agent) = match_player(user, &self_id, players, &mappings)
                .and_then(|player| player.agent_id.as_deref())
                .filter(|id| valid_agent_id(id))
            else {
                continue;
            };
            if !cached.contains_key(agent) {
                // Remember failures for this session so a CDN error doesn't cause repeated requests.
                cached.insert(agent.to_string(), download_portrait(&client, agent).await);
            }
            next.insert(user.id.clone(), agent.to_string());
        }
        if agent_content.is_none() && !next.is_empty() {
            agent_content = state.content_cache().get("en-US").await.ok();
        }
        let names: BTreeMap<_, _> = next
            .iter()
            .filter_map(|(user, agent)| {
                Some((user.clone(), agent_content.as_ref()?.agent_name(agent)?))
            })
            .collect();
        if next != applied_agents || names != applied_names || (!styled && !next.is_empty()) {
            let portraits: BTreeMap<_, _> = next
                .iter()
                .filter_map(|(user, agent)| Some((user, cached.get(agent)?.as_ref()?)))
                .collect();
            if let (Ok(portraits), Ok(agent_names)) = (
                serde_json::to_string(&portraits),
                serde_json::to_string(&names),
            ) {
                if window
                    .eval(format!(
                        "window.radianiteStreamKit?.setAppearance({portraits}, {agent_names});"
                    ))
                    .is_ok()
                {
                    applied_agents = next;
                    applied_names = names;
                }
            }
        }
        sleep(Duration::from_secs(1)).await;
    }
    kit.participants.write().await.clear();
}

async fn download_portrait(client: &Client, agent: &str) -> Option<String> {
    let mut response = client
        .get(format!(
            "https://media.valorant-api.com/agents/{agent}/displayicon.png"
        ))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_PORTRAIT_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    bytes
        .starts_with(b"\x89PNG\r\n\x1a\n")
        .then(|| format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streamkit_only_accepts_official_voice_links_and_keeps_roster_visible() {
        let url = parse_voice_url(" https://streamkit.discord.com/overlay/voice/123/456?hide_names=true&limit_speaking=true&text_color=ffffff#example ").unwrap();
        assert_eq!(
            url.as_str(),
            "https://streamkit.discord.com/overlay/voice/123/456?text_color=ffffff"
        );
        for input in [
            "http://streamkit.discord.com/overlay/voice/123/456",
            "https://streamkit.discord.com.example/overlay/voice/123/456",
            "https://user@streamkit.discord.com/overlay/voice/123/456",
            "https://streamkit.discord.com:8443/overlay/voice/123/456",
            "https://streamkit.discord.com/overlay/chat/123/456",
            "https://streamkit.discord.com/overlay/voice/123/a456",
            "https://streamkit.discord.com/overlay/voice/123/456/789",
        ] {
            assert!(parse_voice_url(input).is_err(), "accepted {input}");
        }
    }
}
