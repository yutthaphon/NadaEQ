(function () {
  const STORAGE_KEY = "nadaeq_docs_lang";

  const STUDIO_PANELS = [
    {
      id: "studio",
      img: "images/eq-studio.png",
      titleEn: "24-Band Cytomic SVF, 1025-Tap Linear-Phase FIR & Real-Time AutoEQ",
      titleTh: "อีควอไลเซอร์ 24-Band SVF, 1025-Tap Linear-Phase FIR และ AutoEQ สด",
      descEn:
        "Shape every frequency band interactively over a live 256-bin Pre/Post FFT spectrum and RGB Multiband Waveform. Toggle between zero-latency Minimum-Phase SVF and constant group-delay 1025-Tap Linear-Phase FIR mastering in one click.",
      descTh:
        "ปรับแต่งเสียงทุกย่านความถี่บนกราฟ Pre/Post RTA 256-bin และคลื่นเสียง RGB 3 ย่านแบบสดๆ สลับระหว่างโหมด Minimum-Phase (0 ms) สำหรับเล่นเกม และ 1025-Tap Linear-Phase FIR (Group Delay คงที่ ไร้ Phase Dispersion) สำหรับฟังเพลงระดับ Mastering ในคลิกเดียว",
      bulletsEn: [
        "Parametric 24-Band, 10-Band & 31-Band Graphic modes with Peaking, Shelf, Pass, Notch, Tilt, and All-Pass Phase filters.",
        "12-Band Real-Time AutoEQ with Silence Freeze gate (-52 dBFS) and Custom Reference Learner from your favorite track.",
        "Imports/exports Equalizer APO .txt and fits Squig.link / AutoEQ headphone CSV measurements directly to Harman targets.",
      ],
      bulletsTh: [
        "ครบทั้ง Parametric 24 ย่าน, Graphic 10/31 ย่าน พร้อมฟิลเตอร์ Shelf, Pass, Notch, Tilt และ All-Pass Phase Alignment",
        "Real-Time AutoEQ 12 ย่านพร้อมระบบ Silence Freeze (-52 dBFS) และปุ่มเรียนรู้โทนเสียงจากเพลงมาสเตอร์ต้นแบบ",
        "นำเข้า/ส่งออกไฟล์ Equalizer APO .txt และเทียบกราฟหูฟัง Squig.link / AutoEQ CSV เข้าเป้า Harman อัตโนมัติ",
      ],
    },
    {
      id: "fx",
      img: "images/viper-fx.png",
      titleEn: "5-Module Psychoacoustic ViPER / FxSound / Wavelet FX Rack",
      titleTh: "แผงเอฟเฟกต์จิตสวนศาสตร์ ViPER / FxSound / Wavelet ครบ 5 โมดูล",
      descEn:
        "Tactile rotary studio knobs engineered in steady-state zero-allocation pure Rust to bring deep sub-bass punch, crystal vocal sparkle, 3D soundstage width, and warm 6N1J vacuum-tube harmonics to any headphones or speakers.",
      descTh:
        "ปุ่มหมุนสไตล์ฮาร์ดแวร์อนาล็อกเขียนด้วย Rust ล้วน Steady-State Zero-Allocation เพิ่มน้ำหนักเบสลึก ความใสกังวานของเสียงร้อง เวทีเสียงกว้าง 3 มิติ และความอุ่นของหลอดสุญญากาศ 6N1J ให้หูฟังและลำโพงทุกตัว",
      bulletsEn: [
        "ViPER Bass (Natural / Pure Punch+ / Subwoofer) combines LowShelf foundation, peaking punch, and sub-harmonic synthesis.",
        "FxSound Clarity & Ambience pairs a +6.5 dB 3.8 kHz HighShelf air lift with a DC-blocked asymmetric harmonic exciter.",
        "3D Haas Surround protects sub-bass (<140 Hz mono-bass lock) alongside 6N1J Warm Tube, Dynamic Punch & Concert Reverb.",
      ],
      bulletsTh: [
        "ViPER Bass (Natural / Pure Punch+ / Subwoofer) รวม LowShelf + Peaking Punch + สังเคราะห์ฮาร์มอนิกซับเบส",
        "FxSound Clarity & Ambience ยกความใสปลายแหลม HighShelf 3.8 kHz (+6.5 dB) คู่กับ Harmonic Exciter แบบกรอง DC",
        "3D Haas Surround ล็อกซับเบส <140 Hz ให้อยู่กลางไม่ฟุ้ง พร้อม 6N1J Warm Tube, Dynamic Punch และ Concert Reverb",
      ],
    },
    {
      id: "spatial",
      img: "images/spatial-hrtf.png",
      titleEn: "Binaural Virtual 7.1 Surround & Custom HRIR / .sofa Spatial Studio",
      titleTh: "ระบบเสียงรอบทิศทาง Virtual 7.1 และโหลดโปรไฟล์ HRIR / .sofa",
      descEn:
        "Project stereo and surround mixes onto an externalized 7.1 virtual speaker ring calibrated to your head width, pinna elevation cues, and room ambience — or load HeSuVi / KEMAR .wav HRIR (2/7/14-ch) and uncompressed .sofa datasets.",
      descTh:
        "จำลองเวทีลำโพง 7.1 รอบทิศทางที่ปรับระยะความกว้างศีรษะ รอยหยักใบหู (Pinna Cues) และเสียงสะท้อนห้องได้ละเอียด พร้อมโหลดไฟล์ HeSuVi / KEMAR .wav HRIR (2/7/14-ch) หรือ Uncompressed .sofa มาประมวลผลผ่าน Partitioned Convolver",
      bulletsEn: [
        "Calibrated KEMAR Reference, Gaming FPS 7.1, Cinema Theater 7.1, and Studio Nearfield binaural ILD & ITD profiles.",
        "Independent LFE subwoofer gain, room ambience mix, and custom head-width (12–22 cm) tuning.",
        "Off-RT loaded HeSuVi / KEMAR .wav HRIR & uncompressed .sofa validation into latency-aligned partitioned FFT convolution.",
      ],
      bulletsTh: [
        "โปรไฟล์ KEMAR Reference, Gaming FPS 7.1, Cinema Theater 7.1 และ Studio Nearfield คำนวณค่าหน่วงต่างหู ITD และเงาศีรษะ ILD แม่นยำ",
        "ปรับระดับซับวูฟเฟอร์ LFE, บรรยากาศห้อง และระยะความกว้างศีรษะ (12–22 ซม.) แยกอิสระ",
        "โหลดและตรวจสอบไฟล์ HeSuVi / KEMAR .wav HRIR หรือ Uncompressed .sofa นอกเธรด RT เข้าสู่ Partitioned FFT Convolution",
      ],
    },
    {
      id: "apps",
      img: "images/per-app-mixer.png",
      titleEn: "Per-App Mixer, Isolated Pre-Master EQ/FX & Smart Output Router",
      titleTh: "มิกเซอร์แยกเสียงรายแอป พร้อม EQ/FX รายโปรแกรมและแยกช่องลำโพง",
      descEn:
        "Capture every application's full process tree via Windows WASAPI Process Loopback with native VSync GPU-composited peak meters, individual 0–150% volume, stereo pan, Solo/Mute, per-app EQ/FX, and per-app hardware output routing.",
      descTh:
        "จับเสียงแยกตามตระกูลโปรเซสของแต่ละโปรแกรมด้วย WASAPI Process Loopback พร้อมแถบวัดเสียง GPU ลื่นตามอัตรารีเฟรชจอ ปรับความดัง 0–150%, Pan ซ้าย/ขวา, Solo/Mute, EQ/FX แยกแอป และเลือกส่งเสียงแต่ละแอปออกคนละลำโพง/หูฟัง",
      bulletsEn: [
        "Cross-App Voice Unmasking automatically ducks vocal bands (315 Hz–4 kHz) on music apps when Discord/LINE speaks.",
        "Filters out audiodg.exe and silent OS/OEM background helpers so only real user applications appear.",
        "Seamless fallback to Priority List primary device whenever a pinned USB DAC or Bluetooth headset disconnects.",
      ],
      bulletsTh: [
        "Cross-App Voice Unmasking กดย่านเสียงร้อง (300 Hz–3.5 kHz) ในเพลงอัตโนมัติเมื่อ Discord หรือ LINE มีเสียงพูด",
        "กรอง audiodg.exe และแอประบบที่ไม่มีเสียงออกอัตโนมัติ แสดงเฉพาะแอปจริงที่กำลังใช้งาน",
        "สลับกลับไปยังอุปกรณ์หลักใน Priority List อัตโนมัติเมื่อหูฟังหรือ USB DAC ที่ปักหมุดไว้ถูกถอดออก",
      ],
    },
    {
      id: "devices",
      img: "images/device-priority.png",
      titleEn: "Device Priority, Dual-Output Mirroring & Audiophile Hardware Engine",
      titleTh: "จัดลำดับอุปกรณ์, ออกเสียงพร้อมกัน 2 ช่อง และเอนจินระดับออดิโอไฟล์",
      descEn:
        "Order your physical outputs once for automatic hot-plug fallback and reconnect promotion. Mirror audio simultaneously to two devices with 0–500 ms Bluetooth Lip-Sync delay, or lock DACs in WASAPI Exclusive Mode.",
      descTh:
        "เรียงลำดับอุปกรณ์หลัก-รองครั้งเดียวเพื่อสลับอัตโนมัติเมื่อเสียบหรือถอด DAC/Bluetooth ออกเสียงพร้อมกัน 2 อุปกรณ์พร้อมหน่วงเวลา 0–500 ms แก้ดีเลย์หูฟังไร้สาย และรองรับ WASAPI Exclusive + Bit-Perfect Bypass",
      bulletsEn: [
        "40 ms click-free raised-cosine fade-in on output switches + 20 ms pre-roll jitter cushion for glitch-free Bluetooth A2DP playback.",
        "WASAPI Exclusive Mode (Float32 / 24-in-32 PCM / 16-bit TPDF Dither) and Pure Direct Bit-Perfect Bypass.",
        "Built-in SHA-256 pinned 1-click WHQL VB-Audio Virtual Cable SetupAPI installer with strict Anti-Feedback Loop protection (zero TrustedPublisher changes).",
      ],
      bulletsTh: [
        "เฟดอิน 40 ms ไร้เสียงป๊อปเมื่อสลับอุปกรณ์ + Pre-roll 20 ms ลดอาการสะดุดสำหรับหูฟัง Bluetooth A2DP",
        "รองรับ WASAPI Exclusive Mode (Float32 / 24-in-32 PCM / 16-bit TPDF Dither) และ Pure Direct Bit-Perfect Bypass",
        "ติดตั้งไดรเวอร์ WHQL VB-Audio Virtual Cable ผ่าน SetupAPI ที่ตรวจ SHA-256 ในตัว พร้อมระบบป้องกันเสียงหอนวนลูป (ไม่แก้ไข TrustedPublisher)",
      ],
    },
    {
      id: "mic",
      img: "images/mic-studio.png",
      titleEn: "AI Microphone Studio (nnnoiseless RNNoise) & Live Vocal Chain",
      titleTh: "สตูดิโอไมโครโฟน AI ตัดเสียงรบกวน (nnnoiseless RNNoise) สด",
      descEn:
        "Eliminate fan hum, mechanical keyboard clicks, and room echo in real time using pure-Rust RNNoise neural denoising paired with live Speech VAD telemetry, 40–180 Hz Rumble HPF, Noise Gate, 6 dB Soft-Knee Broadcast Compressor, and 5-Band Vocal EQ.",
      descTh:
        "ตัดเสียงพัดลม เสียงคีย์บอร์ด และเสียงก้องห้องแบบเรียลไทม์ด้วยโครงข่ายประสาทเทียม RNNoise ภาษา Rust แท้ คู่กับมาตรวัด Speech VAD สด, Rumble HPF 40–180 Hz, Noise Gate, Broadcast Compressor Soft-Knee 6 dB และ EQ เสียงพูด 5 ย่านความถี่",
      bulletsEn: [
        "Zero external Python/CUDA runtime required — runs natively on CPU inside the Rust audio engine.",
        "Live Speech Voice Activity Detection (VAD) probability meter with adjustable Rumble HPF, Noise Gate, and 6 dB Soft-Knee Compressor.",
        "Pairs cleanly with Foreground Auto-Profile Switching, Global Hotkeys, and Zero-WebView Tray Mode.",
      ],
      bulletsTh: [
        "ไม่ต้องลง Python หรือ CUDA เพิ่ม ทำงานบน CPU แบบเนทีฟภายในเอนจิน Rust ล้วน",
        "มาตรวัดตรวจจับเสียงพูด Speech VAD แบบเรียลไทม์ ปรับค่า Rumble HPF, Noise Gate และ Soft-Knee Compressor ได้ละเอียด",
        "ทำงานร่วมกับระบบสลับโปรไฟล์ตามเกมเบื้องหน้า, ปุ่มลัดทั่วระบบ และโหมด Zero-WebView Tray ได้อย่างลงตัว",
      ],
    },
  ];

  let currentLang = "en";
  let currentTab = "studio";

  function detectInitialLang() {
    const params = new URLSearchParams(window.location.search);
    const q = params.get("lang");
    if (q === "th" || q === "en") return q;
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === "th" || saved === "en") return saved;
    const nav = (navigator.language || "").toLowerCase();
    return nav.startsWith("th") ? "th" : "en";
  }

  function applyLang(lang) {
    currentLang = lang === "th" ? "th" : "en";
    localStorage.setItem(STORAGE_KEY, currentLang);
    document.documentElement.lang = currentLang;

    document.title =
      currentLang === "th"
        ? "NadaEQ — สตูดิโอปรับแต่งเสียง EQ, ViPER FX, Spatial 7.1 และแยกเสียงรายแอปสำหรับ Windows"
        : "NadaEQ — Open-Source Windows Real-Time Audio Equalizer, ViPER FX, Spatial 7.1 & Per-App Router";

    document.querySelectorAll("[data-en][data-th]").forEach((el) => {
      const val = el.getAttribute(currentLang === "th" ? "data-th" : "data-en");
      if (val !== null) el.textContent = val;
    });

    const toggleBtn = document.getElementById("lang-toggle-btn");
    if (toggleBtn) {
      toggleBtn.textContent = currentLang === "th" ? "🌐 ไทย (TH)" : "🌐 English (EN)";
    }

    renderStudioPanel(currentTab);
  }

  function renderStudioPanel(tabId) {
    const panel = STUDIO_PANELS.find((p) => p.id === tabId) || STUDIO_PANELS[0];
    currentTab = panel.id;

    document.querySelectorAll(".rack-tab").forEach((btn) => {
      const active = btn.getAttribute("data-tab") === panel.id;
      btn.setAttribute("aria-selected", active ? "true" : "false");
    });

    const img = document.getElementById("rack-image");
    if (img) {
      img.src = panel.img;
      img.alt = currentLang === "th" ? panel.titleTh : panel.titleEn;
    }

    const titleEl = document.getElementById("rack-title");
    const descEl = document.getElementById("rack-desc");
    const bulletsEl = document.getElementById("rack-bullets");

    if (titleEl) titleEl.textContent = currentLang === "th" ? panel.titleTh : panel.titleEn;
    if (descEl) descEl.textContent = currentLang === "th" ? panel.descTh : panel.descEn;
    if (bulletsEl) {
      const items = currentLang === "th" ? panel.bulletsTh : panel.bulletsEn;
      bulletsEl.innerHTML = items
        .map((txt) => `<li><span class="spec-bullet">›</span><span>${txt}</span></li>`)
        .join("");
    }
  }

  function bindEvents() {
    const toggleBtn = document.getElementById("lang-toggle-btn");
    if (toggleBtn) {
      toggleBtn.addEventListener("click", () => {
        applyLang(currentLang === "th" ? "en" : "th");
      });
    }

    const tabs = Array.from(document.querySelectorAll(".rack-tab"));
    tabs.forEach((btn, idx) => {
      btn.addEventListener("click", () => {
        renderStudioPanel(btn.getAttribute("data-tab") || "studio");
      });
      btn.addEventListener("keydown", (ev) => {
        if (ev.key === "ArrowRight") {
          const next = tabs[(idx + 1) % tabs.length];
          next.focus();
          renderStudioPanel(next.getAttribute("data-tab") || "studio");
        } else if (ev.key === "ArrowLeft") {
          const prev = tabs[(idx - 1 + tabs.length) % tabs.length];
          prev.focus();
          renderStudioPanel(prev.getAttribute("data-tab") || "studio");
        }
      });
    });

    document.querySelectorAll("[data-copy-target]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const targetId = btn.getAttribute("data-copy-target");
        const el = targetId ? document.getElementById(targetId) : null;
        if (!el) return;
        try {
          await navigator.clipboard.writeText(el.textContent || "");
          const origEn = btn.getAttribute("data-en") || "Copy";
          const origTh = btn.getAttribute("data-th") || "คัดลอก";
          btn.textContent = currentLang === "th" ? "✓ คัดลอกแล้ว" : "✓ Copied";
          setTimeout(() => {
            btn.textContent = currentLang === "th" ? origTh : origEn;
          }, 1600);
        } catch {
          // Ignore clipboard errors in restricted frames
        }
      });
    });
  }

  document.addEventListener("DOMContentLoaded", () => {
    bindEvents();
    applyLang(detectInitialLang());
  });
})();
