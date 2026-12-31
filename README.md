<p align="center">
  <a href="https://yutthaphon.github.io/NadaEQ/">
    <img src="docs/images/hero-banner.svg" alt="NadaEQ — System-Wide & Per-App Real-Time Audio Studio, ViPER FX, Spatial 7.1 & Smart WASAPI Router" width="100%" />
  </a>
</p>

<p align="center">
  <strong>🇬🇧 English</strong> &nbsp;·&nbsp;
  <a href="README.th.md">🇹🇭 ภาษาไทย (Thai README)</a> &nbsp;·&nbsp;
  <a href="https://yutthaphon.github.io/NadaEQ/">🌐 Official Website (GitHub Pages)</a> &nbsp;·&nbsp;
  <a href="https://github.com/yutthaphon/NadaEQ/releases/latest">⬇ Download v1.3.4</a>
</p>

<p align="center">
  <a href="https://github.com/yutthaphon/NadaEQ/releases/latest"><img src="https://img.shields.io/badge/release-v1.3.4-f59e0b?style=flat-square" alt="Release v1.3.4" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-10b981?style=flat-square" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011%20x64-38bdf8?style=flat-square" alt="Windows 10/11 x64" />
  <img src="https://img.shields.io/badge/stack-Rust%20%2B%20Tauri%20v2%20%2B%20React%2019-6366f1?style=flat-square" alt="Rust + Tauri v2 + React 19" />
  <a href="https://yutthaphon.github.io/NadaEQ/"><img src="https://img.shields.io/badge/docs-GitHub%20Pages-0ea5e9?style=flat-square" alt="GitHub Pages" /></a>
</p>

---

**NadaEQ** is an open-source (`MIT`) Windows **System-Wide & Per-Application Real-Time Audio Equalizer, Psychoacoustic ViPER / FxSound FX Rack, Binaural Virtual 7.1 & HRIR / `.sofa` Spatial Studio, Smart Multi-Device WASAPI Router, and AI Microphone Studio** engineered in **pure Rust** (`#![forbid(unsafe_code)]` across `nada-dsp`) with an ultra-lightweight **Tauri v2 + React 19 + Canvas 2D** hardware-rack interface.

Instead of chaining fragile APO hooks, closed-source driver suites, and separate volume mixers together, NadaEQ unifies the capabilities of **Equalizer APO + Peace**, **FxSound**, **ViPER4Android**, **Wavelet**, **SteelSeries Sonar**, **EarTrumpet**, and **Voicemeeter** inside a single `3.23 MB` Windows installer — powered by a **steady-state zero-allocation, revision-gated real-time engine** (`3.0 ms` Windows High-Resolution Waitable Timer with **MMCSS `"Pro Audio"`** priority, dedicated off-RT asset loader, and debounced atomic config persistence), **Ultra-Low-RAM WebView2 Diet** (`0 MB` WebView2 GUI RAM in **1-Click Zero-WebView Tray**), **Single-Instance Guard**, and a **Transactional 3-Role Crash-Safe Watchdog** that guarantees your physical headphones/speakers are always restored.

---

## Screenshots (v1.3.4)

