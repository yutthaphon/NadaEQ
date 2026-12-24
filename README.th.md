<p align="center">
  <a href="https://yutthaphon.github.io/NadaEQ/?lang=th">
    <img src="docs/images/hero-banner.svg" alt="NadaEQ — สตูดิโอปรับแต่งเสียง EQ, ViPER FX, Spatial 7.1 และแยกเสียงรายแอปสำหรับ Windows" width="100%" />
  </a>
</p>

<p align="center">
  <a href="README.md">🇬🇧 English (README)</a> &nbsp;·&nbsp;
  <strong>🇹🇭 ภาษาไทย</strong> &nbsp;·&nbsp;
  <a href="https://yutthaphon.github.io/NadaEQ/?lang=th">🌐 เว็บไซต์โครงการ (GitHub Pages)</a> &nbsp;·&nbsp;
  <a href="https://github.com/yutthaphon/NadaEQ/releases/latest">⬇ ดาวน์โหลด v1.3.3</a>
</p>

<p align="center">
  <a href="https://github.com/yutthaphon/NadaEQ/releases/latest"><img src="https://img.shields.io/badge/release-v1.3.3-f59e0b?style=flat-square" alt="Release v1.3.3" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-10b981?style=flat-square" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011%20x64-38bdf8?style=flat-square" alt="Windows 10/11 x64" />
  <img src="https://img.shields.io/badge/stack-Rust%20%2B%20Tauri%20v2%20%2B%20React%2019-6366f1?style=flat-square" alt="Rust + Tauri v2 + React 19" />
  <a href="https://yutthaphon.github.io/NadaEQ/?lang=th"><img src="https://img.shields.io/badge/website-GitHub%20Pages-0ea5e9?style=flat-square" alt="GitHub Pages" /></a>
</p>

---

**NadaEQ** คือชุดสตูดิโอปรับแต่งเสียงระดับระบบและแยกเสียงรายโปรแกรมแบบเรียลไทม์บน Windows โอเพนซอร์ส 100% (`MIT`) ที่รวม **อีควอไลเซอร์ 24-Band Parametric / 1025-Tap Linear-Phase FIR**, **ระบบ AutoEQ ปรับสมดุลเสียงอัตโนมัติ**, **แผงเอฟเฟกต์สไตล์ ViPER4Android / FxSound / Wavelet 5 โมดูล**, **ระบบเสียงรอบทิศทาง Virtual 7.1 & HRIR / `.sofa`**, **มิกเซอร์แยกเสียงและแยกช่องขาออกรายแอป (Per-App WASAPI Router)** และ **AI ตัดเสียงรบกวนไมโครโฟน (`nnnoiseless`)** พัฒนาด้วย **Rust แท้ 100%** (`#![forbid(unsafe_code)]` ใน `nada-dsp`) คู่กับหน้าจอสไตล์เครื่องเสียงสตูดิโอ **Tauri v2 + React 19 + Canvas 2D**

รวมจุดเด่นของ **Equalizer APO + Peace**, **FxSound**, **ViPER4Android**, **Wavelet**, **SteelSeries Sonar**, **EarTrumpet** และ **Voicemeeter** ไว้ในตัวติดตั้งเดียวขนาดเพียง `3.20 MB` ขับเคลื่อนด้วย **เอนจินเสียง Steady-State Zero-Allocation แบบ Revision-Gated** (`3.0 ms` High-Resolution Timer พร้อมระดับความสำคัญ **MMCSS `"Pro Audio"`**, เธรดโหลดไฟล์/FIR แยกนอก RT และระบบบันทึกคอนฟิกแบบ Atomic Debounced), **โหมด Zero-WebView Tray** (คืน RAM ฝั่งหน้าจอเหลือ `0 MB`), **Single-Instance Guard** และ **Transactional 3-Role Crash-Safe Watchdog** ที่รับประกันคืนค่าหูฟัง/ลำโพงหลักครบทั้ง 3 Role อัตโนมัติเสมอ

---

## ภาพตัวอย่างหน้าจอจริง (v1.3.3)

