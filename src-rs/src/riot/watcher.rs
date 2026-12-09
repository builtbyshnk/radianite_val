use std::{
    fs,
    future::Future,
    path::Path,
    pin::Pin,
    time::{Duration, Instant},
};

use base64::{engine::general_purpose, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter};
use tokio::{sync::oneshot, time::sleep};

use crate::app_state::AppState;

use super::{
    cache::PublicCacheContext,
    local_client::{ChatSession, EntitlementsToken, ExternalSessions, LocalClient, SessionFetch},
    lockfile::{default_paths, LockfilePaths, RiotLockfile},
    range_agent::RangeAgentLog,
    state::{
        now_timestamp, CoreStatus, CoreStatusKind, DiagnosticSnapshot, LiveSnapshot,
        LocalizedMessage, MatchPhase, PartySnapshot, PlayerIdentity, RankSnapshot, ScoreSnapshot,
    },
    valorant_client::{
        active_season_id, build_valorant_http_client, extract_region_and_shard,
        fetch_public_client_version, i32_path, rank_from_competitive_updates, rank_from_mmr,
        season_id_from_competitive_updates, str_path, u32_path, ValorantClient, ValorantContent,
        ValorantContentCache, ValorantHttpError,
    },
};

const IDENTITY_CACHE_TTL: Duration = Duration::from_secs(300);
const CREDENTIAL_CACHE_FALLBACK_TTL: Duration = Duration::from_secs(300);
const CREDENTIAL_CACHE_MAX_TTL: Duration = Duration::from_secs(600);
const CREDENTIAL_EXPIRY_MARGIN: u64 = 60;
const CLIENT_VERSION_CACHE_SCHEMA: u8 = 1;
const CLIENT_VERSION_CACHE_TTL_SECONDS: i64 = 12 * 60 * 60;
const PHASE_PROBE_TTL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
pub struct PollResult {
    pub status: CoreStatus,
    pub diagnostics: DiagnosticSnapshot,
    pub live_snapshot: Option<LiveSnapshot>,
}

impl PollResult {
    fn next_delay(&self) -> Duration {
        poll_delay(
            &self.status.kind,
            self.live_snapshot.as_ref().map(|snapshot| &snapshot.phase),
        )
    }
}

fn poll_delay(kind: &CoreStatusKind, phase: Option<&MatchPhase>) -> Duration {
    match (kind, phase) {
        (
            CoreStatusKind::ValorantReady,
            Some(
                MatchPhase::Matchmaking
                | MatchPhase::Pregame
                | MatchPhase::Ingame
                | MatchPhase::Replay
                | MatchPhase::Range,
            ),
        )
        | (CoreStatusKind::ValorantLaunching, _)
        | (CoreStatusKind::Degraded, _)
        | (CoreStatusKind::AuthExpired, _) => Duration::from_secs(2),
        (CoreStatusKind::ValorantReady, _) | (CoreStatusKind::RiotClientOnly, _) => {
            Duration::from_secs(3)
        }
        (CoreStatusKind::NoRiotInstall, _) | (CoreStatusKind::RiotClientClosed, _) => {
            Duration::from_secs(5)
        }
        (CoreStatusKind::Disconnected, _) | (CoreStatusKind::Error, _) => Duration::from_secs(3),
    }
}

pub trait EventSource {
    fn poll<'a>(&'a mut self) -> Pin<Box<dyn Future<Output = PollResult> + Send + 'a>>;
}

pub struct PollingEventSource {
    teammate_names: std::collections::HashMap<String, String>,
    teammate_match: Option<String>,
    last_teammate_names: Option<Instant>,
    paths: LockfilePaths,
    riot_installs_exists: bool,
    last_install_check: Instant,
    cached_lockfile: Option<CachedLockfile>,
    local_client: Option<LocalClient>,
    cached_sessions: Option<CachedSessions>,
    cached_affinity: Option<CachedAffinity>,
    cached_identity: Option<CachedIdentity>,
    cached_credentials: Option<CachedCredentials>,
    valorant_http_client: Option<reqwest::Client>,
    phase_match_id: Option<PhaseMatchId>,
    phase_probe: Option<PhaseProbe>,
    coregame_metadata: Option<CoregameMetadata>,
    range_agent_log: RangeAgentLog,
    cached_rank: Option<RankSnapshot>,
    cached_queue_id: Option<String>,
    active_season_id: Option<String>,
    last_rank_fetch: Option<Instant>,
    last_phase: Option<MatchPhase>,
    client_version: Option<String>,
    last_version_attempt: Option<Instant>,
    version_cache_checked: bool,
    public_cache: Option<PublicCacheContext>,
    content: Option<ValorantContent>,
    content_cache: ValorantContentCache,
    last_content_attempt: Option<Instant>,
}

struct CachedLockfile {
    signature: FileSignature,
    value: RiotLockfile,
}

struct CachedSessions {
    fetched_at: Instant,
    value: SessionFetch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CachedAffinity {
    region: Option<String>,
    shard: Option<String>,
}

struct CachedIdentity {
    fetched_at: Instant,
    value: ChatSession,
}

struct CachedCredentials {
    expires_at: Instant,
    value: EntitlementsToken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PhaseMatchId {
    phase: MatchPhase,
    match_id: String,
}

struct PhaseProbe {
    reported_phase: MatchPhase,
    fetched_at: Instant,
    detected: Option<PhaseMatchId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CoregameMetadata {
    teammates: Vec<crate::voice_overlay::Teammate>,
    match_id: String,
    map_id: Option<String>,
    agent_id: Option<String>,
}

impl CoregameMetadata {
    fn from_response(match_id: &str, puuid: &str, value: &Value) -> Self {
        let player = value
            .get("Players")
            .and_then(Value::as_array)
            .and_then(|players| {
                players
                    .iter()
                    .find(|player| str_path(player, &["Subject"]).as_deref() == Some(puuid))
            });

        Self {
            match_id: match_id.to_string(),
            teammates: crate::voice_overlay::extract_teammates(value, puuid),
            map_id: str_path(value, &["MapID"]),
            agent_id: player.and_then(|player| str_path(player, &["CharacterID"])),
        }
    }

