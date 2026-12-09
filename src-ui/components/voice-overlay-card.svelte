<script lang="ts">
  import { onMount } from "svelte"
  import { invoke } from "@tauri-apps/api/core"
  import DiscordIcon from "@/components/discord-icon.svelte"
  import Panel from "@/components/panel.svelte"
  import { Button } from "@/components/ui/button"
  import * as Dialog from "@/components/ui/dialog"
  import * as Select from "@/components/ui/select"
  import { locale } from "@/lib/locale.svelte"

  interface VoiceView {
    url: string | null
    channel?: { server: string; channel: string } | null
    visible: boolean
    participants: { id: string; name: string; speaking: boolean }[]
    teammates: { id: string; name: string | null }[]
    mappings: Record<string, string>
  }

  let view = $state<VoiceView | null>(null)
  let url = $state("")
  let setupOpen = $state(false)
  let setupError = $state("")
  let busy = $state(false)
  let error = $state("")
  let alive = true
  const channelName = $derived(
    [view?.channel?.server, view?.channel?.channel].filter(Boolean).join(" / "),
  )

  async function refresh() {
    const next = await invoke<VoiceView>("streamkit_get_status")
    if (!alive) return
    view = next
  }

  onMount(() => {
    let timer: ReturnType<typeof setTimeout>
    async function poll() {
      try {
        await refresh()
      } catch (err) {
        if (alive) error = String(err)
      }
      if (alive) timer = setTimeout(poll, 1000)
    }
    void poll()
    return () => {
      alive = false
      clearTimeout(timer)
    }
  })

  async function runAction(run: () => Promise<unknown>) {
    busy = true
    error = ""
    try {
      await run()
      await refresh()
    } catch (err) {
      error = String(err)
    } finally {
      busy = false
    }
  }

  function openSetup() {
    url = view?.url ?? ""
    setupError = ""
  }

  async function showFromSetup() {
    busy = true
    setupError = ""
    error = ""
    try {
      await invoke<string>("streamkit_show", { url })
      setupOpen = false
      await refresh()
    } catch (err) {
      if (setupOpen) setupError = String(err)
      else error = String(err)
    } finally {
      busy = false
    }
  }
</script>