<table>
  <tr>
    <td width="50%">
      <img src="docs/images/eq-studio.png" alt="หน้า EQ & AutoEQ Studio ของ NadaEQ" /><br/>
      <sub><strong>EQ &amp; Real-Time AutoEQ Studio</strong> — 24-Band Cytomic SVF, 10/31-Band Graphic, 1025-Tap Linear-Phase FIR EQ (Group Delay คงที่พร้อมชดเชยดีเลย์ Dry/Wet), สเปกตรัม Pre/Post RTA 256-bin, คลื่นเสียง RGB 3 ย่านความถี่, เทียบกราฟ Harman CSV และนำเข้า/ส่งออก Equalizer APO <code>.txt</code></sub>
    </td>
    <td width="50%">
      <img src="docs/images/viper-fx.png" alt="แผงเอฟเฟกต์ ViPER / FxSound / Wavelet FX Rack" /><br/>
      <sub><strong>ViPER / FxSound / Wavelet FX Rack</strong> — ปุ่มหมุนสไตล์ฮาร์ดแวร์อนาล็อกครบ 5 โมดูล: <code>ViPER Bass</code> (Sub-Harmonic + LowShelf), <code>Clarity &amp; Ambience</code> (+6.5 dB HighShelf + Exciter), <code>3D Haas Surround</code> (ล็อกซับเบส &lt;140 Hz), <code>6N1J Warm Tube</code>, Dynamic Punch และ Concert Reverb</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/spatial-hrtf.png" alt="หน้า Spatial 7.1 & HRIR / .sofa Studio" /><br/>
      <sub><strong>Spatial 7.1 &amp; HRIR / <code>.sofa</code> Studio</strong> — จำลองลำโพงรอบทิศทาง 7.1 ด้วยค่าหน่วงเวลา ITD/ILD และใบหู (ปรับขนาดศีรษะ 12–22 ซม.), เลือกโปรไฟล์ KEMAR / FPS / Cinema / Nearfield พร้อมโหลดไฟล์ HeSuVi / KEMAR <code>.wav</code> HRIR (2/7/14-ch) หรือ Uncompressed <code>.sofa</code></sub>
    </td>
    <td width="50%">
      <img src="docs/images/per-app-mixer.png" alt="หน้า Per-App Mixer & Smart Output Router" /><br/>
      <sub><strong>Per-App Mixer &amp; Smart Output Router</strong> — จับเสียงแยกโปรเซสรายแอปก่อนออก Master ปรับความดัง 0–150%, Pan ซ้าย/ขวา, Solo/Mute, EQ &amp; FX แยกแอป, Cross-App Voice Unmasking, แถบวัดเสียง GPU ลื่นตามจอ และเลือกช่องลำโพงขาออกแยกแต่ละแอป</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/device-priority.png" alt="หน้าจัดลำดับอุปกรณ์และ Mirroring ของ NadaEQ" /><br/>
      <sub><strong>Device Priority, Mirroring &amp; Audiophile Engine</strong> — จัดลำดับสลับหูฟัง/DAC อัตโนมัติเมื่อเสียบหรือถอด, ออกเสียงพร้อมกัน 2 อุปกรณ์พร้อมหน่วงเวลา 0–500 ms แก้เสียง Bluetooth ดีเลย์, WASAPI Exclusive Mode และ Bit-Perfect Bypass</sub>
    </td>
    <td width="50%">
      <img src="docs/images/mic-studio.png" alt="หน้า AI Microphone Studio ของ NadaEQ" /><br/>
      <sub><strong>AI Microphone Studio (<code>nnnoiseless</code> RNNoise)</strong> — ตัดเสียงพัดลมและเสียงรบกวนด้วย AI แบบเรียลไทม์ พร้อมมาตรวัด Speech VAD, Rumble HPF 40–180 Hz, Noise Gate, Broadcast Compressor Soft-Knee 6 dB และ EQ เสียงพูด 5 ย่านความถี่</sub>
    </td>
  </tr>
</table>

---

## ความสามารถหลักทั้ง 7 ด้าน

