<script lang="ts">
  import { onMount } from "svelte"
  import { invoke } from "@tauri-apps/api/core"
  import IconCheck from "@solar-icons/svelte/bold/check"
  import { locale } from "@/lib/locale.svelte"

  const positions = [
    { id: "top-left", key: "topLeft" },
    { id: "top-right", key: "topRight" },
    { id: "left-center", key: "leftCenter" },
    { id: "right-center", key: "rightCenter" },
    { id: "bottom-left", key: "bottomLeft" },
    { id: "bottom-right", key: "bottomRight" },
  ] as const
  type Position = (typeof positions)[number]["id"]
  let selected = $state<Position>("left-center")
  let loaded = $state(false)
  let saving = $state(false)
  let error = $state("")

  onMount(() => {
    void invoke<Position>("voice_get_screen_position")
      .then((position) => {
        selected = position
        loaded = true
      })
      .catch((err) => (error = String(err)))
  })

  async function select(position: Position) {
    if (saving || selected === position) return
    const previous = selected
    selected = position
    saving = true
    error = ""
    try {
      await invoke("voice_set_screen_position", { position })
    } catch (err) {
      selected = previous
      error = String(err)
    } finally {
      saving = false
    }
  }
</script>

<section class="flex flex-col gap-5">
  <div>
    <h3 class="text-sm font-medium">{locale.t("voice.positionTitle")}</h3>
    <p class="mt-1 text-xs leading-relaxed text-muted-foreground">
      {locale.t("voice.positionDescription")}
    </p>
  </div>

  <fieldset disabled={!loaded || saving} class="grid min-w-0 grid-cols-2 gap-2">
    <legend class="sr-only">{locale.t("voice.positionTitle")}</legend>
    {#each positions as position (position.id)}
      <label
        class="relative flex min-h-10 min-w-0 cursor-pointer items-center justify-between gap-2 rounded-md border border-transparent bg-background/40 px-3 py-2.5 text-xs font-medium text-muted-foreground hover:bg-muted/50 has-[:checked]:border-border has-[:checked]:bg-sidebar-accent has-[:checked]:text-foreground has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-ring has-[:disabled]:cursor-wait"
      >
        <input
          class="absolute inset-0 size-full cursor-inherit opacity-0"
          type="radio"
          name="voice-overlay-position"
          value={position.id}
          checked={selected === position.id}
          onchange={() => select(position.id)}
        />
        <span class="pointer-events-none"
          >{locale.t(`voice.positions.${position.key}`)}</span
        >
        {#if loaded && selected === position.id}
          <IconCheck
            class="pointer-events-none size-3.5 shrink-0"
            aria-hidden="true"
          />
        {/if}
      </label>
    {/each}
  </fieldset>

  {#if error}<p class="text-xs text-destructive" role="alert">{error}</p>{/if}
  <p class="text-xs leading-relaxed text-muted-foreground">
    {locale.t("voice.positionHint")}
  </p>
</section>
