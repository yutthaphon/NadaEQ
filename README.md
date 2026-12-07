<p align="center">
  <a href="https://yutthaphon.github.io/NadaEQ/">
    <img src="docs/images/hero-banner.svg" alt="NadaEQ — System-Wide & Per-App Real-Time Audio Studio, ViPER FX, Spatial 7.1 & Smart WASAPI Router" width="100%" />
  </a>
</p>

<p align="center">
  <strong>🇬🇧 English</strong> &nbsp;·&nbsp;
  <a href="README.th.md">🇹🇭 ภาษาไทย (Thai README)</a> &nbsp;·&nbsp;
  <a href="https://yutthaphon.github.io/NadaEQ/">🌐 Official Website (GitHub Pages)</a> &nbsp;·&nbsp;
  <a href="https://github.com/yutthaphon/NadaEQ/releases/latest">⬇ Download v1.2.4</a>
</p>

<p align="center">
  <a href="https://github.com/yutthaphon/NadaEQ/releases/latest"><img src="https://img.shields.io/badge/release-v1.2.4-f59e0b?style=flat-square" alt="Release v1.2.4" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-10b981?style=flat-square" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011%20x64-38bdf8?style=flat-square" alt="Windows 10/11 x64" />
  <img src="https://img.shields.io/badge/stack-Rust%20%2B%20Tauri%20v2%20%2B%20React%2019-6366f1?style=flat-square" alt="Rust + Tauri v2 + React 19" />
  <a href="https://yutthaphon.github.io/NadaEQ/"><img src="https://img.shields.io/badge/docs-GitHub%20Pages-0ea5e9?style=flat-square" alt="GitHub Pages" /></a>
</p>

---

**NadaEQ** is an open-source (`MIT`) Windows **System-Wide & Per-Application Real-Time Audio Equalizer, Psychoacoustic ViPER / FxSound FX Rack, Binaural Virtual 7.1 & `.sofa` HRTF Spatial Studio, Smart Multi-Device WASAPI Router, and AI Microphone Studio** engineered in **pure Rust** with an ultra-lightweight **Tauri v2 + React 19 + Canvas 2D** hardware-rack interface.

Instead of chaining fragile APO hooks, closed-source driver suites, and separate volume mixers together, NadaEQ unifies the capabilities of **Equalizer APO + Peace**, **FxSound**, **ViPER4Android**, **Wavelet**, **SteelSeries Sonar**, **EarTrumpet**, and **Voicemeeter** inside a single `3.08 MB` Windows installer — powered by a **3-thread non-blocking real-time engine** (`3.0 ms` Windows High-Resolution Waitable Timer), **Ultra-Low-RAM WebView2 Diet** (`~46–73 MB` open window, `2.9 MB` Rust engine + `0 MB` WebView2 in **1-Click Zero-WebView Tray**), **Single-Instance Guard**, and a **Crash-Safe Watchdog** that guarantees your physical headphones/speakers are always restored.

---

## Screenshots (v1.2.4)

<table>
  <tr>
    <td width="50%">
      <img src="docs/images/eq-studio.png" alt="NadaEQ EQ & AutoEQ Studio" /><br/>
      <sub><strong>EQ &amp; Real-Time AutoEQ Studio</strong> — 24-Band Cytomic SVF Parametric, 10/31-Band Graphic, 1025-Tap Linear-Phase FIR EQ, live 256-bin Pre/Post RTA, RGB Multiband Waveform, Harman CSV fitter &amp; Equalizer APO <code>.txt</code> import/export.</sub>
    </td>
    <td width="50%">
      <img src="docs/images/viper-fx.png" alt="NadaEQ ViPER / FxSound / Wavelet FX Rack" /><br/>
      <sub><strong>ViPER / FxSound / Wavelet FX Rack</strong> — Tactile rotary knobs for <code>ViPER Bass</code> (Sub-Harmonic Synth + LowShelf), <code>Clarity &amp; Ambience</code> (+6.5 dB HighShelf + Exciter), <code>3D Haas Surround</code>, <code>6N1J Warm Tube</code>, Dynamic Punch &amp; Concert Reverb.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/spatial-hrtf.png" alt="NadaEQ Binaural Spatial 7.1 & .sofa HRTF Studio" /><br/>
      <sub><strong>Spatial 7.1 &amp; Custom <code>.sofa</code> HRTF Studio</strong> — Virtual 7.1 surround speaker ring with ITD/ILD &amp; pinna elevation cues, KEMAR / Wide / Nearfield head models, and custom AES69 <code>.sofa</code> or stereo <code>.wav</code> HRIR loader.</sub>
    </td>
    <td width="50%">
      <img src="docs/images/per-app-mixer.png" alt="NadaEQ Per-App Mixer & Smart Output Router" /><br/>
      <sub><strong>Per-App Mixer &amp; Smart Output Router</strong> — Isolated per-app process loopback with 0–150% volume, stereo pan, Solo/Mute, per-app EQ &amp; FX, Cross-App Voice Unmasking, 66 Hz GPU meters &amp; per-app output pinning.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/device-priority.png" alt="NadaEQ Device Priority, Multi-Output Mirror & Audiophile Engine" /><br/>
      <sub><strong>Device Priority, Mirroring &amp; Audiophile Engine</strong> — Automatic fallback &amp; hot-plug reconnect priority list, simultaneous Dual-Output Mirroring with 0–500 ms Bluetooth Lip-Sync Delay, WASAPI Exclusive Mode &amp; Bit-Perfect Bypass.</sub>
    </td>
    <td width="50%">
      <img src="docs/images/mic-studio.png" alt="NadaEQ AI Microphone Studio" /><br/>
      <sub><strong>AI Microphone Studio (<code>nnnoiseless</code> RNNoise)</strong> — Real-time neural background noise removal, live Speech VAD meter, Noise Gate, Vocal Compressor, De-Esser, and 5-band Vocal EQ with live monitoring.</sub>
    </td>
  </tr>