### 1. อีควอไลเซอร์ 24-Band Parametric, 10/31-Band Graphic และ 1025-Tap Linear-Phase FIR
- **เอนจิน Zero-Latency Cytomic SVF (Minimum-Phase)**: รองรับฟิลเตอร์ `Peaking`, `LowShelf`, `HighShelf`, `LowPass`, `HighPass`, `BandPass`, `Notch`, `Tilt` และ **All-Pass Phase Alignment** (`12 / 24 / 36 / 48 dB/oct`) ปรับพารามิเตอร์และปิด/เปิดสเตจอย่างนุ่มนวลระดับแซมเปิลไร้เสียงแคร็ก พร้อมป้องกัน Denormal โดยไม่ใช้ `unsafe`
- **โหมด Mastering 1025-Tap Symmetric Linear-Phase FIR**: คงค่า Group Delay คงที่ `512` แซมเปิล (Zero Phase Dispersion) คำนวณอิมพัลส์นอกเธรด RT แล้วประมวลผลด้วย Partitioned FFT Overlap-Add (`realfft`) พร้อมชดเชยดีเลย์ฝั่ง Dry/Bypass ตรงเฟส และ Brickwall Safety Limiter โค้ง $C^1$ เนียนต่อเนื่อง
- **Auto-Gain, สลับเทียบ A/B ทันที, คุมกราฟด้วยคีย์บอร์ด และ APO/CSV**: แสดงเส้นกราฟตอบสนองจริงจาก Rust (`eval_eq_response`), ป้องกันเสียงแตกแม้ดันความดังแอป `150%`, รองรับการนำเข้า/ส่งออก **Equalizer APO `.txt`** (ทั้ง Parametric และ Graphic) และเทียบกราฟหูฟัง **Squig.link / AutoEQ CSV** เข้าเป้า Harman

### 2. Real-Time Adaptive AutoEQ และระบบเปิดทางเสียงพูดข้ามแอป (Voice Unmasking)
- **Adaptive Tonal Rider 12 ย่านความถี่**: วัดพลังงานสเตอริโอแท้เพื่อปรับสมดุลเสียงที่บวมหรือแหลมบาดหูแบบเรียลไทม์ตามโทนเป้าหมาย (`Balanced`, `Vocal Clarity`, `Warm Cinema`, `FPS Tactical`) หรือกด **Learn Reference** ให้เรียนรู้โทนจากเพลงมาสเตอร์ต้นแบบ (ทำงานได้แม้ปิดการปรับ AutoEQ อยู่)
- **Silence Freeze Gate**: ล็อกค่าเกนอัตโนมัติเมื่อความดังต่ำกว่า `-52 dBFS` ป้องกันการดันเสียงซ่าในห้องขึ้นมาช่วงเงียบ
- **Cross-App Vocal Unmasking**: กำหนดแอปสนทนา (Discord, LINE, Zoom, Teams) เป็น *Voice Priority* เพื่อหลบย่านเสียงพูด (`315 Hz – 4 kHz`) ในเพลงจาก Chrome หรือ Spotify อัตโนมัติโดยยังคงแรงเบสครบถ้วน (พร้อมตัวหมดเวลาอัตโนมัติ 120 ms เมื่อหยุดพูด)

### 3. แผงเอฟเฟกต์จิตสวนศาสตร์ ViPER / FxSound / Wavelet 5 โมดูล
- **ViPER Bass**: ผสาน `LowShelf` รองพื้น + Peaking Punch + ตัวสังเคราะห์ฮาร์มอนิกซับเบส (`Natural`, `Pure Punch+`, `Subwoofer`) ให้เบสลึกแน่นมีน้ำหนักแม้บนหูฟัง Bluetooth ขนาดเล็ก
- **FxSound Clarity & Ambience**: ยกความใสปลายแหลม `HighShelf` ที่ `3.8 kHz` (`+0..+6.5 dB`) คู่กับ Harmonic Exciter แบบกรอง DC และขยายมิติความโปร่งย่านสูง
- **3D Haas Surround**: ขยายเวทีเสียงแบบ Mid/Side + หน่วงเวลา Haas Micro-Delay พร้อม **ระบบรวมซับเบส `<140 Hz` เป็นโมโนแท้ (Mono-Bass Protection)** ให้เบสแน่นอยู่กึ่งกลางไม่ฟุ้ง
- **6N1J Warm Tube & Analog Warmth**: จำลองความอุ่นของหลอดสุญญากาศด้วยฮาร์มอนิกคู่/คี่และโค้งเสียงแหลมแบบอนาล็อก
- **Dynamic Punch & Schroeder Concert Reverb**: ตัวขยายไดนามิกหัวเสียง (Transient Expander) คู่กับ Schroeder All-Pass Unity-Gain & 4-Comb Stereo Reverb