<table>
  <tr>
    <td width="50%">
      <img src="docs/images/eq-studio.png" alt="NadaEQ EQ & AutoEQ Studio" /><br/>
      <sub><strong>EQ &amp; Real-Time AutoEQ Studio</strong> — 24-Band Cytomic SVF Parametric, 10/31-Band Graphic, 1025-Tap Linear-Phase FIR EQ (constant group delay + latency-aligned dry/wet), live 256-bin Pre/Post RTA, RGB Multiband Waveform, Harman CSV fitter &amp; Equalizer APO <code>.txt</code> import/export.</sub>
    </td>
    <td width="50%">
      <img src="docs/images/viper-fx.png" alt="NadaEQ ViPER / FxSound / Wavelet FX Rack" /><br/>
      <sub><strong>ViPER / FxSound / Wavelet FX Rack</strong> — Tactile rotary knobs for <code>ViPER Bass</code> (Sub-Harmonic Synth + LowShelf), <code>Clarity &amp; Ambience</code> (+6.5 dB HighShelf + Exciter), <code>3D Haas Surround</code> (&lt;140 Hz mono-bass lock), <code>6N1J Warm Tube</code>, Dynamic Punch &amp; Concert Reverb.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/spatial-hrtf.png" alt="NadaEQ Binaural Spatial 7.1 & HRIR / .sofa Studio" /><br/>
      <sub><strong>Spatial 7.1 &amp; HRIR / <code>.sofa</code> Studio</strong> — Virtual 7.1 surround speaker ring with ITD/ILD &amp; pinna elevation cues (12–22 cm head width), KEMAR / FPS / Cinema / Nearfield models, and HeSuVi / KEMAR <code>.wav</code> HRIR (2/7/14-ch) or uncompressed <code>.sofa</code> loader.</sub>
    </td>
    <td width="50%">
      <img src="docs/images/per-app-mixer.png" alt="NadaEQ Per-App Mixer & Smart Output Router" /><br/>
      <sub><strong>Per-App Mixer &amp; Smart Output Router</strong> — Isolated per-app process loopback with 0–150% volume, stereo pan, Solo/Mute, per-app EQ &amp; FX, Cross-App Voice Unmasking, native VSync GPU meters &amp; per-app output pinning.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/device-priority.png" alt="NadaEQ Device Priority, Multi-Output Mirror & Audiophile Engine" /><br/>
      <sub><strong>Device Priority, Mirroring &amp; Audiophile Engine</strong> — Automatic fallback &amp; hot-plug reconnect priority list, simultaneous Dual-Output Mirroring with 0–500 ms Bluetooth Lip-Sync Delay, WASAPI Exclusive Mode &amp; Bit-Perfect Bypass.</sub>
    </td>
    <td width="50%">
      <img src="docs/images/mic-studio.png" alt="NadaEQ AI Microphone Studio" /><br/>
      <sub><strong>AI Microphone Studio (<code>nnnoiseless</code> RNNoise)</strong> — Real-time neural background noise removal, live Speech VAD meter, 40–180 Hz Rumble HPF, Noise Gate, 6 dB Soft-Knee Broadcast Compressor, and 5-band Vocal EQ.</sub>
    </td>
  </tr>
</table>

---

## Core Capabilities

### 1. 24-Band Parametric, 10/31-Band Graphic & 1025-Tap Linear-Phase FIR EQ
- **Zero-Latency Cytomic SVF Minimum-Phase Engine**: Supports `Peaking`, `LowShelf`, `HighShelf`, `LowPass`, `HighPass`, `BandPass`, `Notch`, `Tilt`, and **All-Pass Phase Alignment** filters (`12 / 24 / 36 / 48 dB/oct` slopes) with sample-accurate coefficient smoothing, smooth stage bypass trimming, and zero-`unsafe` denormal protection.
- **1025-Tap Symmetric Linear-Phase FIR Mastering Mode**: Constant 512-sample group delay (zero phase dispersion) synthesized off-RT via frequency-sampled Hann-windowed impulse synthesis + partitioned FFT overlap-add convolution (`realfft`), paired with latency-aligned dry/wet & bypass compensation and a $C^1$-continuous monotonic safety limiter.
- **Auto-Gain, A/B Instant Compare, Keyboard Accessible Graph & APO/CSV Import**: Prevents digital clipping even at 150% app volume; evaluates the exact Rust transfer curve in the UI; supports full keyboard EQ editing; imports and exports standard **Equalizer APO `.txt`** (parametric & graphic) and fits raw **Squig.link / AutoEQ CSV** headphone frequency response curves to Harman targets.

### 2. Real-Time Adaptive AutoEQ & Cross-App Vocal Unmasking
- **12-Band Adaptive Tonal Rider**: Continuously balances boomy lows or harsh highs across tracks using true stereo power RMS toward `Balanced`, `Vocal Clarity`, `Warm Cinema`, `FPS Tactical`, or a **Learned Custom Reference** captured from your favorite mastered song (even while AutoEQ correction is disabled).
- **Silence Freeze Gate**: Automatically freezes adaptive EQ bands below `-52 dBFS` so background room noise is never boosted during quiet passages.
- **Cross-App Vocal Unmasking**: Designate Discord, LINE, Zoom, or Teams as a *Voice Priority* source to subtly duck competing vocal frequencies (`315 Hz – 4 kHz`) in Spotify or Chrome while keeping bass punch intact (with automatic 120 ms TTL expiry when speech stops).