</table>

---

## Core Capabilities

### 1. 24-Band Parametric, 10/31-Band Graphic & 1025-Tap Linear-Phase FIR EQ
- **Zero-Latency Cytomic SVF Minimum-Phase Engine**: Supports `Peaking`, `LowShelf`, `HighShelf`, `LowPass`, `HighPass`, `BandPass`, `Notch`, `Tilt`, and **All-Pass Phase Alignment** filters (`12 / 24 / 48 dB/oct` slopes) with sample-accurate coefficient smoothing and zero zipper noise.
- **1025-Tap Symmetric Linear-Phase FIR Mastering Mode**: Zero phase distortion (`0°` phase shift) using frequency-sampled Hann-windowed impulse synthesis + partitioned FFT overlap-add convolution (`realfft`).
- **Auto-Gain, A/B Instant Compare & Brickwall Limiter**: Prevents digital clipping even under heavy bass/tube boosts; imports and exports standard **Equalizer APO `.txt`** and fits raw **Squig.link / AutoEQ CSV** headphone frequency response curves to Harman targets.

### 2. Real-Time Adaptive AutoEQ & Cross-App Vocal Unmasking
- **12-Band Adaptive Tonal Rider**: Continuously balances boomy lows or harsh highs across tracks toward `Balanced`, `Harman`, `Warm`, `Bright`, or a **Learned Custom Reference** captured from your favorite mastered song.
- **Silence Freeze Gate**: Automatically freezes adaptive EQ bands below `-52 dBFS` so background room noise is never boosted during quiet passages.
- **Cross-App Vocal Unmasking**: Designate Discord, LINE, Zoom, or Teams as a *Voice Priority* source to subtly duck competing vocal frequencies (`300 Hz – 3.5 kHz`) in Spotify or Chrome while keeping bass punch intact.

### 3. 5-Module Psychoacoustic ViPER / FxSound / Wavelet FX Rack
- **ViPER Bass**: Combines `LowShelf` foundation, tunable punch peaking, and MaxxBass-style sub-harmonic synthesis (`Natural`, `Pure Punch+`, `Subwoofer`) so even compact Bluetooth headphones deliver deep perceived bass.
- **FxSound Clarity & Ambience**: Silky `3.8 kHz` HighShelf air lift (`+0..+6.5 dB`) paired with a DC-blocked asymmetric harmonic exciter and high-band stereo air widening.
- **3D Haas Surround**: Mid/Side soundstage expansion + differential Haas micro-delay with strict **`<140 Hz` Mono-Bass Protection** so sub-bass stays centered and tight.
- **6N1J Warm Tube & Analog Warmth**: Soft asymmetric even/odd vacuum-tube saturation with smooth high-frequency analog roll-off.
- **Dynamic Punch & Schroeder Concert Reverb**: Fast/slow envelope transient expander + zero-allocation 4-comb / 2-allpass stereo room reverb.