### 4. ระบบเสียงรอบทิศทาง Virtual 7.1 และโหลด HRIR / `.sofa` Spatial Studio
- **Binaural Virtual 7.1**: จำลองตำแหน่งลำโพง 7.1 รอบศีรษะด้วยค่าหน่วงเวลาต่างหู (ITD ปรับความกว้างศีรษะได้ `12–22 ซม.`), เงาศีรษะ (ILD) และรอยหยักใบหู (Pinna Cues) เลือกโปรไฟล์ได้ทั้ง `KEMAR Reference`, `Gaming FPS 7.1`, `Cinema Theater 7.1` และ `Studio Nearfield`
- **รองรับ HeSuVi / KEMAR `.wav` HRIR และ Uncompressed `.sofa`**: โหลดไฟล์ `.wav` HRIR (`2-ch`, `7-ch`, `14-ch`) หรือไฟล์ `.sofa` แบบไม่บีบอัดผ่านเธรดโหลดแยกเข้า Partitioned FFT Convolver (หากเป็นไฟล์ `.sofa` ที่บีบอัด HDF5 ระบบจะแจ้งเตือนตรงไปตรงมาโดยไม่จำลองหลอก)

### 5. มิกเซอร์แยกเสียงรายแอป (Per-App Mixer) และตัวจัดเส้นทางอุปกรณ์อัจฉริยะ
- **จับเสียงแยกโปรเซสรายโปรแกรมแท้**: ใช้ Windows 10/11 `AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS` (`INCLUDE_TARGET_PROCESS_TREE`) แยกเสียงทั้งตระกูลโปรเซสของแต่ละแอป (Chrome, Edge, Discord, Spotify, เกม) ปรับ **ความดัง 0–150%, Pan ซ้าย/ขวา, Solo/Mute, EQ รายแอป และ FX Rack รายแอป** ก่อนรวมออก Master พร้อมคืนค่าระดับเสียง Session Windows เดิมให้เมื่อปิดโปรแกรม
- **จัดลำดับอุปกรณ์พร้อม Auto-Fallback & Auto-Reconnect**: เรียงลำดับ USB DAC, หูฟัง Bluetooth และลำโพงไว้ครั้งเดียว เมื่อสลับอุปกรณ์ระบบจะใช้ **`40 ms` Raised-Cosine Fade-In** ไร้เสียงป๊อป และสลับคืนอัตโนมัติเมื่อเสียบกลับ (จำชื่ออุปกรณ์ได้แม้ย้ายพอร์ต USB พร้อมตรวจ Anti-Loop ซ้ำทุกเส้นทาง)
- **ออกเสียงพร้อมกันหลายอุปกรณ์ (Multi-Output Mirroring) + Lip-Sync Delay**: ส่งเสียงออก 2 อุปกรณ์พร้อมกันและตั้งดีเลย์แยกแต่ละตัวได้ `0–500 ms` เพื่อซิงค์หูฟัง Bluetooth ให้ตรงกับลำโพงสาย
- **ติดตั้งไดรเวอร์ WHQL Virtual Audio แบบตรวจ SHA-256**: ตรวจแฮช SHA-256 ของไฟล์ VB-Audio Virtual Cable ที่ผ่านการรับรอง Microsoft WHQL แล้วติดตั้งผ่าน `pnputil` + SetupAPI ภาษา Rust แท้ (`SetupDiCreateDeviceInfoW` + `UpdateDriverForPlugAndPlayDevicesW`) **โดยไม่แตะต้องหรือเพิ่มใบรับรองใน `TrustedPublisher` ของ Windows**

