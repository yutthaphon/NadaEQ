# NadaEQ Localization Guide (`ui/src/locales/`)

All user-facing text for **both** the React/TypeScript UI and the Rust/Tauri v2 desktop shell (window title and System Tray menu) lives in standalone JSON files inside this folder.

## Files

| File | Language | Notes |
|------|----------|-------|
| `en.json` | English (`en`) | Source-of-truth schema & fallback locale |
| `th.json` | Thai (`th`) | Complete Thai translation (ไทย) |

## Structure & Placeholders

- Keys are grouped in a clean 2-level hierarchy (`section.key`), e.g. `transport.dspActive` or `settings.languageTitle`.
- Keep `_meta` fields (`code`, `name`, `nativeName`, `shortLabel`) filled out — the UI language pickers read them automatically.
- Preserve every `{{placeholder}}` token verbatim (for example `{{version}}`, `{{name}}`, `{{count}}`, `{{db}}`).
- Do **not** translate universal audio engineering units (`dB`, `Hz`, `kHz`, `LUFS`, `ms`, `dBFS`, `WASAPI`, `FIR`, `HRTF`, `RNNoise`) unless adding explanatory phrasing.
- Never rename internal keys — canonical preset identifiers (`Flat`, `Music Harman`, etc.) stay stable in Rust and config files and are mapped to localized labels at render time via `ui/src/i18n/formatters.ts`.

## Adding a New Language (e.g., Japanese `ja`)

1. Copy `en.json` to `ui/src/locales/ja.json`.
2. Update `_meta` (`code: "ja"`, `name: "Japanese"`, `nativeName: "日本語"`, `shortLabel: "JA"`).
3. Translate all string values while keeping the exact same keys and `{{placeholders}}`.
4. Register the new JSON file in:
   - `ui/src/i18n/index.tsx` (`LOCALE_REGISTRY` and type parity assertion)
   - `src-tauri/src/i18n.rs` (embed via `include_str!` and match in `resolve_language_code` / `for_preference`)
5. Run checks to verify 100% key parity across all locales:
   - `cd ui && bun run build` (TypeScript enforces identical key trees at compile time)
   - `cargo test --workspace` (Rust unit test recursively verifies identical key trees and no empty strings)