### 4. Binaural Virtual 7.1 Surround & Custom `.sofa` / HRIR Spatial Studio
- **Parametric Virtual 7.1 Engine**: Projects stereo/surround channels across a 7.1 virtual speaker ring with head-width-calibrated Interaural Time Difference (ITD), head-shadow ILD filtering, and pinna notch elevation cues (`KEMAR Standard`, `Wide Cinema`, `Nearfield Studio`).
- **Custom `.sofa` & Stereo `.wav` HRIR Convolution**: Load personal or measured AES69 `.sofa` binaural datasets or stereo HRIR `.wav` impulse responses directly into the zero-allocation partitioned convolver.

### 5. Isolated Per-App Mixer & Smart Multi-Device Priority Router
- **Per-Application Process Loopback**: Uses Windows 10/11 `AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS` (`INCLUDE_TARGET_PROCESS_TREE`) to isolate each app's full process tree (Chrome, Edge, Discord, Spotify, games) pre-master with individual **0–150% Volume, Constant-Power Pan, Solo/Mute, Per-App EQ, and Per-App FX Rack**.
- **Ordered Priority Fallback & Auto-Reconnect**: Rank your USB DAC, Bluetooth headphones, and desktop speakers once. Unplugging a DAC seamlessly crossfades (`40 ms` raised-cosine) to the next active device; reconnecting it automatically promotes it back (even across USB port GUID changes via friendly-name memory).
- **Simultaneous Multi-Output Mirroring + Lip-Sync Delay**: Mirror audio to two outputs at once with independent per-device **0–500 ms** delay compensation to align Bluetooth speakers with wired monitors.
- **Bundled 1-Click WHQL Virtual Audio Driver**: Installs Microsoft WHQL-signed VB-Audio Virtual Cable via pure-Rust SetupAPI (`SetupCopyOEMInfW` + `UpdateDriverForPlugAndPlayDevicesW`) with automatic system default enforcement even after Bluetooth reconnects.

### 6. Audiophile Hardware Engine, Auto-Profile Switcher & AI Mic Studio
- **WASAPI Exclusive Mode & Bit-Perfect Bypass**: Optionally lock hardware DACs directly in Exclusive Mode (`Float32 / 24-in-32 PCM / 16-bit TPDF Dither`) bypassing Windows APOs, plus a **Pure Direct Bit-Perfect Bypass** switch.
- **Adaptive Clock-Drift Resampler (`rubato 5.1`)**: Choose `Fast Cubic`, `128-Tap Sinc`, or **`256-Tap BlackmanHarris2 Audiophile Sinc`** with a 20 ms pre-roll jitter cushion for click-free Bluetooth A2DP and multi-DAC sync.
- **Foreground Game / App Auto-Profile Switcher**: Watches the active foreground window (`.exe`) and applies non-destructive EQ / AutoEQ / Spatial overlays automatically when launching games, DAWs, or media players.
- **AI Microphone Studio (`nnnoiseless`)**: Real-time RNNoise neural denoiser with live Speech VAD probability, Noise Gate, Compressor, De-Esser, and 5-band Vocal EQ.

### 7. 120–165 Hz Sub-Pixel Visualizer, Hearing Safety & Zero-WebView Tray
- **3-Thread Non-Blocking Telemetry**: `nada-rt-pump` runs on a locked **`3.0 ms` Windows High-Resolution Waitable Timer** (`CreateWaitableTimerExW`) completely isolated from OS/COM scans, encoding a compact zero-JSON binary `NadaVisFrame` with monotonic `wf_seq` for phase-locked sub-pixel RGB waveform scrolling on 60–240 Hz monitors.
- **66 Hz GPU-Composited Per-App Meters**: Dedicated `FastMeterPoller` updates per-app signal bars directly via `transform: scaleX(...)` with zero React re-renders.
- **NIOSH 85 dB Hearing Dose Monitor & Zero-WebView Tray**: Tracks cumulative SPL exposure dose and destroys the WebView2 process (`0 MB` GUI RAM) when minimized to System Tray while the Rust audio engine keeps running cleanly.

---

## Feature Comparison