### 6. เอนจินระดับออดิโอไฟล์, สลับโปรไฟล์ตามเกมอัตโนมัติ และ AI ไมโครโฟน
- **WASAPI Exclusive Mode & Bit-Perfect Bypass**: ล็อกสั่งงาน DAC ตรงแบบ Exclusive (`Float32 / 24-in-32 PCM / 16-bit TPDF Dither`) ข้ามมิกเซอร์ Windows พร้อมโหมด Pure Direct Bit-Perfect Bypass ที่ซิงค์ตรงกับ Master Volume / Mute ของ Windows
- **Adaptive Clock-Drift Resampler (`rubato 5.1`)**: เลือกได้ทั้ง **`Fast Sinc-48` (`48-Tap Blackman-Harris Sinc`)**, `128-Tap Sinc` และ **`256-Tap Blackman-Harris2 Audiophile Sinc`** พร้อม Pre-roll 20 ms กันเสียงสะดุดบนหูฟัง Bluetooth A2DP
- **Foreground Game / App Auto-Profile Switcher**: ตรวจจับหน้าต่างเกมหรือโปรแกรมที่เปิดอยู่เบื้องหน้าแล้วสลับโปรไฟล์ EQ / FX / AutoEQ / Spatial ให้อัตโนมัติแบบไม่ทับค่าเดิม
- **AI Microphone Studio (`nnnoiseless`)**: ตัดเสียงรบกวนไมโครโฟนด้วยโครงข่ายประสาทเทียม RNNoise ภาษา Rust แท้ พร้อมมาตรวัด Speech VAD, **Rumble High-Pass Filter (`40–180 Hz`)**, Noise Gate, **Broadcast Compressor Soft-Knee `6 dB`** และ EQ เสียงพูด 5 ย่าน

### 7. กราฟ Native VSync (60–240 Hz), ITU-R BS.1770 LUFS และ Zero-WebView Tray
- **เอนจิน Steady-State Zero-Allocation + MMCSS `"Pro Audio"`**: แยกเธรดเสียง `nada-rt-pump` (`3.0 ms` High-Resolution Timer), เธรดสแกนระบบ `nada-discovery`, เธรดมิเตอร์ `nada-meter-60hz`, เธรดโหลด Asset (`nada-asset-loader`) และเธรดบันทึกคอนฟิก (`nada-config-saver`) ออกจากกันเด็ดขาด
- **Binary Telemetry `50 Hz` ขับกราฟ VSync `60–240 Hz` & แถบวัดเสียง GPU (`scaleX`)**: ส่งข้อมูลภาพแบบ Binary ตรวจขอบเขตครบพร้อมลำดับ `wf_seq` ให้คลื่น RGB เลื่อนเนียนระดับ sub-pixel ตามอัตรารีเฟรชจริงของจอ (รองรับ `prefers-reduced-motion`)
- **ITU-R BS.1770 K-Weighted LUFS, ประมาณการถนอมหู NIOSH & Zero-WebView Tray**: วัดความดัง Short-Term LUFS ตามมาตรฐาน BS.1770 พร้อมประมาณการปริมาณเสียงสะสม NIOSH 85 dB (อ้างอิงตามค่า 0 dBFS Reference SPL ที่ผู้ใช้ตั้ง) และปิดโปรเซส WebView2 คืน RAM หน้าจอเหลือ `0 MB` เมื่อพับลง System Tray
- **หน้า About & ระบบแจ้งเตือนอัปเดตจาก GitHub อัตโนมัติ**: ตรวจหาเวอร์ชันใหม่จาก `yutthaphon/NadaEQ` บน GitHub Releases อัตโนมัติเมื่อเปิดโปรแกรมผ่าน WinHTTP แท้ของ Windows (ไม่เพิ่มขนาดไฟล์ และรองรับ Strict CSP) แสดงแถบแจ้งเตือนพร้อมป้ายบน Topbar/Sidebar, ดู Release Notes และคลิกดาวน์โหลดตัวติดตั้งได้ทันทีในหน้า **About & License** (รวมถึงเมนู `Check for Updates...` ใน System Tray)

---

## ตารางเปรียบเทียบความสามารถกับโปรแกรมอื่น