### 3. 5-Module Psychoacoustic ViPER / FxSound / Wavelet FX Rack
- **ViPER Bass**: Combines `LowShelf` foundation, tunable punch peaking, and MaxxBass-style sub-harmonic synthesis (`Natural`, `Pure Punch+`, `Subwoofer`) so even compact Bluetooth headphones deliver deep perceived bass.
- **FxSound Clarity & Ambience**: Silky `3.8 kHz` HighShelf air lift (`+0..+6.5 dB`) paired with a DC-blocked asymmetric harmonic exciter and high-band stereo air widening.
- **3D Haas Surround**: Mid/Side soundstage expansion + differential Haas micro-delay with true **`<140 Hz` Mono-Bass Protection** summing low frequencies cleanly to center.
- **6N1J Warm Tube & Analog Warmth**: Soft asymmetric even/odd vacuum-tube saturation with smooth high-frequency analog roll-off.
- **Dynamic Punch & Schroeder Concert Reverb**: Fast/slow envelope transient expander + unity-gain Schroeder 4-comb / 2-allpass stereo room reverb.

### 4. Binaural Virtual 7.1 Surround & Custom HRIR / `.sofa` Spatial Studio
- **Parametric Virtual 7.1 Engine**: Projects stereo/surround channels across a 7.1 virtual speaker ring with head-width-calibrated (`12–22 cm`) Interaural Time Difference (ITD), head-shadow ILD filtering, and pinna notch elevation cues (`KEMAR Reference`, `Gaming FPS 7.1`, `Cinema Theater 7.1`, `Studio Nearfield`).
- **Custom HRIR `.wav` & Uncompressed `.sofa` Convolution**: Load HeSuVi / KEMAR `.wav` HRIR (`2-ch`, `7-ch`, or `14-ch`) or uncompressed `.sofa` datasets into the off-RT loaded, latency-aligned partitioned FFT convolver (compressed HDF5 `.sofa` files fail honestly with guidance rather than synthesizing a fake response).

### 5. Isolated Per-App Mixer & Smart Multi-Device Priority Router
- **Per-Application Process Loopback**: Uses Windows 10/11 `AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS` (`INCLUDE_TARGET_PROCESS_TREE`) to isolate each app's full process tree (Chrome, Edge, Discord, Spotify, games) pre-master with individual **0–150% Volume, Constant-Power Pan, Solo/Mute, Per-App EQ, and Per-App FX Rack** — plus automatic baseline Windows session volume restoration on exit.
- **Ordered Priority Fallback & Auto-Reconnect**: Rank your USB DAC, Bluetooth headphones, and desktop speakers once. Switching outputs applies a smooth **`40 ms` click-free raised-cosine fade-in**; reconnecting a device automatically promotes it back (even across USB port GUID changes via friendly-name memory with post-fallback anti-loop validation).
- **Simultaneous Multi-Output Mirroring + Lip-Sync Delay**: Mirror audio to two outputs at once with independent per-device **0–500 ms** delay compensation to align Bluetooth speakers with wired monitors.
- **SHA-256 Pinned 1-Click WHQL Virtual Audio Driver**: Verifies pinned SHA-256 hashes of the Microsoft WHQL-signed VB-Audio Virtual Cable package and installs via `pnputil` + pure-Rust SetupAPI (`SetupDiCreateDeviceInfoW` + `UpdateDriverForPlugAndPlayDevicesW`) **without ever modifying Windows `TrustedPublisher` certificate stores**.

### 6. Audiophile Hardware Engine, Auto-Profile Switcher & AI Mic Studio
- **WASAPI Exclusive Mode & Bit-Perfect Bypass**: Optionally lock hardware DACs directly in Exclusive Mode (`Float32 / 24-in-32 PCM / 16-bit TPDF Dither`) bypassing Windows APOs, plus a **Pure Direct Bit-Perfect Bypass** switch (respecting 2-way synced Windows System Master Volume & Mute).
- **Adaptive Clock-Drift Resampler (`rubato 5.1`)**: Choose `Fast Sinc-48` (`48-Tap Blackman-Harris Sinc`), `128-Tap Sinc`, or **`256-Tap Blackman-Harris2 Audiophile Sinc`** with a 20 ms pre-roll jitter cushion for click-free Bluetooth A2DP and multi-DAC sync.
- **Foreground Game / App Auto-Profile Switcher**: Watches the active foreground window (`.exe`) and applies non-destructive EQ / FX / AutoEQ / Spatial overlays automatically when launching games, DAWs, or media players.
- **AI Microphone Studio (`nnnoiseless`)**: Pure-Rust RNNoise neural denoiser with live Speech VAD probability, **`40–180 Hz` Rumble High-Pass Filter**, Noise Gate, **`6 dB` Soft-Knee Broadcast Compressor**, and 5-band Vocal EQ.