| Feature / Capability | **NadaEQ** | Equalizer APO + Peace | FxSound | SteelSeries Sonar | Voicemeeter Banana | EarTrumpet | Boom 3D |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **License & Pricing** | **100% Free (`MIT`)** | Free (`GPL`) | Free (`GPL-3.0`) | Proprietary (Account) | Donationware | Free (`MIT`) | Paid |
| **24-Band Parametric + 10/31-Band Graphic EQ** | ✅ Cytomic SVF | ✅ | ⚠️ 9-Band Only | ✅ | ⚠️ 6-Band | ❌ | ⚠️ 31-Band |
| **1025-Tap Linear-Phase FIR & All-Pass Phase** | ✅ Built-in | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| **Real-Time Adaptive AutoEQ + Ref Learner** | ✅ + Silence Freeze | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| **ViPER Bass / Clarity / 6N1J Tube / Reverb** | ✅ 5-Module Rack | ❌ | ✅ Basic | ⚠️ Basic | ❌ | ❌ | ✅ |
| **Binaural Virtual 7.1 + Custom `.sofa` HRIR** | ✅ Built-in | ⚠️ HeSuVi Plugin | ❌ | ✅ Proprietary | ❌ | ❌ | ✅ Proprietary |
| **Isolated Per-App EQ, FX & Pan (Pre-Master)** | ✅ Process Loopback | ❌ System-Wide Only | ❌ | ⚠️ 5 Virtual Buses | ⚠️ Manual Buses | ❌ Volume Only | ❌ |
| **Per-App Smart Output Router & Auto-Fallback** | ✅ + Auto-Reconnect | ❌ | ❌ | ⚠️ Manual | ⚠️ Manual | ✅ Manual Move | ❌ |
| **Dual-Output Mirroring + Lip-Sync Delay** | ✅ 0–500 ms Sync | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ |
| **Cross-App Voice Unmasking (Auto-Ducking)** | ✅ Spectral Vocal Duck | ❌ | ❌ | ⚠️ Sidechain | ❌ | ❌ | ❌ |
| **WASAPI Exclusive + 256-Tap Sinc Resampler** | ✅ + Bit-Perfect Bypass | ❌ Shared APO Only | ❌ | ❌ | ⚠️ ASIO/WDM | ❌ | ❌ |
| **RNNoise AI Microphone Studio (`nnnoiseless`)** | ✅ + Gate/Comp/EQ | ⚠️ VST Plugin | ❌ | ✅ ClearCast AI | ⚠️ Gate/Comp | ❌ | ❌ |
| **Foreground Game/App Auto-Profile Switcher** | ✅ Non-Destructive | ⚠️ Manual Rules | ❌ | ✅ | ❌ | ❌ | ❌ |
| **NIOSH 85 dB Hearing Safety Dose Guard** | ✅ Real-Time LUFS | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| **Zero-WebView Tray (`0 MB` GUI RAM)** | ✅ Destroys WebView2 | ✅ APO Service | ⚠️ Resident UI | ❌ Heavy GG Suite | ⚠️ Resident UI | ✅ Native | ⚠️ Resident UI |

> Legend: ✅ Full built-in support · ⚠️ Partial, manual, or plugin required · ❌ Not available

---

## Architecture & Crash-Safe Hardening