    fn apply(&self, snapshot: &mut LiveSnapshot) {
        snapshot.teammates.clone_from(&self.teammates);
        if self.map_id.is_some() {
            snapshot.map_id.clone_from(&self.map_id);
        }
        if snapshot.phase == MatchPhase::Ingame
            && self
                .map_id
                .as_deref()
                .and_then(|map| map.rsplit('/').find(|part| !part.is_empty()))
                .is_some_and(|part| {
                    part.eq_ignore_ascii_case("Range") || part.eq_ignore_ascii_case("RangeV2")
                })
        {
            snapshot.phase = MatchPhase::Range;
        }
        if self.agent_id.is_some() {
            snapshot.agent_id.clone_from(&self.agent_id);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileSignature {
    len: u64,
    modified: Option<std::time::SystemTime>,
}

impl PollingEventSource {
    #[cfg(test)]
    pub fn new(content_cache: ValorantContentCache) -> Self {
        Self::with_public_cache(content_cache, None)
    }

    pub fn with_public_cache(
        content_cache: ValorantContentCache,
        public_cache: Option<PublicCacheContext>,
    ) -> Self {
        let paths = default_paths();
        Self {
            teammate_names: std::collections::HashMap::new(),
            teammate_match: None,
            last_teammate_names: None,
            riot_installs_exists: paths
                .riot_installs_path
                .as_ref()
                .is_some_and(|path| path.is_file()),
            paths,
            last_install_check: Instant::now(),
            cached_lockfile: None,
            local_client: None,
            cached_sessions: None,
            cached_affinity: None,
            cached_identity: None,
            cached_credentials: None,
            valorant_http_client: None,
            phase_match_id: None,
            phase_probe: None,
            coregame_metadata: None,
            range_agent_log: RangeAgentLog::default(),
            cached_rank: None,
            cached_queue_id: None,
            active_season_id: None,
            last_rank_fetch: None,
            last_phase: None,
            client_version: None,
            last_version_attempt: None,
            version_cache_checked: false,
            public_cache,
            content: None,
            content_cache,
            last_content_attempt: None,
        }
    }

    async fn poll_once(&mut self) -> PollResult {
        let checking = CoreStatus::new(
            CoreStatusKind::Disconnected,
            true,
            LocalizedMessage::key("status.message.checking"),
        );
        let mut diagnostics = DiagnosticSnapshot::empty(checking);

        diagnostics.riot_installs_path = self
            .paths
            .riot_installs_path
            .as_ref()
            .map(|path| path.display().to_string());
        self.refresh_install_state();
        diagnostics.riot_installs_json_exists = self.riot_installs_exists;

        diagnostics.lockfile_path = self
            .paths
            .lockfile_path
            .as_ref()
            .map(|path| path.display().to_string());
        diagnostics.lockfile_exists = self
            .paths
            .lockfile_path
            .as_ref()
            .is_some_and(|path| path.is_file());

        if !diagnostics.riot_installs_json_exists {
            return finish(
                diagnostics,
                None,
                CoreStatusKind::NoRiotInstall,
                "Riot Client installation metadata was not found",
            );
        }

        if !diagnostics.lockfile_exists {
            return finish(
                diagnostics,
                None,
                CoreStatusKind::RiotClientClosed,
                "Riot Client is not running, or its lockfile is unavailable",
            );
        }

        let lockfile = match self.read_lockfile() {
            Ok(lockfile) => lockfile,
            Err(err) => {
                diagnostics.last_error = Some(err.clone());
                return finish(
                    diagnostics,
                    None,
                    CoreStatusKind::Error,
                    format!("Riot lockfile could not be parsed: {err}"),
                );
            }
        };

        diagnostics.lockfile_pid = Some(lockfile.pid);
        diagnostics.lockfile_protocol = Some(lockfile.protocol.clone());
        diagnostics.lockfile_port_present = lockfile.port > 0;

        let local_client = match self.local_client_for(&lockfile) {
            Ok(client) => client,
            Err(err) => {
                diagnostics.last_error = Some(err.to_string());
                return finish(
                    diagnostics,
                    None,
                    CoreStatusKind::Error,
                    "Riot local HTTP client could not be created",
                );
            }
        };

        let sessions = match self.external_sessions(&local_client).await {
            Ok(fetch) => {
                diagnostics.local_api_ready = true;
                diagnostics.riot_client_sessions_status = Some(fetch.status);
                fetch.sessions
            }
            Err(err) => {
                diagnostics.riot_client_sessions_status = err.status;
                diagnostics.last_error = Some(err.to_string());
                return finish(
                    diagnostics,
                    None,
                    CoreStatusKind::Disconnected,
                    "Riot Client local API is not reachable",
                );
            }
        };

        let mut product_ids = sessions
            .values()
            .filter_map(|session| session.product_id.clone())
            .collect::<Vec<_>>();
        product_ids.sort();
        product_ids.dedup();
        diagnostics.session_product_ids = product_ids;
        diagnostics.valorant_session_present = diagnostics
            .session_product_ids
            .iter()
            .any(|product| product.eq_ignore_ascii_case("valorant"));

        if !diagnostics.valorant_session_present {
            self.cached_affinity = None;
            self.phase_probe = None;
            return finish(
                diagnostics,
                None,
                CoreStatusKind::RiotClientOnly,
                "Riot Client is reachable; VALORANT is not in the active session list",
            );
        }

        let (region, shard) = self.affinity_for(&sessions);
        diagnostics.region = region.clone();
        diagnostics.shard = shard.clone();

        self.refresh_client_version().await;
        self.refresh_content().await;
        diagnostics.client_version = self.client_version.clone();

        let (tokens_result, chat_session_result) = self.auth_context(&local_client).await;
        let tokens = match tokens_result {
            Ok(tokens) => {
                diagnostics.access_token_ready = !tokens.access_token.is_empty();
                diagnostics.entitlement_token_ready = !tokens.entitlements_token.is_empty();
                tokens
            }
            Err(err) => {
                diagnostics.last_error = Some(err.to_string());
                let status = if err.status == Some(401) {
                    CoreStatusKind::AuthExpired
                } else {
                    CoreStatusKind::Degraded
                };
                return finish(
                    diagnostics,
                    None,
                    status,
                    "Riot auth token endpoint is unavailable",
                );
            }
        };

        let chat_session = match chat_session_result {
            Ok(session) => session,
            Err(err) => {
                diagnostics.last_error = Some(err.to_string());
                return finish(
                    diagnostics,
                    None,
                    CoreStatusKind::Degraded,
                    "Riot chat session identity is unavailable",
                );
            }
        };

        let identity = PlayerIdentity {
            puuid_present: chat_session.puuid.is_some(),
            game_name: chat_session.game_name.clone(),
            game_tag: chat_session.game_tag.clone(),
        };
        diagnostics.puuid_present = identity.puuid_present;
        diagnostics.game_name = identity.game_name.clone();
        diagnostics.game_tag = identity.game_tag.clone();

        let Some(puuid) = chat_session.puuid else {
            return finish(
                diagnostics,
                None,
                CoreStatusKind::Degraded,
                "Riot chat session did not include a PUUID",
            );
        };

        let private_presence = match local_client.own_private_presence(&puuid).await {
            Ok(presence) => presence,
            Err(err) => {
                diagnostics.last_error = Some(err.to_string());
                None
            }
        };

        let mut live_snapshot = normalize_live_snapshot(
            private_presence.as_ref(),
            identity,
            region.clone(),
            shard.clone(),
            self.cached_rank.clone(),
        );
        if live_snapshot.queue_id.is_none() && live_snapshot.is_idle {
            live_snapshot.queue_id.clone_from(&self.cached_queue_id);
            live_snapshot.queue_key = live_snapshot.queue_id.as_deref().map(normalize_queue_key);
        } else if live_snapshot.queue_id.is_some() {
            self.cached_queue_id.clone_from(&live_snapshot.queue_id);
        }

        let valorant_client = match (region.clone(), shard.clone()) {
            (Some(region), Some(shard)) => self.valorant_client(region, shard, tokens),
            _ => None,
        };

        if let Some(client) = valorant_client.as_ref() {
            self.recover_phase(client, &puuid, &mut live_snapshot).await;
            self.refresh_rank(client, &puuid, &live_snapshot.phase)
                .await;
            live_snapshot.rank = self.cached_rank.clone();
            self.enrich_phase(client, &puuid, &mut live_snapshot).await;
            self.enrich_teammate_names(client, &mut live_snapshot).await;
        }
        if let Some(content) = &self.content {
            if live_snapshot.phase == MatchPhase::Range {
                if let Some(agent_id) = self
                    .range_agent_log
                    .read()
                    .and_then(|codename| content.agent_id_for_codename(codename))
                {
                    live_snapshot.agent_id = Some(agent_id.to_string());
                    for teammate in live_snapshot
                        .teammates
                        .iter_mut()
                        .filter(|player| player.is_self)
                    {
                        teammate.agent_id.clone_from(&live_snapshot.agent_id);
                    }
                }
            }
            enrich_content_names(&mut live_snapshot, content);
        }

        let kind = if region.is_none() || shard.is_none() {
            CoreStatusKind::Degraded
        } else if private_presence.is_none() {
            CoreStatusKind::ValorantLaunching
        } else {
            CoreStatusKind::ValorantReady
        };

        let message = match kind {
            CoreStatusKind::Degraded => {
                "VALORANT is active, but region/shard or enrichment data is incomplete"
            }
            CoreStatusKind::ValorantLaunching => {
                "VALORANT is active; waiting for own-player presence data"
            }
            _ => "VALORANT live data is available",
        };

        finish(diagnostics, Some(live_snapshot), kind, message)
    }

    fn refresh_install_state(&mut self) {
        if self.last_install_check.elapsed() < Duration::from_secs(60) {
            return;
        }

        self.last_install_check = Instant::now();
        self.riot_installs_exists = self
            .paths
            .riot_installs_path
            .as_ref()
            .is_some_and(|path| path.is_file());
    }

    async fn enrich_teammate_names(
        &mut self,
        client: &ValorantClient,
        snapshot: &mut LiveSnapshot,
    ) {
        if self.teammate_match != snapshot.match_id {
            self.teammate_match.clone_from(&snapshot.match_id);
            self.teammate_names.clear();
            self.last_teammate_names = None;
        }
        let missing: Vec<_> = snapshot
            .teammates
            .iter()
            .filter(|player| !self.teammate_names.contains_key(&player.id))
            .map(|player| player.id.clone())
            .collect();
        if !missing.is_empty()
            && self
                .last_teammate_names
                .is_none_or(|time| time.elapsed() >= Duration::from_secs(30))
        {
            self.last_teammate_names = Some(Instant::now());
            if let Ok(Value::Array(names)) = client.player_names(&missing).await {
                for name in names {
                    if let (Some(id), Some(game), Some(tag)) = (
                        name["Subject"].as_str(),
                        name["GameName"].as_str(),
                        name["TagLine"].as_str(),
                    ) {
                        self.teammate_names
                            .insert(id.to_string(), format!("{game}#{tag}"));
                    }
                }
            }
        }
        for player in &mut snapshot.teammates {
            player.name = self.teammate_names.get(&player.id).cloned();
        }
    }

    fn read_lockfile(&mut self) -> Result<RiotLockfile, String> {
        let path = self
            .paths
            .lockfile_path
            .as_ref()
            .ok_or_else(|| "LOCALAPPDATA is not available".to_string())?
            .clone();
        let signature = file_signature(&path)?;

        if let Some(cached) = self
            .cached_lockfile
            .as_ref()
            .filter(|cached| cached.signature == signature)
        {
            return Ok(cached.value.clone());
        }

        let value = RiotLockfile::read_from_path(path)?;
        self.cached_lockfile = Some(CachedLockfile {
            signature,
            value: value.clone(),
        });
        Ok(value)
    }

    fn local_client_for(&mut self, lockfile: &RiotLockfile) -> Result<LocalClient, String> {
        if self
            .local_client
            .as_ref()
            .is_none_or(|client| !client.matches_lockfile(lockfile))
        {
            self.local_client =
                Some(LocalClient::from_lockfile(lockfile).map_err(|err| err.message)?);
            self.cached_sessions = None;
            self.cached_affinity = None;
            self.cached_identity = None;
            self.cached_credentials = None;
            self.coregame_metadata = None;
            self.range_agent_log = RangeAgentLog::default();
            self.phase_probe = None;
        }

        self.local_client
            .clone()
            .ok_or_else(|| "Riot local HTTP client could not be created".to_string())
    }

    async fn external_sessions(
        &mut self,
        local_client: &LocalClient,
    ) -> Result<SessionFetch, super::local_client::LocalClientError> {
        if let Some(cached) = self.cached_sessions.as_ref().filter(|cached| {
            cached.fetched_at.elapsed() < session_cache_ttl(&cached.value.sessions)
        }) {
            return Ok(cached.value.clone());
        }

        let value = local_client.external_sessions().await?;
        self.cached_sessions = Some(CachedSessions {
            fetched_at: Instant::now(),
            value: value.clone(),
        });
        Ok(value)
    }

    fn affinity_for(&mut self, sessions: &ExternalSessions) -> (Option<String>, Option<String>) {
        if let Some(cached) = &self.cached_affinity {
            return (cached.region.clone(), cached.shard.clone());
        }

        let (region, shard) = extract_region_and_shard(sessions);
        self.cached_affinity = Some(CachedAffinity {
            region: region.clone(),
            shard: shard.clone(),
        });
        (region, shard)
    }

    async fn chat_session(
        &mut self,
        local_client: &LocalClient,
    ) -> Result<ChatSession, super::local_client::LocalClientError> {
        if let Some(cached) = self
            .cached_identity
            .as_ref()
            .filter(|cached| cache_is_fresh(cached.fetched_at, Instant::now(), IDENTITY_CACHE_TTL))
        {
            return Ok(cached.value.clone());
        }

        let value = local_client.chat_session().await?;
        self.store_identity(value.clone());
        Ok(value)
    }

    async fn entitlements_token(
        &mut self,
        local_client: &LocalClient,
    ) -> Result<EntitlementsToken, super::local_client::LocalClientError> {
        if let Some(cached) = self
            .cached_credentials
            .as_ref()
            .filter(|cached| Instant::now() < cached.expires_at)
        {
            return Ok(cached.value.clone());
        }

        let value = local_client.entitlements_token().await?;
        self.store_credentials(value.clone());
        Ok(value)
    }

    async fn auth_context(
        &mut self,
        local_client: &LocalClient,
    ) -> (
        Result<EntitlementsToken, super::local_client::LocalClientError>,
        Result<ChatSession, super::local_client::LocalClientError>,
    ) {
        let now = Instant::now();
        let cached_credentials = self
            .cached_credentials
            .as_ref()
            .filter(|cached| now < cached.expires_at)
            .map(|cached| cached.value.clone());
        let cached_identity = self
            .cached_identity
            .as_ref()
            .filter(|cached| cache_is_fresh(cached.fetched_at, now, IDENTITY_CACHE_TTL))
            .map(|cached| cached.value.clone());

        match (cached_credentials, cached_identity) {
            (Some(credentials), Some(identity)) => (Ok(credentials), Ok(identity)),
            (None, None) => {
                let (credentials, identity) = tokio::join!(
                    local_client.entitlements_token(),
                    local_client.chat_session()
                );
                if let Ok(value) = &credentials {
                    self.store_credentials(value.clone());
                }
                if let Ok(value) = &identity {
                    self.store_identity(value.clone());
                }
                (credentials, identity)
            }
            (None, Some(identity)) => (self.entitlements_token(local_client).await, Ok(identity)),
            (Some(credentials), None) => (Ok(credentials), self.chat_session(local_client).await),
        }
    }

    fn store_credentials(&mut self, value: EntitlementsToken) {
        let ttl = credential_cache_ttl(
            &value.access_token,
            chrono::Utc::now().timestamp().max(0) as u64,
        );
        self.cached_credentials = Some(CachedCredentials {
            expires_at: Instant::now() + ttl,
            value,
        });
    }

    fn store_identity(&mut self, value: ChatSession) {
        self.cached_identity = Some(CachedIdentity {
            fetched_at: Instant::now(),
            value,
        });
    }

    fn valorant_client(
        &mut self,
        region: String,
        shard: String,
        tokens: EntitlementsToken,
    ) -> Option<ValorantClient> {
        if self.valorant_http_client.is_none() {
            self.valorant_http_client = build_valorant_http_client().ok();
        }

        self.valorant_http_client.clone().map(|client| {
            ValorantClient::from_http_client(
                client,
                region,
                shard,
                tokens,
                self.client_version.clone(),
            )
        })
    }

    async fn recover_phase(
        &mut self,
        client: &ValorantClient,
        puuid: &str,
        snapshot: &mut LiveSnapshot,
    ) {
        if !matches!(
            snapshot.phase,
            MatchPhase::Unknown | MatchPhase::Menus | MatchPhase::Matchmaking
        ) {
            self.phase_probe = None;
            return;
        }

        let fresh = self.phase_probe.as_ref().is_some_and(|probe| {
            probe.reported_phase == snapshot.phase && probe.fetched_at.elapsed() < PHASE_PROBE_TTL
        });
        if !fresh {
            let detected =
                probe_match_phase(client.pregame_player(puuid), client.coregame_player(puuid))
                    .await;
            self.phase_probe = Some(PhaseProbe {
                reported_phase: snapshot.phase.clone(),
                fetched_at: Instant::now(),
                detected,
            });
        }

        if let Some(detected) = self
            .phase_probe
            .as_ref()
            .and_then(|probe| probe.detected.as_ref())
        {
            snapshot.phase = detected.phase.clone();
            snapshot.match_id = Some(detected.match_id.clone());
        }
    }

    async fn enrich_phase(
        &mut self,
        client: &ValorantClient,
        puuid: &str,
        snapshot: &mut LiveSnapshot,
    ) {
        let live_phase = matches!(
            snapshot.phase,
            MatchPhase::Pregame | MatchPhase::Ingame | MatchPhase::Range
        );
        if !live_phase {
            self.phase_match_id = None;
            return;
        }

        let match_id = if let Some(match_id) = snapshot.match_id.clone() {
            self.phase_match_id = Some(PhaseMatchId {
                phase: snapshot.phase.clone(),
                match_id: match_id.clone(),
            });
            Some(match_id)
        } else if let Some(cached) = self
            .phase_match_id
            .as_ref()
            .filter(|cached| cached.phase == snapshot.phase)
        {
            Some(cached.match_id.clone())
        } else {
            self.fetch_match_id(client, puuid, &snapshot.phase).await
        };

        let Some(match_id) = match_id else {
            return;
        };
        snapshot.match_id = Some(match_id.clone());

        match snapshot.phase {
            MatchPhase::Pregame if snapshot.agent_id.is_none() => {
                enrich_pregame_match(client, puuid, &match_id, snapshot).await
            }
            MatchPhase::Ingame | MatchPhase::Range => {
                self.enrich_coregame_match(client, puuid, &match_id, snapshot)
                    .await
            }
            _ => {}
        }
    }

    async fn fetch_match_id(
        &mut self,
        client: &ValorantClient,
        puuid: &str,
        phase: &MatchPhase,
    ) -> Option<String> {
        let player = match phase {
            MatchPhase::Pregame => client.pregame_player(puuid).await.ok(),
            MatchPhase::Ingame | MatchPhase::Range => client.coregame_player(puuid).await.ok(),
            _ => None,
        }?;
        let match_id = str_path(&player, &["MatchID"])?;
        self.phase_match_id = Some(PhaseMatchId {
            phase: phase.clone(),
            match_id: match_id.clone(),
        });
        Some(match_id)
    }

    async fn enrich_coregame_match(
        &mut self,
        client: &ValorantClient,
        puuid: &str,
        match_id: &str,
        snapshot: &mut LiveSnapshot,
    ) {
        if let Some(cached) = self
            .coregame_metadata
            .as_ref()
            .filter(|cached| cached.match_id == match_id)
        {
            cached.apply(snapshot);
            return;
        }

        let Ok(match_data) = client.coregame_match(match_id).await else {
            return;
        };
        let metadata = CoregameMetadata::from_response(match_id, puuid, &match_data);
        metadata.apply(snapshot);
        if metadata.map_id.is_some() || metadata.agent_id.is_some() {
            self.coregame_metadata = Some(metadata);
        }
    }

    async fn refresh_client_version(&mut self) {
        if !self.version_cache_checked {
            self.version_cache_checked = true;
            if let Some(cached) = self.public_cache.as_ref().and_then(|context| {
                load_cached_client_version(context, chrono::Utc::now().timestamp())
            }) {
                self.client_version = Some(cached);
                return;
            }
        }

        let should_attempt = self.client_version.is_none()
            && self
                .last_version_attempt
                .is_none_or(|attempt| attempt.elapsed() >= Duration::from_secs(300));

        if !should_attempt {
            return;
        }

        self.last_version_attempt = Some(Instant::now());
        if let Ok(version) = fetch_public_client_version().await {
            if let Some(context) = &self.public_cache {
                let _ =
                    store_cached_client_version(context, &version, chrono::Utc::now().timestamp());
            }
            self.client_version = Some(version);
        }
    }

    async fn refresh_content(&mut self) {
        let should_attempt = self.content.is_none()
            && self
                .last_content_attempt
                .is_none_or(|attempt| attempt.elapsed() >= Duration::from_secs(300));

        if !should_attempt {
            return;
        }

        self.last_content_attempt = Some(Instant::now());
        if let Ok(content) = self.content_cache.get("en-US").await {
            self.content = Some(content);
        }
    }

    async fn refresh_rank(&mut self, client: &ValorantClient, puuid: &str, phase: &MatchPhase) {
        let now = Instant::now();
        let should_fetch =
            rank_refresh_due(self.last_phase.as_ref(), phase, self.last_rank_fetch, now);
        self.last_phase = Some(phase.clone());

        if !should_fetch {
            return;
        }

        self.last_rank_fetch = Some(now);

        if self.active_season_id.is_none() {
            if let Ok(content) = client.content().await {
                self.active_season_id = active_season_id(&content);
            }
        }

        let updates = client.competitive_updates(puuid).await.ok();
        let season_id = self.active_season_id.clone().or_else(|| {
            updates
                .as_ref()
                .and_then(season_id_from_competitive_updates)
        });
        let mut next_rank = client
            .mmr(puuid)
            .await
            .ok()
            .and_then(|mmr| rank_from_mmr(&mmr, season_id.as_deref()));

        let update_rank = updates.as_ref().and_then(rank_from_competitive_updates);

        if let Some(update_rank) = &update_rank {
            if let Some(rank) = &mut next_rank {
                rank.last_match_delta = update_rank.last_match_delta;
            }
        }

        if let Some(rank) = next_rank.or(update_rank) {
            self.cached_rank = Some(rank);
        }
    }
}

fn session_cache_ttl(sessions: &ExternalSessions) -> Duration {
    if sessions.values().any(|session| {
        session
            .product_id
            .as_deref()
            .is_some_and(|product| product.eq_ignore_ascii_case("valorant"))
    }) {
        Duration::from_secs(10)
    } else {
        Duration::from_secs(3)
    }
}

fn cache_is_fresh(fetched_at: Instant, now: Instant, ttl: Duration) -> bool {
    now.checked_duration_since(fetched_at)
        .is_some_and(|age| age < ttl)
}

fn credential_cache_ttl(access_token: &str, now_unix: u64) -> Duration {
    let expires_at = access_token
        .split('.')
        .nth(1)
        .and_then(|payload| general_purpose::URL_SAFE_NO_PAD.decode(payload).ok())
        .and_then(|payload| serde_json::from_slice::<Value>(&payload).ok())
        .and_then(|payload| payload.get("exp").and_then(Value::as_u64));

    expires_at
        .and_then(|expires_at| {
            expires_at.checked_sub(now_unix.saturating_add(CREDENTIAL_EXPIRY_MARGIN))
        })
        .map(Duration::from_secs)
        .map(|ttl| ttl.min(CREDENTIAL_CACHE_MAX_TTL))
        .filter(|ttl| !ttl.is_zero())
        .unwrap_or(CREDENTIAL_CACHE_FALLBACK_TTL)
}

fn rank_refresh_due(
    previous_phase: Option<&MatchPhase>,
    phase: &MatchPhase,
    last_fetch: Option<Instant>,
    now: Instant,
) -> bool {
    if last_fetch.is_none() {
        return true;
    }

    let match_just_ended = previous_phase.is_some_and(|previous| {
        matches!(previous, MatchPhase::Ingame | MatchPhase::Range)
            && matches!(phase, MatchPhase::Menus | MatchPhase::Matchmaking)
    });
    if match_just_ended {
        return true;
    }

    matches!(phase, MatchPhase::Menus)
        && last_fetch.is_some_and(|last_fetch| {
            now.checked_duration_since(last_fetch)
                .is_some_and(|elapsed| elapsed >= Duration::from_secs(300))
        })
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedClientVersion {
    schema: u8,
    app_version: String,
    fetched_at: i64,
    value: String,
}

fn load_cached_client_version(context: &PublicCacheContext, now: i64) -> Option<String> {
    let raw = fs::read(context.root().join("client-version-v1.json")).ok()?;
    let cached = serde_json::from_slice::<CachedClientVersion>(&raw).ok()?;
    let age = now.checked_sub(cached.fetched_at)?;
    (cached.schema == CLIENT_VERSION_CACHE_SCHEMA
        && cached.app_version == context.app_version()
        && (0..CLIENT_VERSION_CACHE_TTL_SECONDS).contains(&age))
    .then_some(cached.value)
}

fn store_cached_client_version(
    context: &PublicCacheContext,
    value: &str,
    fetched_at: i64,
) -> Result<(), String> {
    fs::create_dir_all(context.root())
        .map_err(|err| format!("failed to create public cache: {err}"))?;
    let cached = CachedClientVersion {
        schema: CLIENT_VERSION_CACHE_SCHEMA,
        app_version: context.app_version().to_string(),
        fetched_at,
        value: value.to_string(),
    };
    let raw = serde_json::to_vec(&cached)
        .map_err(|err| format!("failed to encode client version cache: {err}"))?;
    fs::write(context.root().join("client-version-v1.json"), raw)
        .map_err(|err| format!("failed to write client version cache: {err}"))
}

fn file_signature(path: &Path) -> Result<FileSignature, String> {
    let metadata =
        fs::metadata(path).map_err(|err| format!("failed to stat Riot lockfile: {err}"))?;
    Ok(FileSignature {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

impl EventSource for PollingEventSource {
    fn poll<'a>(&'a mut self) -> Pin<Box<dyn Future<Output = PollResult> + Send + 'a>> {
        Box::pin(async move { self.poll_once().await })
    }
}

pub async fn run_monitor_loop(state: AppState, app: AppHandle, mut stop_rx: oneshot::Receiver<()>) {
    let mut source =
        PollingEventSource::with_public_cache(state.content_cache(), state.public_cache_context());
    #[cfg(debug_assertions)]
    let mut mock = crate::dev_mode::MockSource::new();

    loop {
        let poll = async {
            #[cfg(debug_assertions)]
            if state.dev_mode() == Some(true) {
                return mock.poll(state.content_cache()).await;
            }
            source.poll().await
        };
        let result = tokio::select! {
            _ = &mut stop_rx => break,
            result = poll => result,
        };
        let delay = result.next_delay();
        #[cfg(debug_assertions)]
        let delay = if state.dev_mode() == Some(true) {
            Duration::from_secs(4)
        } else {
            delay
        };
        let changes = state.apply_poll_result(result).await;

        if let Some(status) = changes.status {
            let _ = app.emit("riot:status", status);
        }
        if let Some(diagnostics) = changes.diagnostics {
            let _ = app.emit("riot:diagnostics", diagnostics);
        }
        if let Some(snapshot) = changes.live_snapshot {
            let _ = app.emit("riot:snapshot", snapshot);
        }
        if let Some(rpc_status) = changes.rpc_status {
            let _ = app.emit("discord:status", rpc_status);
        }

        tokio::select! {
            _ = &mut stop_rx => break,
            _ = sleep(delay) => {}
        }
    }
}

fn enrich_content_names(snapshot: &mut LiveSnapshot, content: &ValorantContent) {
    if snapshot.map_name.is_none() {
        snapshot.map_name = snapshot
            .map_id
            .as_deref()
            .and_then(|map_id| content.map_name(map_id));
    }

    if snapshot.agent_name.is_none() {
        snapshot.agent_name = snapshot
            .agent_id
            .as_deref()
            .and_then(|agent_id| content.agent_name(agent_id));
    }

    if let Some(rank) = &mut snapshot.rank {
        if rank.tier_name.is_none() {
            rank.tier_name = rank
                .tier
                .and_then(|tier| content.competitive_tier_name(tier));
        }

        if rank.icon_url.is_none() {
            rank.icon_url = rank
                .tier
                .and_then(|tier| content.competitive_tier_icon_url(tier));
        }
    }
}

fn finish(
    mut diagnostics: DiagnosticSnapshot,
    live_snapshot: Option<LiveSnapshot>,
    kind: CoreStatusKind,
    message: impl Into<String>,
) -> PollResult {
    let detail = message.into();
    let key = match kind {
        CoreStatusKind::NoRiotInstall => "status.message.noInstall",
        CoreStatusKind::RiotClientClosed => "status.message.riotClosed",
        CoreStatusKind::RiotClientOnly => "status.message.riotOnly",
        CoreStatusKind::ValorantLaunching => "status.message.launching",
        CoreStatusKind::ValorantReady => "status.message.ready",
        CoreStatusKind::AuthExpired => "status.message.authExpired",
        CoreStatusKind::Degraded => "status.message.degraded",
        CoreStatusKind::Error => "status.message.error",
        CoreStatusKind::Disconnected => "status.message.technical",
    };
    let message = if matches!(kind, CoreStatusKind::Error) {
        LocalizedMessage::technical(key, detail)
    } else {
        LocalizedMessage::key(key)
    };
    let status = CoreStatus::new(kind, true, message);
    diagnostics.status = status.clone();
    diagnostics.touch();
    PollResult {
        status,
        diagnostics,
        live_snapshot,
    }
}

fn normalize_live_snapshot(
    presence: Option<&Value>,
    player: PlayerIdentity,
    region: Option<String>,
    shard: Option<String>,
    rank: Option<RankSnapshot>,
) -> LiveSnapshot {
    let phase = presence.map(match_phase).unwrap_or(MatchPhase::Menus);
    let mut queue_id = presence.and_then(|presence| {
        first_str(
            presence,
            &[
                &["partyPresenceData", "queueId"],
                &["matchPresenceData", "queueId"],
                &["queueId"],
            ],
        )
    });

    let party = PartySnapshot {
        state: presence.and_then(|presence| {
            first_str(
                presence,
                &[
                    &["partyPresenceData", "partyState"],
                    &["matchPresenceData", "partyState"],
                    &["partyState"],
                ],
            )
        }),
        size: presence.and_then(|presence| {
            first_u32(
                presence,
                &[
                    &["partyPresenceData", "partySize"],
                    &["matchPresenceData", "partySize"],
                    &["partySize"],
                ],
            )
        }),
        max_size: presence.and_then(|presence| {
            first_u32(
                presence,
                &[
                    &["partyPresenceData", "maxPartySize"],
                    &["matchPresenceData", "maxPartySize"],
                    &["maxPartySize"],
                ],
            )
        }),
        accessibility: presence.and_then(|presence| {
            first_str(
                presence,
                &[
                    &["partyPresenceData", "partyAccessibility"],
                    &["matchPresenceData", "partyAccessibility"],
                    &["partyAccessibility"],
                ],
            )
        }),
    };

    if phase == MatchPhase::Menus
        && party
            .state
            .as_deref()
            .is_some_and(|state| state.eq_ignore_ascii_case("CUSTOM_GAME_SETUP"))
    {
        queue_id = Some("custom".to_string());
    }

    let score = presence.and_then(|presence| {
        [
            &presence["matchPresenceData"],
            &presence["partyPresenceData"],
            presence,
        ]
        .into_iter()
        .find_map(|source| {
            let ally = u32_path(source, &["partyOwnerMatchScoreAllyTeam"])?;
            let enemy = u32_path(source, &["partyOwnerMatchScoreEnemyTeam"])?;
            Some(ScoreSnapshot { ally, enemy })
        })
    });

    let queue_key = queue_id.as_deref().map(normalize_queue_key);

    LiveSnapshot {
        teammates: Vec::new(),
        phase,
        is_idle: presence.is_some_and(|presence| {
            presence.get("isIdle").and_then(Value::as_bool) == Some(true)
                || presence
                    .get("chatState")
                    .and_then(Value::as_str)
                    .is_some_and(|state| state.eq_ignore_ascii_case("away"))
        }),
        is_valid: presence
            .and_then(|presence| presence.get("isValid"))
            .and_then(Value::as_bool)
            .unwrap_or(true),
        player,
        region,
        shard,
        queue_id,
        queue_key,
        party,
        map_id: presence.and_then(|presence| {
            first_str(
                presence,
                &[
                    &["matchPresenceData", "mapId"],
                    &["matchPresenceData", "MapID"],
                    &["MapID"],
                ],
            )
        }),
        map_name: None,
        agent_id: presence.and_then(|presence| {
            first_str(
                presence,
                &[
                    &["playerPresenceData", "selectedAgent"],
                    &["playerPresenceData", "characterId"],
                    &["CharacterID"],
                ],
            )
        }),
        agent_name: None,
        score,
        rank,
        match_id: presence.and_then(|presence| {
            first_str(
                presence,
                &[
                    &["matchPresenceData", "matchId"],
                    &["matchPresenceData", "MatchID"],
                    &["MatchID"],
                ],
            )
        }),
        session_started_at: None,
        updated_at: now_timestamp(),
    }
}

async fn probe_match_phase(
    pregame: impl Future<Output = Result<Value, ValorantHttpError>>,
    coregame: impl Future<Output = Result<Value, ValorantHttpError>>,
) -> Option<PhaseMatchId> {
    // Only a successful response with a match ID establishes a live phase.
    // A timeout, auth error, or missing session must not force a menu state.
    if let Some(match_id) = pregame
        .await
        .ok()
        .and_then(|player| str_path(&player, &["MatchID"]))
        .filter(|id| !id.trim().is_empty())
    {
        return Some(PhaseMatchId {
            phase: MatchPhase::Pregame,
            match_id,
        });
    }
    let player = coregame.await.ok()?;
    let match_id = str_path(&player, &["MatchID"]).filter(|id| !id.trim().is_empty())?;
    Some(PhaseMatchId {
        phase: MatchPhase::Ingame,
        match_id,
    })
}

fn match_phase(presence: &Value) -> MatchPhase {
    let session = first_str(
        presence,
        &[
            &["matchPresenceData", "sessionLoopState"],
            &["sessionLoopState"],
            &["partyPresenceData", "sessionLoopState"],
        ],
    )
    .unwrap_or_default();
    let party_state = first_str(
        presence,
        &[
            &["partyPresenceData", "partyState"],
            &["matchPresenceData", "partyState"],
            &["partyState"],
        ],
    )
    .unwrap_or_default();
    let provisioning_flow = first_str(
        presence,
        &[
            &["matchPresenceData", "provisioningFlow"],
            &["provisioningFlow"],
        ],
    )
    .unwrap_or_default();

    let session = session.trim().to_ascii_uppercase();
    if session == "REPLAY" || provisioning_flow.to_ascii_lowercase().contains("replay") {
        return MatchPhase::Replay;
    }
    if (session == "INGAME" || session.is_empty())
        && provisioning_flow.eq_ignore_ascii_case("ShootingRange")
    {
        return MatchPhase::Range;
    }

    match session.as_str() {
        "MENUS" | ""
            if matches!(
                party_state.trim().to_ascii_uppercase().as_str(),
                "MATCHMAKING" | "IN_QUEUE" | "INQUEUE" | "SEARCHING" | "QUEUED"
            ) =>
        {
            MatchPhase::Matchmaking
        }
        "MENUS" => MatchPhase::Menus,
        "PREGAME" => MatchPhase::Pregame,
        "INGAME" => MatchPhase::Ingame,
        "REPLAY" => MatchPhase::Replay,
        _ => MatchPhase::Unknown,
    }
}

fn normalize_queue_key(queue_id: &str) -> String {
    match queue_id.to_ascii_lowercase().as_str() {
        "gungame" | "escalation" | "ggrush" => "ggteam",
        "oneforall" | "replication" => "onefa",
        "snowballfight" => "snowball",
        "teamdeathmatch" => "hurm",
        "fortcollins" => "retake",
        "dodgeball" => "knockout",
        "allrandomonesite" => "aros",
        "npev2" => "basictraining",
        "exampleplayertestbot" => "botmatch",
        queue => queue,
    }
    .to_string()
}

async fn enrich_pregame_match(
    client: &ValorantClient,
    puuid: &str,
    match_id: &str,
    snapshot: &mut LiveSnapshot,
) {
    let Ok(match_data) = client.pregame_match(match_id).await else {
        return;
    };

    let player = match_data
        .pointer("/AllyTeam/Players")
        .and_then(Value::as_array)
        .and_then(|players| {
            players
                .iter()
                .find(|player| str_path(player, &["Subject"]).as_deref() == Some(puuid))
        });

    if let Some(player) = player {
        snapshot.agent_id = str_path(player, &["CharacterID"]).or(snapshot.agent_id.take());
    }
    snapshot.teammates = crate::voice_overlay::extract_teammates(&match_data, puuid);
}

fn first_str(value: &Value, paths: &[&[&str]]) -> Option<String> {
    paths.iter().find_map(|path| str_path(value, path))
}

fn first_u32(value: &Value, paths: &[&[&str]]) -> Option<u32> {
    paths.iter().find_map(|path| {
        u32_path(value, path)
            .or_else(|| i32_path(value, path).and_then(|value| u32::try_from(value).ok()))
    })
}

#[cfg(test)]
mod tests {
    use std::{fs, time::SystemTime};

    use serde_json::json;

    use super::{
        cache_is_fresh, credential_cache_ttl, file_signature, load_cached_client_version,
        match_phase, normalize_live_snapshot, normalize_queue_key, poll_delay, rank_refresh_due,
        session_cache_ttl, store_cached_client_version, CoregameMetadata,
        CREDENTIAL_CACHE_FALLBACK_TTL, CREDENTIAL_CACHE_MAX_TTL, IDENTITY_CACHE_TTL,
    };
    use crate::riot::state::{MatchPhase, PlayerIdentity};
    use crate::riot::{
        cache::PublicCacheContext,
        local_client::{ExternalSession, ExternalSessions, LaunchConfiguration},
        valorant_client::ValorantContentCache,
    };
    use base64::{engine::general_purpose, Engine as _};

    #[test]
    fn normalizes_queue_aliases_for_frontend_presentation() {
        assert_eq!(normalize_queue_key("GUNGAME"), "ggteam");
        assert_eq!(normalize_queue_key("replication"), "onefa");
        assert_eq!(normalize_queue_key("competitive"), "competitive");
    }

    #[test]
    fn uses_nested_session_loop_state() {
        let presence = json!({
            "matchPresenceData": { "sessionLoopState": "INGAME" },
            "provisioningFlow": "ShootingRange"
        });

        assert_eq!(match_phase(&presence), MatchPhase::Range);
    }

    #[test]
    fn falls_back_to_party_presence_state() {
        let presence = json!({
            "sessionLoopState": "MENUS",
            "partyPresenceData": { "partyState": "MATCHMAKING" }
        });

        assert_eq!(match_phase(&presence), MatchPhase::Matchmaking);
    }

    #[test]
    fn recognizes_queue_variants_and_explicit_replay_or_range() {
        for state in ["IN_QUEUE", "InQueue", "INQUEUE", "SEARCHING", "QUEUED"] {
            for session in ["MENUS", ""] {
                assert_eq!(
                    match_phase(&json!({
                        "sessionLoopState": session,
                        "partyPresenceData": { "partyState": state }
                    })),
                    MatchPhase::Matchmaking
                );
            }
        }
        assert_eq!(
            match_phase(&json!({
                "partyPresenceData": { "sessionLoopState": "replay" }
            })),
            MatchPhase::Replay
        );
        assert_eq!(
            match_phase(&json!({
                "sessionLoopState": "MENUS", "provisioningFlow": "Replay"
            })),
            MatchPhase::Replay
        );
        assert_eq!(
            match_phase(&json!({ "provisioningFlow": "ShootingRange" })),
            MatchPhase::Range
        );
        assert_eq!(match_phase(&json!({})), MatchPhase::Unknown);
    }

    #[tokio::test]
    async fn phase_probe_prefers_pregame_without_polling_coregame() {
        let detected =
            super::probe_match_phase(async { Ok(json!({"MatchID": "pregame-match"})) }, async {
                panic!("coregame should not be requested during pregame")
            })
            .await
            .expect("pregame detected");
        assert_eq!(detected.phase, MatchPhase::Pregame);
        assert_eq!(detected.match_id, "pregame-match");
    }

    #[tokio::test]
    async fn phase_probe_uses_coregame_after_failure_or_incomplete_pregame() {
        for pregame in [
            Err(super::ValorantHttpError {
                message: "session unavailable".into(),
            }),
            Ok(json!({})),
            Ok(json!({"MatchID": " "})),
        ] {
            let detected = super::probe_match_phase(async { pregame }, async {
                Ok(json!({"MatchID": "live-match"}))
            })
            .await
            .expect("coregame detected");
            assert_eq!(detected.phase, MatchPhase::Ingame);
            assert_eq!(detected.match_id, "live-match");
        }
    }

    #[tokio::test]
    async fn phase_probe_does_not_invent_a_phase_on_errors_or_invalid_responses() {
        for coregame in [
            Err(super::ValorantHttpError {
                message: "request timed out".into(),
            }),
            Ok(json!({})),
            Ok(json!({"MatchID": ""})),
        ] {
            assert!(super::probe_match_phase(
                async {
                    Err(super::ValorantHttpError {
                        message: "auth expired".into(),
                    })
                },
                async { coregame },
            )
            .await
            .is_none());
        }
    }

    #[tokio::test]
    async fn cached_phase_recovery_preserves_state_on_failure_and_skips_explicit_phases() {
        let mut source = super::PollingEventSource::new(ValorantContentCache::default());
        // Invalid headers make any unintended network attempt fail locally.
        let client = super::ValorantClient::from_http_client(
            reqwest::Client::new(),
            "ap".into(),
            "ap".into(),
            crate::riot::local_client::EntitlementsToken {
                access_token: "\n".into(),
                entitlements_token: "\n".into(),
            },
            None,
        );
        for phase in [
            MatchPhase::Unknown,
            MatchPhase::Menus,
            MatchPhase::Matchmaking,
        ] {
            for detected in [
                None,
                Some(super::PhaseMatchId {
                    phase: MatchPhase::Pregame,
                    match_id: "recovered-match".into(),
                }),
            ] {
                let mut snapshot =
                    normalize_live_snapshot(None, PlayerIdentity::default(), None, None, None);
                snapshot.phase = phase.clone();
                source.phase_probe = Some(super::PhaseProbe {
                    reported_phase: phase.clone(),
                    fetched_at: std::time::Instant::now(),
                    detected: detected.clone(),
                });
                source.recover_phase(&client, "player", &mut snapshot).await;
                assert_eq!(
                    snapshot.phase,
                    detected
                        .as_ref()
                        .map(|d| d.phase.clone())
                        .unwrap_or(phase.clone())
                );
                assert_eq!(snapshot.match_id, detected.map(|d| d.match_id));
            }
        }
        for phase in [
            MatchPhase::Replay,
            MatchPhase::Range,
            MatchPhase::Pregame,
            MatchPhase::Ingame,
        ] {
            let mut snapshot =
                normalize_live_snapshot(None, PlayerIdentity::default(), None, None, None);
            snapshot.phase = phase;
            let before = snapshot.clone();
            source.recover_phase(&client, "player", &mut snapshot).await;
            assert_eq!(snapshot, before);
            assert!(source.phase_probe.is_none());
        }
        for (reported_phase, age) in [
            (MatchPhase::Unknown, super::PHASE_PROBE_TTL),
            (MatchPhase::Menus, std::time::Duration::ZERO),
        ] {
            let mut snapshot =
                normalize_live_snapshot(None, PlayerIdentity::default(), None, None, None);
            snapshot.phase = MatchPhase::Unknown;
            source.phase_probe = Some(super::PhaseProbe {
                reported_phase,
                fetched_at: std::time::Instant::now() - age,
                detected: Some(super::PhaseMatchId {
                    phase: MatchPhase::Pregame,
                    match_id: "stale-match".into(),
                }),
            });
            // Expired or mismatched cache entries must be probed again. The
            // invalid headers fail both requests without changing the phase.
            source.recover_phase(&client, "player", &mut snapshot).await;
            assert_eq!(snapshot.phase, MatchPhase::Unknown);
            assert!(snapshot.match_id.is_none());
            assert!(source.phase_probe.as_ref().unwrap().detected.is_none());
        }
    }

    #[test]
    fn recovered_coregame_range_is_identified_from_map_metadata() {
        for map in [
            "/Game/Maps/Poveglia/Range/Range",
            "/Game/Maps/Poveglia/Range",
            "/Game/Maps/PovegliaV2/RangeV2",
        ] {
            let mut snapshot =
                normalize_live_snapshot(None, PlayerIdentity::default(), None, None, None);
            snapshot.phase = MatchPhase::Ingame;
            CoregameMetadata::from_response("range-match", "player", &json!({"MapID": map}))
                .apply(&mut snapshot);
            assert_eq!(snapshot.phase, MatchPhase::Range);
        }
    }

    #[test]
    fn custom_game_setup_overrides_stale_queue_id() {
        let presence = json!({
            "sessionLoopState": "MENUS",
            "isIdle": true,
            "partyPresenceData": {
                "partyState": "CUSTOM_GAME_SETUP",
                "queueId": "deathmatch"
            }
        });

        let snapshot = normalize_live_snapshot(
            Some(&presence),
            PlayerIdentity::default(),
            Some("ap".to_string()),
            Some("ap".to_string()),
            None,
        );

        assert_eq!(snapshot.queue_id.as_deref(), Some("custom"));
        assert_eq!(snapshot.queue_key.as_deref(), Some("custom"));
    }

    #[test]
    fn normalizes_party_and_score_fields() {
        let presence = json!({
            "sessionLoopState": "INGAME",
            "matchPresenceData": { "matchId": "live-match" },
            "partySize": 2,
            "maxPartySize": 5,
            "partyAccessibility": "CLOSED",
            "partyOwnerMatchScoreAllyTeam": 7,
            "partyOwnerMatchScoreEnemyTeam": 4
        });

        let snapshot = normalize_live_snapshot(
            Some(&presence),
            PlayerIdentity::default(),
            Some("ap".to_string()),
            Some("ap".to_string()),
            None,
        );

        assert_eq!(snapshot.party.size, Some(2));
        assert_eq!(snapshot.match_id.as_deref(), Some("live-match"));
        assert_eq!(snapshot.score.expect("score").ally, 7);
    }

    #[test]
    fn reads_live_score_from_party_presence_without_mixing_sources() {
        let presence = json!({
            "matchPresenceData": {
                "sessionLoopState": "INGAME",
                "gameScoreType": "Rounds",
                "partyOwnerMatchScoreAllyTeam": 0
            },
            "partyPresenceData": {
                "partyOwnerMatchScoreAllyTeam": 12,
                "partyOwnerMatchScoreEnemyTeam": 5
            }
        });
        let snapshot =
            normalize_live_snapshot(Some(&presence), PlayerIdentity::default(), None, None, None);
        assert_eq!(snapshot.phase, MatchPhase::Ingame);
        let score = snapshot.score.expect("party presence score");
        assert_eq!((score.ally, score.enemy), (12, 5));
    }

    #[test]
    fn treats_capitalized_away_chat_state_as_idle() {
        let presence = json!({
            "chatState": "Away",
            "isIdle": false,
            "isValid": true
        });

        let snapshot = normalize_live_snapshot(
            Some(&presence),
            PlayerIdentity::default(),
            Some("ap".to_string()),
            Some("ap".to_string()),
            None,
        );

        assert!(snapshot.is_idle);
    }

    #[test]
    fn detects_replay_phase() {
        let presence = json!({
            "matchPresenceData": {
                "sessionLoopState": "REPLAY",
                "queueId": "competitive"
            },
            "partyPresenceData": {
                "partyState": "CUSTOM_GAME_SETUP"
            }
        });

        let snapshot = normalize_live_snapshot(
            Some(&presence),
            PlayerIdentity::default(),
            Some("ap".to_string()),
            Some("ap".to_string()),
            None,
        );

        assert_eq!(snapshot.phase, MatchPhase::Replay);
        assert_eq!(snapshot.map_id, None);
    }

    #[test]
    fn normalizes_selected_agent_from_presence() {
        let presence = json!({
            "sessionLoopState": "PREGAME",
            "playerPresenceData": { "selectedAgent": "agent-from-presence" },
            "matchPresenceData": { "matchId": "pregame-match" }
        });
        let snapshot = normalize_live_snapshot(
            Some(&presence),
            PlayerIdentity::default(),
            Some("ap".to_string()),
            Some("ap".to_string()),
            None,
        );

        assert_eq!(snapshot.phase, MatchPhase::Pregame);
        assert_eq!(snapshot.agent_id.as_deref(), Some("agent-from-presence"));
        assert_eq!(snapshot.match_id.as_deref(), Some("pregame-match"));
    }

    #[tokio::test]
    #[ignore = "requires a live VALORANT Range session with Hush selected using F2"]
    async fn live_range_reports_hush_after_f2_switch() {
        let mut source = super::PollingEventSource::new(ValorantContentCache::default());
        for _ in 0..2 {
            let result = source.poll_once().await;
            let snapshot = result.live_snapshot.expect("live Range snapshot");
            assert_eq!(snapshot.phase, MatchPhase::Range);
            assert_eq!(snapshot.agent_name.as_deref(), Some("Hush"));
            assert_eq!(
                snapshot.agent_id.as_deref(),
                Some("ddd5a15c-4fbe-42fa-3789-11a55ca5ee04")
            );
            let own_player = snapshot
                .teammates
                .iter()
                .find(|player| player.is_self)
                .expect("local Range player");
            assert_eq!(own_player.agent_id, snapshot.agent_id);
            println!("Range agent: Hush; local teammate agent: Hush");
        }
    }

    #[test]
    fn lockfile_signature_changes_when_contents_change() {
        let path = std::env::temp_dir().join(format!(
            "radianite-lockfile-signature-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .expect("clock should be valid")
                .as_nanos()
        ));
        fs::write(&path, "short").expect("fixture should be written");
        let before = file_signature(&path).expect("signature should load");

        fs::write(&path, "a longer lockfile fixture").expect("fixture should change");
        let after = file_signature(&path).expect("signature should reload");
        fs::remove_file(path).expect("fixture should be removed");

        assert_ne!(before, after);
    }

    #[test]
    fn session_cache_is_longer_while_valorant_is_present() {
        let riot_only = ExternalSessions::new();
        assert_eq!(
            session_cache_ttl(&riot_only),
            std::time::Duration::from_secs(3)
        );

        let mut valorant = ExternalSessions::new();
        valorant.insert(
            "valorant".to_string(),
            ExternalSession {
                product_id: Some("VALORANT".to_string()),
                launch_configuration: None,
            },
        );
        assert_eq!(
            session_cache_ttl(&valorant),
            std::time::Duration::from_secs(10)
        );
    }

    #[test]
    fn affinity_is_stable_for_the_active_valorant_session() {
        let mut source = super::PollingEventSource::new(ValorantContentCache::default());
        let mut sessions = ExternalSessions::new();
        sessions.insert(
            "valorant".to_string(),
            ExternalSession {
                product_id: Some("valorant".to_string()),
                launch_configuration: Some(LaunchConfiguration {
                    arguments: vec!["-ares-deployment=ap".to_string()],
                }),
            },
        );
        assert_eq!(source.affinity_for(&sessions).0.as_deref(), Some("ap"));

        sessions
            .get_mut("valorant")
            .expect("session")
            .launch_configuration = Some(LaunchConfiguration {
            arguments: vec!["-ares-deployment=eu".to_string()],
        });
        assert_eq!(source.affinity_for(&sessions).0.as_deref(), Some("ap"));

        source.cached_affinity = None;
        assert_eq!(source.affinity_for(&sessions).0.as_deref(), Some("eu"));
    }

    #[test]
    fn identity_cache_expires_at_five_minutes() {
        let fetched_at = std::time::Instant::now();
        assert!(cache_is_fresh(
            fetched_at,
            fetched_at + IDENTITY_CACHE_TTL - std::time::Duration::from_secs(1),
            IDENTITY_CACHE_TTL
        ));
        assert!(!cache_is_fresh(
            fetched_at,
            fetched_at + IDENTITY_CACHE_TTL,
            IDENTITY_CACHE_TTL
        ));
    }

    #[test]
    fn credential_cache_respects_jwt_expiry_and_maximum() {
        let payload = general_purpose::URL_SAFE_NO_PAD.encode(br#"{"exp":1300}"#);
        let token = format!("header.{payload}.signature");
        assert_eq!(
            credential_cache_ttl(&token, 1_000),
            std::time::Duration::from_secs(240)
        );

        let payload = general_purpose::URL_SAFE_NO_PAD.encode(br#"{"exp":9999}"#);
        let token = format!("header.{payload}.signature");
        assert_eq!(
            credential_cache_ttl(&token, 1_000),
            CREDENTIAL_CACHE_MAX_TTL
        );
        assert_eq!(
            credential_cache_ttl("not-a-jwt", 1_000),
            CREDENTIAL_CACHE_FALLBACK_TTL
        );
    }

    #[test]
    fn poll_delay_keeps_live_phases_fast_and_idle_states_slow() {
        use crate::riot::state::CoreStatusKind;

        assert_eq!(
            poll_delay(&CoreStatusKind::ValorantReady, Some(&MatchPhase::Ingame)),
            std::time::Duration::from_secs(2)
        );
        assert_eq!(
            poll_delay(&CoreStatusKind::ValorantReady, Some(&MatchPhase::Menus)),
            std::time::Duration::from_secs(3)
        );
        assert_eq!(
            poll_delay(&CoreStatusKind::RiotClientClosed, None),
            std::time::Duration::from_secs(5)
        );
    }

    #[test]
    fn extracts_immutable_coregame_metadata_for_the_local_player() {
        let response = json!({
            "MapID": "/Game/Maps/Ascent/Ascent",
            "Players": [
                { "Subject": "other", "CharacterID": "other-agent" },
                { "Subject": "self", "CharacterID": "self-agent" }
            ]
        });

        let metadata = CoregameMetadata::from_response("match-1", "self", &response);
        assert_eq!(metadata.match_id, "match-1");
        assert_eq!(metadata.map_id.as_deref(), Some("/Game/Maps/Ascent/Ascent"));
        assert_eq!(metadata.agent_id.as_deref(), Some("self-agent"));
    }

    #[test]
    fn rank_refreshes_after_match_but_not_during_it() {
        let fetched_at = std::time::Instant::now();
        assert!(!rank_refresh_due(
            Some(&MatchPhase::Ingame),
            &MatchPhase::Ingame,
            Some(fetched_at),
            fetched_at + std::time::Duration::from_secs(600)
        ));
        assert!(rank_refresh_due(
            Some(&MatchPhase::Ingame),
            &MatchPhase::Menus,
            Some(fetched_at),
            fetched_at + std::time::Duration::from_secs(1)
        ));
        assert!(rank_refresh_due(
            Some(&MatchPhase::Menus),
            &MatchPhase::Menus,
            Some(fetched_at),
            fetched_at + std::time::Duration::from_secs(300)
        ));
    }

    #[test]
    fn auth_context_stores_identity_and_credentials_independently() {
        use crate::riot::local_client::{ChatSession, EntitlementsToken};

        let mut source = super::PollingEventSource::new(ValorantContentCache::default());
        source.store_identity(ChatSession {
            puuid: Some("player".to_string()),
            game_name: Some("Name".to_string()),
            game_tag: Some("Tag".to_string()),
        });
        source.store_credentials(EntitlementsToken {
            access_token: "not-a-jwt".to_string(),
            entitlements_token: "entitlement".to_string(),
        });

        assert_eq!(
            source
                .cached_identity
                .as_ref()
                .and_then(|cached| cached.value.puuid.as_deref()),
            Some("player")
        );
        assert_eq!(
            source
                .cached_credentials
                .as_ref()
                .map(|cached| cached.value.entitlements_token.as_str()),
            Some("entitlement")
        );
    }

    #[test]
    fn client_version_disk_cache_expires_and_invalidates_on_app_update() {
        let root = std::env::temp_dir().join(format!(
            "radianite-version-cache-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .expect("clock should be valid")
                .as_nanos()
        ));
        let context = PublicCacheContext::new(root.clone(), "1.0.0".to_string());
        store_cached_client_version(&context, "release-1", 1_000).expect("cache should write");

        assert_eq!(
            load_cached_client_version(&context, 1_001).as_deref(),
            Some("release-1")
        );
        let updated = PublicCacheContext::new(root.clone(), "2.0.0".to_string());
        assert!(load_cached_client_version(&updated, 1_001).is_none());
        assert!(load_cached_client_version(&context, 1_000 + 12 * 60 * 60).is_none());

        fs::remove_dir_all(root).expect("cache fixture should be removed");
    }
}