### 7. Native VSync (60–240 Hz) Visualizer, ITU-R BS.1770 LUFS & Zero-WebView Tray
- **Steady-State Zero-Allocation, Revision-Gated RT Engine**: `nada-rt-pump` runs on a locked **`3.0 ms` Windows High-Resolution Waitable Timer** (`CreateWaitableTimerExW`) under **MMCSS `"Pro Audio"`** scheduling, completely isolated from OS/COM scans, asset loading, and debounced config disk writes.
- **50 Hz Binary Telemetry -> Native VSync (60–240 Hz) Canvas & GPU Meters**: Encodes a bounds-checked zero-JSON binary `NadaVisFrame` (with monotonic `wf_seq`) at up to `50 Hz` active (`10 Hz` silent), driving native VSync (`60–240 Hz`) sub-pixel RGB waveform scrolling and GPU-composited `scaleX` per-app meters (with `prefers-reduced-motion` support).
- **ITU-R BS.1770 K-Weighted LUFS, Estimated Hearing Dose & Zero-WebView Tray**: Tracks true ITU-R BS.1770 Short-Term LUFS and estimated NIOSH 85 dB SPL exposure dose (calibrated to a user-configurable `0 dBFS` reference SPL), while destroying the WebView2 process (`0 MB` GUI RAM) when minimized to System Tray.
- **Studio About & Automatic GitHub Update Notifier**: Checks `yutthaphon/NadaEQ` GitHub Releases automatically on startup via native Windows WinHTTP (zero TLS bloat, strict CSP compliant), surfaces a non-blocking update banner + topbar/sidebar indicators, and displays release notes with 1-click installer download inside **About & License** (plus System Tray `"Check for Updates..."`).

---

## Feature Comparison

| Feature / Capability | **NadaEQ** | Equalizer APO + Peace | FxSound | SteelSeries Sonar | Voicemeeter Banana | EarTrumpet | Boom 3D |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **License & Pricing** | **100% Free (`MIT`)** | Free (`GPL`) | Free (`GPL-3.0`) | Proprietary (Account) | Donationware | Free (`MIT`) | Paid |
| **24-Band Parametric + 10/31-Band Graphic EQ** | ✅ Cytomic SVF | ✅ | ⚠️ 9-Band Only | ✅ | ⚠️ 6-Band | ❌ | ⚠️ 31-Band |
| **1025-Tap Linear-Phase FIR & All-Pass Phase** | ✅ Built-in | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| **Real-Time Adaptive AutoEQ + Ref Learner** | ✅ + Silence Freeze | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| **ViPER Bass / Clarity / 6N1J Tube / Reverb** | ✅ 5-Module Rack | ❌ | ✅ Basic | ⚠️ Basic | ❌ | ❌ | ✅ |
| **Binaural Virtual 7.1 + Custom HRIR / `.sofa`** | ✅ Built-in | ⚠️ HeSuVi Plugin | ❌ | ✅ Proprietary | ❌ | ❌ | ✅ Proprietary |
| **Isolated Per-App EQ, FX & Pan (Pre-Master)** | ✅ Process Loopback | ❌ System-Wide Only | ❌ | ⚠️ 5 Virtual Buses | ⚠️ Manual Buses | ❌ Volume Only | ❌ |
| **Per-App Smart Output Router & Auto-Fallback** | ✅ + Auto-Reconnect | ❌ | ❌ | ⚠️ Manual | ⚠️ Manual | ✅ Manual Move | ❌ |
| **Dual-Output Mirroring + Lip-Sync Delay** | ✅ 0–500 ms Sync | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ |
| **Cross-App Voice Unmasking (Auto-Ducking)** | ✅ Spectral Vocal Duck | ❌ | ❌ | ⚠️ Sidechain | ❌ | ❌ | ❌ |
| **WASAPI Exclusive + 256-Tap Sinc Resampler** | ✅ + Bit-Perfect Bypass | ❌ Shared APO Only | ❌ | ❌ | ⚠️ ASIO/WDM | ❌ | ❌ |
| **RNNoise AI Microphone Studio (`nnnoiseless`)** | ✅ + HPF/Gate/Comp/EQ | ⚠️ VST Plugin | ❌ | ✅ ClearCast AI | ⚠️ Gate/Comp | ❌ | ❌ |
| **Foreground Game/App Auto-Profile Switcher** | ✅ Non-Destructive | ⚠️ Manual Rules | ❌ | ✅ | ❌ | ❌ | ❌ |
| **ITU-R BS.1770 LUFS & Est. NIOSH 85 dB Dose** | ✅ Real-Time K-Weighted | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| **Zero-WebView Tray (`0 MB` GUI RAM)** | ✅ Destroys WebView2 | ✅ APO Service | ⚠️ Resident UI | ❌ Heavy GG Suite | ⚠️ Resident UI | ✅ Native | ⚠️ Resident UI |

