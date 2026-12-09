// Read the generated widget link from Discord's setup form after confirmation.
;(() => {
  let started = false
  let selectedVoice = false
  let defaultedAvatarSize = false
  let submitting = false
  const button = document.createElement("button")
  button.type = "button"
  button.textContent = "Use this channel in Radianite"
  button.style.cssText =
    "display:block;margin:12px auto;padding:8px 14px;border-radius:6px;color:white;background:#4752c4;"
  const error = document.createElement("p")
  error.setAttribute("role", "alert")
  const consentHint = document.createElement("p")
  consentHint.textContent =
    "If Discord is asking you to authorize StreamKit, approve it in Discord Desktop, then return here. If no prompt appears, make sure Discord Desktop is open and reopen this window."
  function voiceLink() {
    return [...document.querySelectorAll('input[type="text"][readonly]')].find(
      (input) =>
        /^https:\/\/streamkit\.discord\.com\/overlay\/voice\/\d+\/\d+(?:[?#].*)?$/.test(
          input.value,
        ),
    )
  }

  function fieldFor(label) {
    return [...document.querySelectorAll("label")].find(
      (element) => element.textContent.trim() === label,
    )?.parentElement
  }

  function selectedName(label) {
    return (
      fieldFor(label)
        .querySelector('[class*="singleValue"]')
        ?.textContent.trim()
        .slice(0, 100) || ""
    )
  }

  button.addEventListener("click", () => {
    const input = voiceLink()
    if (!input || submitting) return
    submitting = true
    button.disabled = true
    error.textContent = ""
    document.title =
      "Radianite StreamKit selection: " +
      JSON.stringify({
        url: input.value.slice(0, 2048),
        server: selectedName("Server"),
        channel: selectedName("Voice Channel"),
      })
  })

  window.radianiteStreamKitSetupError = (message) => {
    document.title = "Discord StreamKit Overlay"
    error.textContent = message
    submitting = false
    button.disabled = false
  }

  function enhance() {
    if (!started) {
      const install = [...document.querySelectorAll("button")].find(
        (element) => element.textContent.trim() === "Install for OBS",
      )
      if (install) {
        started = true
        install.click()
      }
    }
    if (!selectedVoice) {
      const voice = document.querySelector('button[value="voice"]')
      if (voice) {
        selectedVoice = true
        voice.click()
      }
    }
    if (!defaultedAvatarSize) {
      const toggle = fieldFor("Small Avatars")?.querySelector(
        'input[role="switch"]',
      )
      if (toggle && !toggle.disabled) {
        defaultedAvatarSize = true
        if (!toggle.checked) toggle.click()
      }
    }
    const input = voiceLink()
    if (input && input.parentElement !== button.parentElement) {
      input.after(button, error)
    } else if (!input && button.isConnected) {
      button.remove()
      error.remove()
    }
    const notice = document.querySelector('[class*="Config_connectNotice__"]')
    if (notice && consentHint.parentElement !== notice)
      notice.append(consentHint)
  }

  new MutationObserver(enhance).observe(document, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ["value"],
  })
  enhance()
})()
