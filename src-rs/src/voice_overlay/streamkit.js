// This runs in the dedicated StreamKit webview. The widget still drives speaking state.
;(() => {
  const layout = document.createElement("style")
  layout.textContent = `
    html, body { background: transparent !important; margin: 0; }
    .voice_container { box-sizing: border-box; height: 100vh; display: flex; flex-direction: column; padding: 4px; }
    [data-radianite-position$="-center"] .voice_container { justify-content: center; }
    [data-radianite-position^="bottom"] .voice_container { justify-content: flex-end; }
    [data-radianite-position$="-right"] .voice_container,
    [data-radianite-position="right-center"] .voice_container { align-items: flex-end; }
    .voice_state .voice_username > span {
      background-color: rgba(30, 33, 36, 0.72) !important;
      border-radius: 999px;
      padding: 3px 8px;
      opacity: 0.65;
      transition: opacity 120ms ease, background-color 120ms ease;
    }
    .voice_state.wrapper_speaking .voice_username > span {
      background-color: rgba(30, 33, 36, 0.88) !important;
      opacity: 1;
    }
  `
  const appearance = document.createElement("style")
  const installStyles = () => document.head.append(layout, appearance)
  if (document.head) installStyles()
  else
    document.addEventListener("DOMContentLoaded", installStyles, { once: true })

  let styled = false
  window.radianiteStreamKit = {
    read(position) {
      document.documentElement.dataset.radianitePosition = position
      const participants = []
      for (const row of document.querySelectorAll(
        ".voice_state[data-userid]",
      )) {
        if (participants.length >= 100) break
        const id = row.dataset.userid
        if (!/^\d{1,20}$/.test(id)) continue
        participants.push({
          id,
          name:
            row
              .querySelector(".voice_username")
              ?.textContent.trim()
              .slice(0, 100) || id,
          speaking: row.classList.contains("wrapper_speaking"),
          owner: row.classList.contains("is_widget_owner"),
        })
      }
      return { participants, styled }
    },
    setAppearance(images, agentNames) {
      const portraits = Object.entries(images)
        .filter(
          ([id, image]) =>
            /^\d{1,20}$/.test(id) &&
            /^data:image\/png;base64,[A-Za-z0-9+/=]+$/.test(image),
        )
        .map(
          ([id, image]) =>
            `.voice_state[data-userid="${id}"] > img.voice_avatar { content: url("${image}"); object-fit: contain; background-color: #1e2124; }`,
        )
      // Generated content leaves the original Discord name intact for matching.
      const labels = Object.entries(agentNames)
        .filter(([id, name]) => /^\d{1,20}$/.test(id) && name)
        .map(
          ([id, name]) =>
            `.voice_state[data-userid="${id}"] .voice_username > span::after { content: " (${CSS.escape(name)})"; }`,
        )
      appearance.textContent = [...portraits, ...labels].join("\n")
      styled = true
    },
  }
})()
