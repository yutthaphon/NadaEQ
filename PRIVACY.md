# Privacy Policy — NadaEQ

_Last updated: December 31, 2026_

**NadaEQ** (developed by **Yutthaphon Inchaiya**, open-source under the MIT License) is designed to run entirely on your local Windows computer.

## 1. Data We Do Not Collect
- **No audio recording or upload**: All real-time audio equalization, psychoacoustic FX, spatialization, spectrum analysis, loudness metering, and microphone noise suppression happen strictly in local RAM. NadaEQ never records, stores, or transmits microphone or system audio over the network.
- **No telemetry, analytics, or ads**: NadaEQ contains no tracking SDKs, crash-upload services, advertising frameworks, or user accounts.
- **No personal data collection**: NadaEQ does not collect your name, email address, location, contacts, or browsing history.

## 2. Local Storage
NadaEQ stores user preferences, EQ/FX presets, device priority lists, per-app rules, and crash-safe audio watchdog state locally on your computer under:
- `%APPDATA%\NadaEQ\config.json` (and `.json.bak` backups)
- `%APPDATA%\NadaEQ\watchdog_state.json` (transient crash-recovery journal)

You can inspect or delete these files at any time.

## 3. Network Access
- **Microsoft Store Edition**: Does **not** contact GitHub or any external update server; updates are delivered exclusively through the Microsoft Store.
- **Standalone GitHub / SourceForge Edition**: Optionally checks `https://api.github.com/repos/yutthaphon/NadaEQ/releases/latest` using Windows WinHTTP to notify you of newer releases. This can be disabled in Settings at any time.

## 4. Third-Party Libraries & Code Signing
- Standalone Windows installers distributed via GitHub Releases / SourceForge use **SignPath Foundation** for open-source code signing (`Free code signing on Windows provided by SignPath.io, certificate by SignPath Foundation`).
- Microsoft Store MSIX builds are signed by Microsoft during Store certification.

## 5. Contact
For privacy questions or support, please open an issue at:
- https://github.com/yutthaphon/NadaEQ/issues

---

# นโยบายความเป็นส่วนตัว — NadaEQ (ภาษาไทย)

**NadaEQ** ประมวลผลเสียงทั้งหมดภายในหน่วยความจำ (RAM) บนเครื่อง Windows ของคุณ 100%:
- **ไม่มีการบันทึกหรืออัปโหลดเสียง** จากไมโครโฟนหรือระบบออกนอกเครื่อง
- **ไม่มีระบบติดตาม (Telemetry), Analytics, โฆษณา หรือบัญชีผู้ใช้**
- **จัดเก็บการตั้งค่าเฉพาะในเครื่อง** ที่ `%APPDATA%\NadaEQ\config.json` และสามารถลบได้ทุกเมื่อ
- **รุ่น Microsoft Store** ไม่เชื่อมต่อไปยังเซิร์ฟเวอร์อัปเดตภายนอก (อัปเดตผ่าน Microsoft Store เท่านั้น)
- **ติดต่อสอบถาม**: https://github.com/yutthaphon/NadaEQ/issues
