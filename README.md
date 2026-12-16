# Radianite

Radianite is a lightweight VALORANT companion app for streamers and players who want cleaner match presence and an easy OBS rank overlay. It runs locally, uses your active Riot/VALORANT session, and keeps setup simple with no external API key or complicated developer workflow.

## Features

- 🪶 **Light on your PC** - Low CPU and memory usage leaves headroom for VALORANT.
- ⚡ **Blazingly fast Rust core** - Native Rust delivers fast updates without slowing your game down.
- 🎥 **Effortless OBS overlay** - Add your rank to streams with no API keys or accounts.
- 🎮 **Clean Discord presence** - Share polished VALORANT activity with friends through Discord status.
- 🎨 **Customizable overlays** - Pick themes and styles that match your stream's unique look.
- 🔒 **Private by design** - Uses your local Riot session; no Riot password is ever requested.
- 🛠️ **Simple setup** - Launch the app, copy the overlay URL, and stream within minutes.
- 🔄 **Live status updates** - Overlay and Discord presence stay current while you keep playing.
- 🖥️ **Focused desktop experience** - Manage all settings and integrations from one clean desktop application.
- 🌐 **No cloud dependency** - Everything runs locally with no subscriptions or extra services needed.

## Product Demo

<div align="center">

https://github.com/user-attachments/assets/a1ddc6f4-0a2a-436f-9b3a-757de45a6a6d

</div>

## How It Works

1. Open Riot Client and VALORANT.
2. Launch Radianite.
3. Enable Discord Rich Presence if you want activity sharing.
4. Copy the OBS overlay URL from the app.
5. Add it to OBS as a Browser Source.

No Riot developer key, no external VALORANT API key, and no cloud account is required for the basic local workflow.

## Native desktop development

The desktop app on `main` now uses Rust, GPUI, and GPUI Kit. The native dashboard connects to the Riot monitor, Discord Rich Presence, and the local OBS overlay server. On systems with a tray, low-resource mode closes the dashboard window while these services keep running. Use the tray icon or launch Radianite again to reopen the dashboard.

Open Discord Desktop and join a server voice channel. Use **Choose voice channel** to open StreamKit in your browser, then copy the generated voice widget URL. In Radianite, click **Paste link**, then **Show on screen**. Use windowed or borderless fullscreen. The overlay displays the official Discord widget with Discord avatars.

The window uses WebView2 on Windows and GTK/WebKitGTK 4.1 on Linux. On Linux, the compositor controls window positioning and stacking, which can limit the overlay on Wayland.

### Build and run

Install stable Rust and the [GPUI Kit platform dependencies](https://github.com/longbridge/gpui-kit/blob/v1.0.0/website/docs/installation.md). On Fedora the X11 linker requires `libxkbcommon-x11-devel`. VALORANT integration is intended for Windows. Linux is useful for developing the native UI and exercising the mock data.

```bash
cargo run --manifest-path src-rs/Cargo.toml
cargo run --manifest-path src-rs/Cargo.toml -- --mock
```

The debug-only `--mock` flag cycles through sample match states. Use `--background` to start in the tray when a tray is available. Blacksmith CI builds and smoke-tests a debug Windows x64 NSIS installer and uploads it alongside the executable. The desktop build uses Cargo. The website and OBS Browser Source have their own browser scripts.

### Windows updates

**Check for updates** is available from the dashboard and Settings. On Windows x64, **Install update** verifies the installer and its release version against Radianite’s built-in signing key, then starts the per-user installer and relaunches the app. Existing preferences are preserved.

A version tag matching `src-rs/Cargo.toml` builds a draft release with the installer, its signature, and `latest.json`. Release signing uses the existing `TAURI_SIGNING_PRIVATE_KEY` and optional `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` repository secrets. Publishing the draft makes it available to the in-app updater.

## Website

The public website uses Cloudflare Workers Static Assets. Run `wrangler dev` with Wrangler 4.153 or later to preview it locally at `/radianite`.

## Localization

The app interface and website support 16 languages: English, Arabic, Chinese (Simplified), French, German, Hindi, Indonesian, Italian, Japanese, Korean, Polish, Portuguese (Brazil), Russian, Spanish, Turkish, and Vietnamese. Choose **System language (automatic)** to follow the Windows display language, with English as the fallback. App and Discord Rich Presence languages are independent and persisted per user. See [the localization guide](docs/LOCALISATION.md) to add a locale.

## FAQ

### Do I need a Riot API key?

No. Radianite is designed around your local Riot Client and active VALORANT session.

### Does this ask for my Riot password?

No. Radianite does not need your Riot password. It reads local session information from the Riot Client already running on your PC.

### Why does the app say Riot Client is closed?

Start Riot Client first. If VALORANT is not running yet, Radianite may show a waiting or partial status until the game session becomes available.

### How do I add the overlay to OBS?

Copy the overlay URL from Radianite, open OBS, add a Browser Source, and paste the URL. Keep Radianite running while streaming.

### Does Discord Rich Presence require Discord to be open?

Yes. Discord Rich Presence works through the Discord desktop app, so Discord must be running.

### Is this allowed by Riot?

Radianite is intended to be a local companion and overlay tool. You are responsible for following Riot's terms and any tournament or platform rules that apply to you.

## Disclaimer

Radianite is an unofficial community project. It is not created, sponsored, endorsed, or supported by Riot Games. Riot Games, VALORANT, and related marks are trademarks or registered trademarks of Riot Games, Inc.

## Support

For help, feedback, and community support, join us on [Discord](https://discord.gg/rAX2WBvjjh) or [Telegram](https://t.me/radcolordev).

## Author

Created by **Shashank Baghel**.

## Contributors

- **[OG Kush](https://github.com/OGKushhh)** — community RPC locale imports and attribution

Contributions, feedback, ideas, and bug reports are welcome. If you contribute, feel free to add your name here in a future pull request.

## License

Radianite is licensed under the **GNU General Public License v3.0 only**. See [LICENSE](LICENSE) for the full license text.