```mermaid
flowchart TD
    UI["NadaEQ Studio UI (Tauri v2 + React 19 + Canvas 2D)<br/>~102 kB gzipped · 120-240Hz Sub-Pixel RGB Waveform · Zero-WebView Tray (0 MB GUI RAM)"]
    IPC["Zero-JSON Binary IPC (NadaVisFrame 36B Header + Monotonic wf_seq) & Commands"]
    Disc["nada-discovery Thread (Background)<br/>WASAPI Hot-Plug · SessionScanner · Foreground Watcher · Worker Lifecycle"]
    RT["nada-rt-pump Thread (3.0ms High-Res Waitable Timer)<br/>4096-Frame Full Drain · Per-App Mix · Zero-Alloc RealtimeAnalyzer · 83Hz Telemetry"]
    Meter["nada-meter-60hz Thread (15ms High-Res Timer)<br/>Cached IAudioMeterInformation Poller (<20 us)"]
    Cap["Per-App CaptureStreamWorkers<br/>WASAPI Process Loopback (INCLUDE_TARGET_PROCESS_TREE) + ChannelStripPipeline"]
    Out["Physical OutputRenderWorkers (128-Frame 20ms Pre-Roll)<br/>AutoEQ -> ViPER FX -> Spatial 7.1 -> Convolver -> Comfort -> SVF/FIR EQ -> Limiter -> rubato 5.1"]
    WD["SafeExitWatchdog & Anti-Feedback Guard<br/>Persists physical default in watchdog_state.json · Auto-restores on exit or crash"]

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

NadaEQ is engineered so a crash, disconnect, or misconfiguration can **never leave your PC muted or cause an audio feedback loop**:
1. **Crash-Safe `SafeExitWatchdog`**: Before switching Windows Default Playback to the Virtual Sink, NadaEQ atomically records your real physical output ID in `%APPDATA%\NadaEQ\watchdog_state.json`. On normal exit — or automatically on startup after a power cut or crash — NadaEQ restores your physical headphones/speakers.
2. **Strict Anti-Feedback Loop Guard**: Designated Virtual Sink and Virtual Microphone endpoints are strictly forbidden from entering the output priority list, mirroring list, or per-app output targets.
3. **Automatic Bluetooth Reconnect Protection**: In `Active Per-App DSP` mode, when Windows automatically steals the default device upon Bluetooth headphone reconnection, `nada-discovery` cleanly promotes the Bluetooth device to primary hardware output while keeping Windows Default routed through the Virtual Sink.
4. **Honest Mode Status**: When in `Monitor + OS Priority` mode, the transport bar clearly indicates **`MONITOR ONLY • เปิด DSP`** with a 1-click activation banner so you always know whether live DSP processing is active.

---

## Download & Installation

### Recommended: Single-File Windows Setup Installer (`v1.2.4`)
Download from [**GitHub Releases (v1.2.4)**](https://github.com/yutthaphon/NadaEQ/releases/latest):

| Artifact | Size | Description |
|---|---:|---|
| [**`NadaEQ_1.2.4_x64-setup.exe`**](https://github.com/yutthaphon/NadaEQ/releases/download/v1.2.4/NadaEQ_1.2.4_x64-setup.exe) | `3.08 MB` | Native NSIS Setup Wizard & Uninstaller (installs NadaEQ Studio, bundles WHQL VB-Audio Virtual Cable driver with automatic SetupAPI registration, Start Menu/Desktop shortcuts & safe in-place upgrades) |
| [`NadaEQ_1.2.4_x64-setup.exe.sha256`](https://github.com/yutthaphon/NadaEQ/releases/download/v1.2.4/NadaEQ_1.2.4_x64-setup.exe.sha256) | — | SHA-256 checksum (`d092e1d188ce60f6aa5e86fc0379e395d8be0b8b586f9b8f55f0b3f8f5ad7a4c`) |

#### Silent Unattended Install & CLI Launch Flags
```powershell
# Silent install / in-place upgrade (Administrator)
.\NadaEQ_1.2.4_x64-setup.exe /S

# Launch straight to Zero-WebView Tray (0 MB GUI RAM)
"C:\Program Files\NadaEQ\nada-eq.exe" --minimized

# Launch directly to ViPER / FX Rack or with built-in Studio Test Signal
"C:\Program Files\NadaEQ\nada-eq.exe" --open-fx
"C:\Program Files\NadaEQ\nada-eq.exe" --tab studio --test-signal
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

# 2. Fetch WHQL VB-Audio Virtual Cable driver pack for NSIS bundling (optional for Passive Monitor dev)
powershell -ExecutionPolicy Bypass -File scripts\fetch-assets.ps1

# 3. Install frontend dependencies and build React 19 + TypeScript UI
cd ui
bun install --frozen-lockfile
bun run build
cd ..

# 4. Run Clippy and all 48 Rust workspace unit tests
cargo clippy --workspace -- -D warnings
cargo test --workspace

# 5. Build the standalone Windows NSIS Setup installer
.\ui\node_modules\.bin\tauri.exe build --bundles nsis
```

---

## Open-Source Components & Credits
- **[Tauri v2](https://tauri.app/)** (`MIT / Apache-2.0`) — Lightweight native desktop shell with Zero-WebView Tray lifecycle
- **[`wasapi`](https://github.com/HEnquist/wasapi-rs) & [`rubato`](https://github.com/HEnquist/rubato)** (`MIT`) — Windows CoreAudio Process Loopback & adaptive clock-drift sinc resampling
- **[`realfft`](https://github.com/HEnquist/realfft)** (`MIT / Apache-2.0`) — Real-time spectrum analysis & partitioned FIR / HRIR convolution
- **[`nnnoiseless`](https://github.com/jneem/nnnoiseless)** (`BSD-3-Clause`) — Pure-Rust RNNoise recurrent neural network denoiser for Mic AI Studio
- **[`rtrb`](https://github.com/mgeier/rtrb)** (`MIT / Apache-2.0`) — Wait-free SPSC ring buffers between real-time audio threads
- **[VB-Audio Virtual Cable](https://vb-audio.com/Cable/)** — WHQL-signed virtual audio cable driver (fetched separately via `scripts/fetch-assets.ps1`)