<Dialog.Root bind:open={setupOpen}>
  <Panel
    title={locale.t("voice.streamKitTitle")}
    class="[&>div:last-child]:flex-1"
  >
    {#snippet icon()}<DiscordIcon />{/snippet}
    <div class="flex h-full flex-col gap-2">
      {#if view?.visible}
        <div
          class="flex items-center gap-2 text-xs text-muted-foreground"
          role="status"
        >
          <span class="size-2 shrink-0 rounded-full bg-success"></span>
          {locale.t("voice.streamKitVisible")}
        </div>
      {:else}
        <div
          class="flex flex-1 items-center gap-3 rounded-md bg-muted/35 p-3"
          role="status"
        >
          <span
            class="flex size-9 shrink-0 items-center justify-center rounded-md bg-muted text-muted-foreground"
          >
            <DiscordIcon />
          </span>
          <div class="min-w-0 space-y-0.5">
            <p class="text-xs font-medium">
              {locale.t(
                view?.url ? "voice.streamKitReady" : "voice.streamKitEmpty",
              )}
            </p>
            <p class="text-xs leading-relaxed text-muted-foreground">
              {locale.t(
                view?.url
                  ? "voice.streamKitHiddenHint"
                  : "voice.streamKitSetupHint",
              )}
            </p>
          </div>
        </div>
      {/if}
      {#if channelName}
        <p class="truncate text-xs text-muted-foreground" title={channelName}>
          {channelName}
        </p>
      {/if}
      {#if error}<p class="text-sm text-destructive" role="alert">
          {error}
        </p>{/if}
      {#if view?.visible && view.participants.length === 0}
        <p class="text-xs text-muted-foreground" role="status">
          {locale.t("voice.streamKitWaiting")}
        </p>
      {/if}
      {#if view?.visible && view.participants.length > 0}
        <p class="text-xs text-muted-foreground">
          {locale.t("voice.streamKitMapping")}
        </p>
        <div class="grid max-h-24 gap-1.5 overflow-y-auto">
          {#each view.participants as user (user.id)}
            {@const mappedId = view.mappings[user.id]}
            {@const mappedPlayer = view.teammates.find(
              (player) => player.id === mappedId,
            )}
            <div class="flex min-w-0 items-center gap-2 py-0.5">
              <span
                class="size-2 shrink-0 rounded-full"
                class:bg-success={user.speaking}
                class:bg-muted-foreground={!user.speaking}
              ></span>
              <span class="min-w-0 flex-1 truncate text-sm">{user.name}</span>
              <Select.Root
                type="single"
                value={mappedId || "automatic"}
                disabled={busy}
                onValueChange={(next) => {
                  if (!next || next === (mappedId || "automatic")) return
                  void runAction(() =>
                    invoke("voice_set_mapping", {
                      discordId: user.id,
                      playerId: next === "automatic" ? null : next,
                    }),
                  )
                }}
              >
                <Select.Trigger
                  size="sm"
                  class="min-w-0 max-w-[55%]"
                  aria-label={locale.t("voice.matchPlayer", {
                    name: user.name,
                  })}
                >
                  <span
                    data-slot="select-value"
                    class="flex-1 truncate text-start"
                  >
                    {mappedId
                      ? mappedPlayer
                        ? mappedPlayer.name || mappedPlayer.id
                        : locale.t("voice.savedPlayer")
                      : locale.t("voice.automatic")}
                  </span>
                </Select.Trigger>
                <Select.Content align="end">
                  <Select.Group>
                    <Select.Item value="automatic"
                      >{locale.t("voice.automatic")}</Select.Item
                    >
                    {#if mappedId && !mappedPlayer}
                      <Select.Item value={mappedId}
                        >{locale.t("voice.savedPlayer")}</Select.Item
                      >
                    {/if}
                    {#each view.teammates as player (player.id)}
                      <Select.Item value={player.id}
                        >{player.name || player.id}</Select.Item
                      >
                    {/each}
                  </Select.Group>
                </Select.Content>
              </Select.Root>
            </div>
          {/each}
        </div>
      {/if}
      <div class="mt-auto flex flex-wrap gap-1.5 pt-2">
        <Button
          variant={view?.url ? "outline" : "secondary"}
          size="sm"
          disabled={busy}
          onclick={() => runAction(() => invoke("streamkit_open_setup"))}
          >{locale.t("voice.streamKitOpen")}</Button
        >
        <Dialog.Trigger onclick={openSetup}>
          {#snippet child({ props })}
            <Button
              {...props}
              variant="ghost"
              size="sm"
              disabled={busy || !view}
            >
              {locale.t("voice.streamKitChangeLink")}
            </Button>
          {/snippet}
        </Dialog.Trigger>
        {#if view?.url}
          {@const savedUrl = view.url}
          <Button
            variant="outline"
            size="sm"
            disabled={busy}
            onclick={() =>
              runAction(() =>
                view?.visible
                  ? invoke("streamkit_hide")
                  : invoke("streamkit_show", { url: savedUrl }),
              )}
          >
            {locale.t(
              view.visible ? "voice.hideOnScreen" : "voice.showOnScreen",
            )}
          </Button>
        {/if}
      </div>
    </div>
  </Panel>
  <Dialog.Content
    class="sm:max-w-md"
    showCloseButton={!busy}
    escapeKeydownBehavior={busy ? "ignore" : "close"}
    interactOutsideBehavior={busy ? "ignore" : "close"}
  >
    <Dialog.Header class="pe-8">
      <Dialog.Title>{locale.t("voice.streamKitSetup")}</Dialog.Title>
      <Dialog.Description
        >{locale.t("voice.streamKitInstructions")}</Dialog.Description
      >
    </Dialog.Header>
    <form
      class="flex flex-col gap-4"
      onsubmit={(event) => {
        event.preventDefault()
        void showFromSetup()
      }}
    >
      <label class="flex flex-col gap-1.5 text-xs font-medium">
        {locale.t("voice.streamKitLink")}
        <input
          type="url"
          dir="ltr"
          class="h-9 w-full rounded-md border border-input bg-background px-3 text-xs outline-none focus-visible:ring-2 focus-visible:ring-ring"
          placeholder="https://streamkit.discord.com/overlay/voice/…"
          bind:value={url}
          disabled={busy}
          required
        />
      </label>
      {#if setupError}<p class="text-xs text-destructive" role="alert">
          {setupError}
        </p>{/if}
      <div class="flex justify-end">
        <Button type="submit" size="sm" disabled={busy || !url.trim()}
          >{locale.t("voice.streamKitSaveShow")}</Button
        >
      </div>
    </form>
  </Dialog.Content>
</Dialog.Root>