> Legend: ✅ Full built-in support · ⚠️ Partial, manual, or plugin required · ❌ Not available

---

## Architecture & Crash-Safe Hardening

```mermaid
flowchart TD
    UI["NadaEQ Studio UI (Tauri v2 + React 19 + Canvas 2D)<br/>Strict CSP & Command ACL · Native VSync 60-240Hz Canvas · Zero-WebView Tray (0 MB GUI RAM)"]
    IPC["Zero-JSON Binary IPC (50Hz NadaVisFrame 36B Header + wf_seq) & Validated Commands"]
    Disc["nada-discovery + Off-RT Asset Loader & Debounced Config Saver<br/>WASAPI Hot-Plug · SessionScanner · FIR/IR/HRIR Prep · Atomic MoveFileExW Store"]
    RT["nada-rt-pump Thread (3.0ms High-Res Waitable Timer · MMCSS Pro Audio)<br/>Revision-Gated Steady-State Zero-Alloc Mix · RealtimeAnalyzer · BS.1770 LUFS"]
    Meter["nada-meter-60hz Thread (15ms High-Res Timer)<br/>Cached IAudioMeterInformation Poller"]
    Cap["Per-App CaptureStreamWorkers<br/>WASAPI Process Loopback (INCLUDE_TARGET_PROCESS_TREE) + ChannelStripPipeline"]
    Out["Physical OutputRenderWorkers (MMCSS Pro Audio · 20ms Pre-Roll · 40ms Fade-In)<br/>AutoEQ -> ViPER FX -> Spatial 7.1 -> Convolver -> Comfort -> SVF/FIR EQ -> Limiter -> rubato 5.1"]
    WD["Transactional 3-Role SafeExitWatchdog & Anti-Feedback Guard<br/>Atomic 3-Role Journal (Console/Multimedia/Comms) · Generation-Checked Helper · NSIS Hooks"]

    UI <--> IPC
    IPC <--> Disc
    IPC <--> RT
    IPC <--> Meter
    Disc -. manages .-> Cap
    Disc -. manages .-> Out
    Disc --> WD
    Cap -- "rtrb lock-free ring" --> RT
    RT -- "rtrb lock-free ring" --> Out
```

NadaEQ is engineered so a crash, OS shutdown, upgrade, uninstall, disconnect, or misconfiguration can **never leave your PC muted or cause an audio feedback loop**:
1. **Transactional 3-Role `SafeExitWatchdog`**: Before switching Windows Default Playback (`Console`, `Multimedia`, and `Communications`) to the Virtual Sink, NadaEQ atomically persists all three physical roles via `sync_all` + `MoveFileExW` in `%APPDATA%\NadaEQ\watchdog_state.json`, spawns a generation-verified helper process, and only deletes the journal after verifying physical restore succeeded.
2. **Graceful OS Shutdown & NSIS Upgrade/Uninstall Protection**: A hidden Win32 `WM_ENDSESSION` watcher handles Windows logoff/shutdown, and NSIS pre-install/pre-uninstall hooks send `nada-eq.exe --quit` followed by `nada-eq.exe --restore-default` before touching binaries or drivers.
3. **Strict Anti-Feedback Loop Guard**: Designated Virtual Sink and Virtual Microphone endpoints are hard-blocked across Priority Lists, Multi-Output Mirroring, Per-App targets, and post-name-fallback resolution.
4. **Atomic Backup-Recovered Config & Strict Tauri v2 Security**: Config writes use atomic `MoveFileExW` with permanent `.json.bak` retention and `.corrupt-<ts>.json` recovery; Tauri v2 enforces strict production CSP and explicit per-command capability permissions (`allow-*`), while bundled WHQL driver files are SHA-256 pinned with zero `TrustedPublisher` store mutations.

---

## Download & Installation