| ความสามารถ / ฟีเจอร์ | **NadaEQ** | Equalizer APO + Peace | FxSound | SteelSeries Sonar | Voicemeeter Banana | EarTrumpet | Boom 3D |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **ลิขสิทธิ์และราคา** | **ฟรี 100% (`MIT`)** | ฟรี (`GPL`) | ฟรี (`GPL-3.0`) | ฟรี (บังคับบัญชี/GG) | บริจาค | ฟรี (`MIT`) | เสียเงิน |
| **24-Band Parametric + 10/31-Band Graphic EQ** | ✅ Cytomic SVF | ✅ | ⚠️ 9 ย่าน | ✅ | ⚠️ 6 ย่าน | ❌ | ⚠️ 31 ย่าน |
| **1025-Tap Linear-Phase FIR & All-Pass Phase** | ✅ ในตัว | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| **Real-Time Adaptive AutoEQ + เรียนรู้โทนอ้างอิง** | ✅ + Silence Freeze | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| **แผง ViPER Bass / Clarity / 6N1J Tube / Reverb** | ✅ ครบ 5 โมดูล | ❌ | ✅ พื้นฐาน | ⚠️ พื้นฐาน | ❌ | ❌ | ✅ |
| **Virtual 7.1 + โหลด HRIR `.wav` / `.sofa`** | ✅ ในตัว | ⚠️ ต้องลง HeSuVi | ❌ | ✅ ปิดโค้ด | ❌ | ❌ | ✅ ปิดโค้ด |
| **แยก EQ, FX และ Pan รายโปรแกรมก่อนออก Master** | ✅ Process Loopback | ❌ ทั้งระบบเท่านั้น | ❌ | ⚠️ 5 ช่องจำลอง | ⚠️ ตั้งค่าเอง | ❌ คุมแค่ความดัง | ❌ |
| **แยกช่องขาออกรายแอป + สลับอุปกรณ์อัตโนมัติ** | ✅ + Auto-Reconnect | ❌ | ❌ | ⚠️ สลับเอง | ⚠️ ตั้งค่าเอง | ✅ ย้ายเอง | ❌ |
| **ออกเสียงพร้อมกัน 2 อุปกรณ์ + แก้ดีเลย์ Bluetooth** | ✅ 0–500 ms Sync | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ |
| **Cross-App Voice Unmasking (หลบย่านเสียงพูด)** | ✅ กดเฉพาะย่านเสียงร้อง | ❌ | ❌ | ⚠️ Sidechain | ❌ | ❌ | ❌ |
| **WASAPI Exclusive + 256-Tap Sinc Resampler** | ✅ + Bit-Perfect Bypass | ❌ Shared เท่านั้น | ❌ | ❌ | ⚠️ ASIO/WDM | ❌ | ❌ |
| **AI ตัดเสียงรบกวนไมค์ (`nnnoiseless` RNNoise)** | ✅ + HPF/Gate/Comp/EQ | ⚠️ ต้องลง VST | ❌ | ✅ ClearCast AI | ⚠️ Gate/Comp | ❌ | ❌ |
| **สลับโปรไฟล์ตามเกม/แอปเบื้องหน้าอัตโนมัติ** | ✅ Non-Destructive | ⚠️ กฎแบบแมนนวล | ❌ | ✅ | ❌ | ❌ | ❌ |
| **ITU-R BS.1770 LUFS & ประมาณการ NIOSH 85 dB** | ✅ K-Weighted เรียลไทม์ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| **Zero-WebView Tray (ปิดหน้าต่างเหลือ GUI 0 MB)** | ✅ ทำลาย WebView2 | ✅ APO Service | ⚠️ UI ค้าง RAM | ❌ Suite กิน RAM | ⚠️ UI ค้าง RAM | ✅ Native | ⚠️ UI ค้าง RAM |

> คำอธิบาย: ✅ รองรับเต็มรูปแบบในตัว · ⚠️ รองรับบางส่วนหรือต้องติดตั้งเสริม/ตั้งค่าเอง · ❌ ไม่มีฟีเจอร์นี้

---

## สถาปัตยกรรมและระบบป้องกันเสียงค้าง (Crash-Safe)

```mermaid
flowchart TD
    UI["NadaEQ Studio UI (Tauri v2 + React 19 + Canvas 2D)<br/>Strict CSP & Command ACL · กราฟ VSync 60-240Hz · Zero-WebView Tray (GUI 0 MB)"]
    IPC["Zero-JSON Binary IPC (50Hz NadaVisFrame 36B Header + wf_seq) & Validated Commands"]
    Disc["nada-discovery + เธรดโหลด Asset แยก & บันทึกคอนฟิกแบบ Atomic<br/>WASAPI Hot-Plug · SessionScanner · เตรียม FIR/IR/HRIR · MoveFileExW"]
    RT["เธรด nada-rt-pump (3.0ms High-Res Waitable Timer · MMCSS Pro Audio)<br/>Revision-Gated Steady-State Zero-Alloc Mix · Analyzer · BS.1770 LUFS"]
    Meter["เธรด nada-meter-60hz (15ms High-Res Timer)<br/>อ่านค่า IAudioMeterInformation แคชไว้"]
    Cap["Per-App CaptureStreamWorkers<br/>WASAPI Process Loopback (INCLUDE_TARGET_PROCESS_TREE) + ChannelStripPipeline"]
    Out["Physical OutputRenderWorkers (MMCSS Pro Audio · 20ms Pre-Roll · 40ms Fade-In)<br/>AutoEQ -> ViPER FX -> Spatial 7.1 -> Convolver -> Comfort -> SVF/FIR EQ -> Limiter -> rubato 5.1"]
    WD["Transactional 3-Role SafeExitWatchdog & Anti-Feedback Guard<br/>บันทึกครบ 3 Role (Console/Multimedia/Comms) · Helper ตรวจ Generation · NSIS Hooks"]

    UI <--> IPC
    IPC <--> Disc
    IPC <--> RT
    IPC <--> Meter
    Disc -. ควบคุม .-> Cap
    Disc -. ควบคุม .-> Out
    Disc --> WD
    Cap -- "rtrb lock-free ring" --> RT
    RT -- "rtrb lock-free ring" --> Out
```

