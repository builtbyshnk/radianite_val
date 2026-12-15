# Localization

Radianite keeps the app language and Discord Rich Presence language independent. Both use canonical BCP 47 tags and fall back to `en-US` one key at a time, so partial translations are welcome.

The interface ships in 16 languages: English, Arabic, Simplified Chinese, French, German, Hindi, Indonesian, Italian, Japanese, Korean, Polish, Brazilian Portuguese, Russian, Spanish, Turkish, and Vietnamese. The app language defaults to **System language (automatic)** for new settings. This saves `uiLocale: "system"` and resolves the Windows display language in Rust on startup and when settings are applied. Supported regional variants use the matching language (for example, `fr-CA` uses `fr-FR`); unsupported languages use English. Existing explicit language choices are preserved. Discord language selection is separate.

The marketing website uses the same languages, with separate catalogs in `docs/locales/`. On a first visit it matches `navigator.languages` to a supported language, falling back to English. A manual choice in the header is saved under `radianite-language` in `localStorage` and takes priority on later visits. Automatic detection does not save a preference. If storage is blocked, selection still works for the current page. Translated copy is inserted as text, preserving links and icons; Arabic sets the page direction to RTL. Keep the English HTML fallback and `docs/locales/en-US.json` in sync when changing copy. Use `wrangler dev` to check the website locally.

## Add a locale

1. Choose one of the pre-registered catalogs. If the language is not listed, add its metadata to `src-rs/translations/locale-registry.json`.
2. For the interface, copy `src-rs/translations/ui/en-US.json` to `src-rs/translations/ui/<tag>.json` and translate the entries you can. Translate values only and preserve every `{{placeholder}}`.
3. For tray and Rich Presence translations, copy the keys you are translating from `src-rs/locales/en-US.json` into the matching `{}` catalog. Preserve every `%{placeholder}`. RPC templates may reorder placeholders for natural grammar. Do not add empty values: missing Rust keys safely fall back to English.
4. Use `direction: "rtl"` for right-to-left languages. Run the app in that locale and check the dashboard, settings navigation, switches, dialog close button, and Discord preview.
5. Add your name to `contributors`, then run `cargo test --locked --manifest-path src-rs/Cargo.toml`.

Only catalogs marked `ui: true` are selectable as app languages; `rpc: true` controls the separate Discord language list. Enable `ui` after adding the UI catalog and its tray translations. Empty or missing translation values display English. Locale metadata should use the language's native name, an English name, direction, and contributor names.