### Recommended: Single-File Windows Setup Installer (`v1.3.4`)
Download from [**GitHub Releases (v1.3.4)**](https://github.com/yutthaphon/NadaEQ/releases/latest):

| Artifact | Size | Description |
|---|---:|---|
| [**`NadaEQ_1.3.4_x64-setup.exe`**](https://github.com/yutthaphon/NadaEQ/releases/download/v1.3.4/NadaEQ_1.3.4_x64-setup.exe) | `3.23 MB` | Native NSIS Setup Wizard & Uninstaller (installs NadaEQ Studio, bundles SHA-256 pinned Microsoft WHQL VB-Audio Virtual Cable driver with pure-Rust SetupAPI registration, graceful `--quit` / `--restore-default` upgrade & uninstall hooks, Start Menu/Desktop shortcuts) |
| [`NadaEQ_1.3.4_x64-setup.exe.sha256`](https://github.com/yutthaphon/NadaEQ/releases/download/v1.3.4/NadaEQ_1.3.4_x64-setup.exe.sha256) | — | SHA-256 checksum (`24c8a74a40f8f08b6962e2fdb25c45d392eb00a4f44aaf6db533293d64384570`) |

#### Silent Unattended Install & CLI Launch Flags
```powershell
# Silent install / in-place upgrade (Administrator)
.\NadaEQ_1.3.4_x64-setup.exe /S

# Launch straight to Zero-WebView Tray (0 MB GUI RAM)
"C:\Program Files\NadaEQ\nada-eq.exe" --minimized

# Launch directly to ViPER / FX Rack or with built-in Studio Test Signal (forwards to existing instance)
"C:\Program Files\NadaEQ\nada-eq.exe" --open-fx
"C:\Program Files\NadaEQ\nada-eq.exe" --tab studio --test-signal

# Gracefully quit a running instance or force-restore physical Windows default output
"C:\Program Files\NadaEQ\nada-eq.exe" --quit
"C:\Program Files\NadaEQ\nada-eq.exe" --restore-default
```

---

## Build from Source

### Prerequisites
- Windows 10 (2004+) / Windows 11 (x64)
- Rust toolchain (`x86_64-pc-windows-msvc` + Visual Studio C++ Build Tools)
- [Bun](https://bun.sh/) (v1.2+) or Node.js 20+

### Steps
```powershell
# 1. Clone repository
git clone https://github.com/yutthaphon/NadaEQ.git
cd NadaEQ

# 2. Fetch & SHA-256 verify Microsoft WHQL VB-Audio Virtual Cable driver pack for NSIS bundling
powershell -ExecutionPolicy Bypass -File scripts\fetch-assets.ps1

# 3. Install frontend dependencies and build React 19 + TypeScript UI
cd ui
bun install --frozen-lockfile
bun run build
cd ..

# 4. Run Clippy (all targets) and all 83 Rust workspace unit tests
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 5. Build the standalone Windows NSIS Setup installer
.\ui\node_modules\.bin\tauri.exe build --bundles nsis
```

---

## Open-Source Components & Credits
- **[Tauri v2](https://tauri.app/)** (`MIT / Apache-2.0`) — Lightweight native desktop shell with strict CSP/ACL and Zero-WebView Tray lifecycle
- **[`wasapi`](https://github.com/HEnquist/wasapi-rs) & [`rubato`](https://github.com/HEnquist/rubato)** (`MIT`) — Windows CoreAudio Process Loopback & adaptive clock-drift Blackman-Harris sinc resampling
- **[`realfft`](https://github.com/HEnquist/realfft)** (`MIT / Apache-2.0`) — Real-time spectrum analysis & latency-aligned partitioned FIR / HRIR convolution
- **[`nnnoiseless`](https://github.com/jneem/nnnoiseless)** (`BSD-3-Clause`) — Pure-Rust RNNoise recurrent neural network denoiser for Mic AI Studio
- **[`rtrb`](https://github.com/mgeier/rtrb)** (`MIT / Apache-2.0`) — Wait-free SPSC ring buffers between real-time audio threads
- **[VB-Audio Virtual Cable](https://vb-audio.com/Cable/)** — Microsoft WHQL-signed virtual audio cable driver (fetched & SHA-256 verified via `scripts/fetch-assets.ps1`)

---

## Code Signing Policy & Privacy
- **Code Signing Policy**: Free code signing on Windows for standalone open-source releases is provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/). Signed installers are built reproducibly via GitHub Actions from this public repository. Microsoft Store MSIX packages are signed by Microsoft during Store certification.
- **Privacy Policy**: NadaEQ processes audio 100% locally in RAM with zero audio recording, telemetry, or analytics. See [PRIVACY.md](PRIVACY.md) and [https://yutthaphon.github.io/NadaEQ/privacy.html](https://yutthaphon.github.io/NadaEQ/privacy.html).
