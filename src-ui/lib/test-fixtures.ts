import { mockIPC, mockWindows } from "@tauri-apps/api/mocks"
import { resolveLocale } from "@/lib/i18n"

import type {
  AppSnapshot,
  CoreStatus,
  LiveSnapshot,
  RpcStatus,
  Settings,
  ValorantPresentation,
} from "@/lib/types"

const query = new URLSearchParams(location.search)
const fixture = query.get("fixture") ?? "disconnected"
const isHush = query.get("agent") === "hush"
const agentId = isHush ? "ddd5a15c-4fbe-42fa-3789-11a55ca5ee04" : "jett"
const agentName = isHush ? "Hush" : "Jett"
const hushIconUrl = `https://media.valorant-api.com/agents/${agentId}/displayicon.png`

const settings: Settings = {
  runAtBoot: false,
  automaticUpdateChecks: false,
  reduceMotion: false,
  interfaceScale: "default",
  rememberWindowState: false,
  lowResourceMode: true,
  enableRpcOnStart: true,
  rpcHideRank: false,
  rpcHideParty: false,
  rpcHideElapsed: false,
  overlayTheme: "nightfall",
  overlayHideDetails: false,
  uiLocale: "en-US",
  rpcLocale: "en-US",
}

const status = (kind: CoreStatus["kind"], monitored = true): CoreStatus => ({
  kind,
  monitored,
  message: {
    key: `status.message.${kind === "valorantReady" ? "valorantReady" : "riotClientClosed"}`,
  },
  updatedAt: "2026-01-15T12:00:00.000Z",
})

const liveSnapshot = (phase: LiveSnapshot["phase"]): LiveSnapshot => ({
  phase,
  player: { puuidPresent: true, gameName: "Radianite", gameTag: "DEV" },
  region: "na",
  shard: "na",
  queueId: "competitive",
  queueKey: "competitive",
  party: { state: "DEFAULT", size: 3, maxSize: 5, accessibility: "OPEN" },
  mapId: "Ascent",
  mapName: "Ascent",
  agentId,
  agentName,
  score: phase === "ingame" ? { ally: 8, enemy: 6 } : null,
  rank: { tier: 18, tierName: "Diamond 3", rankedRating: 72 },
  matchId: "fixture-match",
  sessionStartedAt: "2026-01-15T11:45:00.000Z",
  updatedAt: "2026-01-15T12:00:00.000Z",
})

const phase =
  fixture === "live"
    ? "ingame"
    : fixture === "pregame"
      ? "pregame"
      : fixture === "matchmaking"
        ? "matchmaking"
        : fixture === "menus"
          ? "menus"
          : null
const snapshot = phase ? liveSnapshot(phase) : null
const coreStatus = phase
  ? status("valorantReady")
  : status("riotClientClosed", false)
const rpcStatus: RpcStatus = {
  enabled: true,
  connected: Boolean(snapshot),
  configured: true,
  locale: "en-US",
  message: { key: snapshot ? "status.rpc.connected" : "status.rpc.ready" },
  preview: snapshot
    ? {
        name: "VALORANT",
        details: "Competitive",
        state: "Ascent",
        largeImageUrl: isHush && phase === "pregame" ? hushIconUrl : null,
        smallImageUrl: isHush && phase === "ingame" ? hushIconUrl : null,
        startedAt: 1_768_478_400_000,
      }
    : null,
  updatedAt: "2026-01-15T12:00:00.000Z",
}

const appSnapshot: AppSnapshot = {
  diagnostics: {
    status: coreStatus,
    riotInstallsJsonExists: Boolean(snapshot),
    lockfileExists: Boolean(snapshot),
    lockfilePortPresent: Boolean(snapshot),
    localApiReady: Boolean(snapshot),
    sessionProductIds: snapshot ? ["valorant"] : [],
    valorantSessionPresent: Boolean(snapshot),
    region: snapshot?.region,
    shard: snapshot?.shard,
    clientVersion: snapshot ? "release-10.01" : null,
    puuidPresent: Boolean(snapshot),
    gameName: snapshot?.player.gameName,
    gameTag: snapshot?.player.gameTag,
    accessTokenReady: Boolean(snapshot),
    entitlementTokenReady: Boolean(snapshot),
    updatedAt: "2026-01-15T12:00:00.000Z",
  },
  liveSnapshot: snapshot,
  rpcStatus,
  overlayStatus: {
    enabled: true,
    url: "http://127.0.0.1:3030/overlay",
    port: 3030,
    message: { key: "status.overlay.running" },
    updatedAt: "2026-01-15T12:00:00.000Z",
  },
}