NadaEQ ออกแบบให้ปลอดภัยต่อระบบเสียง Windows เสมอ ไม่ว่าจะปิดเครื่อง ไฟดับ อัปเกรด หรือถอนการติดตั้ง:
1. **Transactional 3-Role `SafeExitWatchdog`**: ก่อนเปลี่ยนลำโพงเริ่มต้นของ Windows (`Console`, `Multimedia`, `Communications`) ไปยัง Virtual Sink ระบบจะบันทึกอุปกรณ์หลักครบทั้ง 3 Role แบบ Atomic (`sync_all` + `MoveFileExW`) ลง `%APPDATA%\NadaEQ\watchdog_state.json` พร้อมรัน Watchdog Helper ที่ตรวจ Generation Nonce และจะลบ Journal ออกก็ต่อเมื่อคืนค่าอุปกรณ์จริงสำเร็จแล้วเท่านั้น
2. **รองรับ Windows Shutdown & NSIS Hook เต็มระบบ**: มีตัวรับสัญญาณ `WM_ENDSESSION` ขณะปิดเครื่อง/ล็อกเอาต์ และสคริปต์ NSIS ก่อนติดตั้ง/ถอนการติดตั้งจะสั่ง `nada-eq.exe --quit` แล้วตามด้วย `nada-eq.exe --restore-default` เสมอ
3. **Anti-Feedback Loop Guard เข้มงวดทุกเส้นทาง**: บล็อกไม่ให้ Virtual Sink หรือ Virtual Mic ถูกเลือกเป็นอุปกรณ์ขาออก, Mirror หรือหลุดเข้ามาหลัง Name-Fallback โดยเด็ดขาด
4. **Config Store แบบ Atomic + ความปลอดภัย Tauri v2**: บันทึกคอนฟิกผ่าน `MoveFileExW` พร้อมสำรอง `.json.bak` และกู้คืนอัตโนมัติ (เก็บ `.corrupt-<ts>.json` ไว้ให้ตรวจสอบ), บังคับใช้ Production CSP และสิทธิ์คำสั่งรายตัว (`allow-*`), และตรวจ SHA-256 ไดรเวอร์ WHQL โดยไม่แก้ไข `TrustedPublisher`

---

## ดาวน์โหลดและติดตั้ง