const presentation: ValorantPresentation = {
  agentName,
  agentIconUrl: isHush ? hushIconUrl : null,
  agentPortraitUrl: isHush
    ? `https://media.valorant-api.com/agents/${agentId}/fullportrait.png`
    : null,
  mapName: "Ascent",
  rankName: "Diamond 3",
}

export function installTestFixture() {
  const streamKit = {
    url: null as string | null,
    visible: false,
  }
  const voice = {
    teammates: [
      { id: "fixture-player", name: "Alex#1234", agentId: null, isSelf: false },
    ],
    mappings: {} as Record<string, string>,
    screenPosition: "left-center",
  }
  mockWindows("main")
  mockIPC(
    async (command, payload) => {
      if (fixture === "startup" && command === "settings_initialize") {
        return new Promise(() => undefined)
      }
      switch (command) {
        case "streamkit_open_setup":
          return null
        case "streamkit_get_status":
          return {
            ...streamKit,
            participants: streamKit.visible
              ? [{ id: "123", name: "Alex", speaking: true }]
              : [],
            teammates: voice.teammates,
            mappings: voice.mappings,
          }
        case "streamkit_show": {
          const { url } = payload as { url: string }
          if (
            !/^https:\/\/streamkit\.discord\.com\/overlay\/voice\/\d+\/\d+(?:\?|$)/.test(
              url,
            )
          )
            throw new Error(
              "Paste an official Discord StreamKit voice widget link.",
            )
          streamKit.url = url
          streamKit.visible = true
          return url
        }
        case "streamkit_hide":
          streamKit.visible = false
          return null
        case "voice_get_screen_position":
          return voice.screenPosition
        case "voice_set_screen_position":
          voice.screenPosition = (payload as { position: string }).position
          return null
        case "voice_set_mapping": {
          const { discordId, playerId } = payload as {
            discordId: string
            playerId: string | null
          }
          if (playerId) voice.mappings[discordId] = playerId
          else delete voice.mappings[discordId]
          return null
        }
        case "plugin:app|version":
          return "0.1.6"
        case "settings_initialize":
          return { settings, rpcStatus, resolvedUiLocale: settings.uiLocale }
        case "settings_set":
          Object.assign(settings, (payload as { settings: Settings }).settings)
          return {
            settings,
            rpcStatus,
            resolvedUiLocale: resolveLocale([settings.uiLocale], "ui"),
          }
        case "riot_start_monitor":
        case "riot_stop_monitor":
          coreStatus.monitored = command === "riot_start_monitor"
          return coreStatus
        case "app_support_report":
          return JSON.stringify({
            appVersion: "0.1.6",
            os: "windows",
            architecture: "x86_64",
            status: coreStatus.kind,
            monitoring: coreStatus.monitored,
          })
        case "app_get_snapshot":
          return appSnapshot
        case "valorant_get_presentation":
          return presentation
        case "discord_rpc_set_enabled":
          rpcStatus.enabled = (payload as { enabled: boolean }).enabled
          rpcStatus.connected = rpcStatus.enabled && Boolean(snapshot)
          return rpcStatus
        case "plugin:updater|check":
          return {
            rid: 1,
            currentVersion: "0.1.6",
            version: "0.2.0",
            date: "2026-01-15 12:00:00 UTC",
            body: "## Highlights\n\n- Faster startup\n- Improved live match details",
            rawJson: {},
          }
        default:
          return null
      }
    },
    { shouldMockEvents: true },
  )
}