### แนะนำ: ตัวติดตั้งไฟล์เดียวสำหรับ Windows (`v1.3.3`)
ดาวน์โหลดได้จาก [**GitHub Releases (v1.3.3)**](https://github.com/yutthaphon/NadaEQ/releases/latest):

| ไฟล์ดาวน์โหลด | ขนาด | รายละเอียด |
|---|---:|---|
| [**`NadaEQ_1.3.3_x64-setup.exe`**](https://github.com/yutthaphon/NadaEQ/releases/download/v1.3.3/NadaEQ_1.3.3_x64-setup.exe) | `3.20 MB` | ตัวติดตั้ง NSIS พร้อมตัวถอนการติดตั้ง รวมไดรเวอร์ Microsoft WHQL VB-Audio Virtual Cable ที่ตรวจ SHA-256 แล้วติดตั้งผ่าน SetupAPI พร้อม Hook คืนค่าลำโพงอัตโนมัติขณะอัปเกรด/ถอนการติดตั้ง |
| [`NadaEQ_1.3.3_x64-setup.exe.sha256`](https://github.com/yutthaphon/NadaEQ/releases/download/v1.3.3/NadaEQ_1.3.3_x64-setup.exe.sha256) | — | ค่าตรวจสอบความถูกต้อง SHA-256 (`5347688905584e00fe03be93323c47382d470a32aa38a479324900ba5110e407`) |

#### คำสั่งติดตั้งแบบเงียบ (Silent CLI) และพารามิเตอร์เปิดโปรแกรม
```powershell
# ติดตั้งหรืออัปเกรดทับแบบเงียบ (Administrator)
.\NadaEQ_1.3.3_x64-setup.exe /S

# เปิดตรงเข้าสู่โหมด Zero-WebView Tray (ใช้ RAM ฝั่ง UI = 0 MB)
"C:\Program Files\NadaEQ\nada-eq.exe" --minimized

# เปิดตรงเข้าหน้า ViPER / FX Rack หรือเปิดสัญญาณทดสอบเสียง (ส่งต่อไปยังหน้าต่างที่เปิดอยู่แล้วได้)
"C:\Program Files\NadaEQ\nada-eq.exe" --open-fx
"C:\Program Files\NadaEQ\nada-eq.exe" --tab studio --test-signal

# สั่งปิดโปรแกรมอย่างปลอดภัย หรือบังคับคืนค่าลำโพงหลักของ Windows
"C:\Program Files\NadaEQ\nada-eq.exe" --quit
"C:\Program Files\NadaEQ\nada-eq.exe" --restore-default
```

---

## คอมไพล์เองจากซอร์สโค้ด (Build from Source)

### สิ่งที่ต้องมี
- Windows 10 (2004+) / Windows 11 (x64)
- Rust toolchain (`x86_64-pc-windows-msvc` + Visual Studio C++ Build Tools)
- [Bun](https://bun.sh/) (v1.2+) หรือ Node.js 20+

### ขั้นตอนการบิลด์
```powershell
# 1. โคลนซอร์สโค้ด
git clone https://github.com/yutthaphon/NadaEQ.git
cd NadaEQ

# 2. ดาวน์โหลดและตรวจ SHA-256 ไดรเวอร์ WHQL VB-Audio Virtual Cable สำหรับแพ็กเข้าตัวติดตั้ง NSIS
powershell -ExecutionPolicy Bypass -File scripts\fetch-assets.ps1

# 3. ติดตั้งไลบรารีหน้าเว็บและคอมไพล์ React 19 + TypeScript
cd ui
bun install --frozen-lockfile
bun run build
cd ..

# 4. ตรวจ Clippy (ทุก target) และรันชุดทดสอบ Rust ครบทั้ง 77 รายการ
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 5. สร้างตัวติดตั้ง Windows NSIS Setup (.exe)
.\ui\node_modules\.bin\tauri.exe build --bundles nsis
```

---

## โอเพนซอร์สและเครดิตไลบรารี
- **[Tauri v2](https://tauri.app/)** (`MIT / Apache-2.0`) — เฟรมเวิร์กเดสก์ท็อปน้ำหนักเบาพร้อม Strict CSP/ACL และ Zero-WebView Tray
- **[`wasapi`](https://github.com/HEnquist/wasapi-rs) และ [`rubato`](https://github.com/HEnquist/rubato)** (`MIT`) — ระบบจับเสียง WASAPI Process Loopback และ Adaptive Blackman-Harris Sinc Resampler
- **[`realfft`](https://github.com/HEnquist/realfft)** (`MIT / Apache-2.0`) — วิเคราะห์สเปกตรัม RTA และ Latency-Aligned Partitioned Convolution สำหรับ FIR / HRIR
- **[`nnnoiseless`](https://github.com/jneem/nnnoiseless)** (`BSD-3-Clause`) — เอนจิน AI ตัดเสียงรบกวนไมโครโฟน RNNoise ภาษา Rust แท้
- **[`rtrb`](https://github.com/mgeier/rtrb)** (`MIT / Apache-2.0`) — Lock-free Ring Buffer สำหรับส่งเสียงข้ามเธรดเรียลไทม์
- **[VB-Audio Virtual Cable](https://vb-audio.com/Cable/)** — ไดรเวอร์เสียงจำลอง Microsoft WHQL (ดาวน์โหลดและตรวจ SHA-256 แยกผ่าน `scripts/fetch-assets.ps1`)
