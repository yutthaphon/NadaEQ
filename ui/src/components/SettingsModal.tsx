import React, { useState } from 'react';
import {
  AudioWaveform,
  Cpu,
  Keyboard,
  Plus,
  ShieldCheck,
  Sparkles,
  Trash2,
} from 'lucide-react';
import type {
  AutoSwitchRule,
  EngineSnapshot,
  EqProfile,
  GlobalConfig,
  HearingSafetyConfig,
  HotkeyConfig,
  HrtfProfile,
  ResamplerQuality,
  TargetToneStyle,
} from '../types/nada';

interface Props {
  config: GlobalConfig;
  snapshot: EngineSnapshot;
  factoryPresets: EqProfile[];
  onSaveSettings: (params: {
    destroyWebviewOnClose: boolean;
    startWithWindows: boolean;
    startMinimized: boolean;
    hearingSafety: HearingSafetyConfig;
    hotkeys: HotkeyConfig;
  }) => void;
  onSaveProAudio: (params: {
    resamplerQuality: ResamplerQuality;
    foregroundAutoswitchEnabled: boolean;
    foregroundRules: AutoSwitchRule[];
  }) => void;
  onResetDose: () => void;
}

export const SettingsModal: React.FC<Props> = ({
  config,
  snapshot,
  factoryPresets,
  onSaveSettings,
  onSaveProAudio,
  onResetDose,
}) => {
  const [newExe, setNewExe] = useState('');
  const [newLabel, setNewLabel] = useState('');
  const [newEqPreset, setNewEqPreset] = useState<string>('FPS Footsteps');
  const [newFxPreset, setNewFxPreset] = useState<string>('fxsound_clarity');
  const [newHrtf, setNewHrtf] = useState<string>('gaming_fps71');
  const [newAutoEq, setNewAutoEq] = useState<string>('fps_tactical');

  const resamplerQuality: ResamplerQuality = config.resampler_quality ?? 'fast_cubic';
  const autoSwitchEnabled = Boolean(config.foreground_autoswitch_enabled);
  const autoRules: AutoSwitchRule[] = config.foreground_rules ?? [];

  const push = (
    partial: Partial<{
      destroyWebviewOnClose: boolean;
      startWithWindows: boolean;
      startMinimized: boolean;
      hearingSafety: HearingSafetyConfig;
      hotkeys: HotkeyConfig;
    }>,
  ) => {
    onSaveSettings({
      destroyWebviewOnClose: partial.destroyWebviewOnClose ?? config.destroy_webview_on_close,
      startWithWindows: partial.startWithWindows ?? config.start_with_windows,
      startMinimized: partial.startMinimized ?? config.start_minimized,
      hearingSafety: partial.hearingSafety ?? config.hearing_safety,
      hotkeys: partial.hotkeys ?? config.hotkeys,
    });
  };

  const pushPro = (
    partial: Partial<{
      resamplerQuality: ResamplerQuality;
      foregroundAutoswitchEnabled: boolean;
      foregroundRules: AutoSwitchRule[];
    }>,
  ) => {
    onSaveProAudio({
      resamplerQuality: partial.resamplerQuality ?? resamplerQuality,
      foregroundAutoswitchEnabled: partial.foregroundAutoswitchEnabled ?? autoSwitchEnabled,
      foregroundRules: partial.foregroundRules ?? autoRules,
    });
  };

  const handleAddRule = () => {
    const exe = newExe.trim();
    if (!exe) return;
    const rule: AutoSwitchRule = {
      exe_name: exe.toLowerCase().endsWith('.exe') ? exe : `${exe}.exe`,
      display_name: newLabel.trim() || exe.replace(/\.exe$/i, ''),
      enabled: true,
      eq_preset_name: newEqPreset || null,
      fx_preset_id: newFxPreset || null,
      binaural_profile: (newHrtf as HrtfProfile) || null,
      autoeq_style: (newAutoEq as TargetToneStyle) || null,
    };
    pushPro({
      foregroundAutoswitchEnabled: true,
      foregroundRules: [...autoRules.filter((r) => r.exe_name.toLowerCase() !== rule.exe_name.toLowerCase()), rule],
    });
    setNewExe('');
    setNewLabel('');
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {snapshot.last_warning && (
        <div
          role="alert"
          className="pill-badge warn"
          style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)' }}
        >
          {snapshot.last_warning}
        </div>
      )}
      {/* Feature #5: Foreground App / Game Auto-Profile Switcher */}
      <section className="rack-panel">
        <div className="panel-header" style={{ flexWrap: 'wrap' }}>
          <div className="panel-title-group" style={{ flexWrap: 'wrap' }}>
            <Sparkles size={15} style={{ color: 'var(--sig-autoeq)' }} />
            <h3 className="panel-title">Foreground App / Game Auto-Profile Switching</h3>
            <span className={`pill-badge mono ${snapshot.active_autoswitch_rule ? 'safe' : ''}`}>
              {snapshot.active_autoswitch_rule
                ? snapshot.active_autoswitch_rule
                : `Foreground: ${snapshot.foreground_exe ?? 'Desktop'}`}
            </span>
          </div>

          <button
            className={`btn btn-sm ${autoSwitchEnabled ? 'btn-safe active' : 'btn-primary'}`}
            onClick={() => pushPro({ foregroundAutoswitchEnabled: !autoSwitchEnabled })}
          >
            {autoSwitchEnabled ? 'Auto-Switch ON' : 'Auto-Switch OFF'}
          </button>
        </div>

        <div className="panel-subtitle" style={{ marginBottom: 10 }}>
          สลับ Alt+Tab เข้าเกมหรือโปรแกรมที่ตั้งไว้ แล้วระบบจะสวมโปรไฟล์ EQ + FX Rack + 7.1 HRTF + AutoEQ ให้อัตโนมัติโดยไม่เขียนทับค่าหลัก
        </div>

        {/* Rule Creator Row */}
        <div className="autoswitch-form">
          <input
            className="studio-input mono"
            placeholder="exe เช่น valorant-win64-shipping.exe, vlc.exe"
            value={newExe}
            onChange={(e) => setNewExe(e.target.value)}
          />
          <input
            className="studio-input"
            placeholder="ชื่อเรียก (เช่น VALORANT)"
            value={newLabel}
            onChange={(e) => setNewLabel(e.target.value)}
          />
          <select
            className="studio-select"
            value={newEqPreset}
            onChange={(e) => setNewEqPreset(e.target.value)}
            title="EQ Preset"
          >
            <option value="">EQ: ไม่เปลี่ยน</option>
            {factoryPresets.map((p) => (
              <option key={p.name} value={p.name}>
                EQ: {p.name}
              </option>
            ))}
          </select>
          <select
            className="studio-select"
            value={newFxPreset}
            onChange={(e) => setNewFxPreset(e.target.value)}
            title="FX Rack Preset"
          >
            <option value="">FX: ไม่เปลี่ยน</option>
            <option value="viper_audiophile">FX: ViPER Audiophile</option>
            <option value="fxsound_clarity">FX: FxSound Clarity</option>
            <option value="cinema_3d">FX: Cinema 3D</option>
            <option value="warm_tube_6n1j">FX: 6N1J Warm Tube</option>
            <option value="flat">FX: Off / Flat</option>
          </select>
          <select
            className="studio-select"
            value={newHrtf}
            onChange={(e) => setNewHrtf(e.target.value)}
            title="Virtual 7.1 HRTF Profile"
          >
            <option value="">7.1 HRTF: ไม่เปลี่ยน</option>
            <option value="gaming_fps71">HRTF: Gaming FPS 7.1</option>
            <option value="cinema_theater71">HRTF: Cinema Theater 7.1</option>
            <option value="kemar_standard">HRTF: KEMAR Reference</option>
            <option value="studio_reference">HRTF: Studio Nearfield</option>
          </select>
          <select
            className="studio-select"
            value={newAutoEq}
            onChange={(e) => setNewAutoEq(e.target.value)}
            title="Real-Time AutoEQ Target"
          >
            <option value="">AutoEQ: ไม่เปลี่ยน</option>
            <option value="fps_tactical">AutoEQ: FPS Tactical</option>
            <option value="warm_cinema">AutoEQ: Warm Cinema</option>
            <option value="vocal_clarity">AutoEQ: Vocal Clarity</option>
            <option value="balanced">AutoEQ: Balanced</option>
          </select>
          <button className="btn btn-sm btn-primary" onClick={handleAddRule}>
            <Plus size={12} /> Add Rule
          </button>
        </div>

        {/* Quick-Add from Live Foreground Window */}
        {snapshot.foreground_exe && (
          <div style={{ marginTop: 8, display: 'flex', alignItems: 'center', gap: 8 }}>
            <button
              className="btn btn-sm"
              onClick={() => {
                setNewExe(snapshot.foreground_exe ?? '');
                setNewLabel((snapshot.foreground_exe ?? '').replace(/\.exe$/i, ''));
              }}
            >
              ใช้หน้าต่างล่าสุด: {snapshot.foreground_exe}
            </button>
          </div>
        )}

        {/* Active Auto-Switch Rules List */}
        {autoRules.length > 0 && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginTop: 10 }}>
            {autoRules.map((rule) => (
              <div key={rule.exe_name} className="autoswitch-row">
                <div>
                  <span style={{ fontWeight: 600 }}>{rule.display_name || rule.exe_name}</span>{' '}
                  <span className="panel-subtitle mono">({rule.exe_name})</span>
                </div>
                <div style={{ display: 'flex', gap: 5, flexWrap: 'wrap' }}>
                  {rule.eq_preset_name && (
                    <span className="pill-badge accent">EQ: {rule.eq_preset_name}</span>
                  )}
                  {rule.fx_preset_id && (
                    <span className="pill-badge warn">FX: {rule.fx_preset_id}</span>
                  )}
                  {rule.binaural_profile && (
                    <span className="pill-badge safe">HRTF: {rule.binaural_profile}</span>
                  )}
                  {rule.autoeq_style && (
                    <span className="pill-badge">AutoEQ: {rule.autoeq_style}</span>
                  )}
                </div>
                <div style={{ display: 'flex', gap: 5 }}>
                  <button
                    className={`btn btn-sm ${rule.enabled ? 'btn-safe active' : ''}`}
                    onClick={() =>
                      pushPro({
                        foregroundRules: autoRules.map((r) =>
                          r.exe_name === rule.exe_name ? { ...r, enabled: !r.enabled } : r,
                        ),
                      })
                    }
                  >
                    {rule.enabled ? 'ON' : 'OFF'}
                  </button>
                  <button
                    className="btn btn-sm btn-danger"
                    aria-label={`Delete auto-switch rule for ${rule.display_name || rule.exe_name}`}
                    onClick={() =>
                      pushPro({
                        foregroundRules: autoRules.filter((r) => r.exe_name !== rule.exe_name),
                      })
                    }
                  >
                    <Trash2 size={12} />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      <div className="studio-controls-grid">
        {/* Feature #6: 256-Tap Ultra-Linear Sinc Resampler Engine */}
        <section className="rack-panel">
          <div className="panel-header">
            <div className="panel-title-group">
              <AudioWaveform size={15} style={{ color: 'var(--sig-autoeq)' }} />
              <h3 className="panel-title">Audiophile Resampler Engine</h3>
            </div>
            <span className="pill-badge accent mono">RUBATO 5.1</span>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {(
              [
                [
                  'fast_cubic',
                  'Fast Sinc-48 (Anti-Aliased)',
                  'Blackman-Harris 48-Tap Sinc ใช้ CPU ต่ำมาก (<0.2%) เหมาะกับงานทั่วไปและเกมหลายแอป',
                ],
                [
                  'high_sinc128',
                  'High Precision 128-Tap Sinc',
                  'Blackman-Harris 128-Tap ลด Aliasing ระดับสตูดิโอ',
                ],
                [
                  'audiophile_sinc256',
                  'Audiophile 256-Tap Ultra-Linear Sinc',
                  'Blackman-Harris2 256-Tap Oversampling 256× คมชัดสูงสุดสำหรับ Hi-Res USB DAC',
                ],
              ] as [ResamplerQuality, string, string][]
            ).map(([q, title, desc]) => (
              <button
                key={q}
                className={`btn ${resamplerQuality === q ? 'btn-primary' : ''}`}
                style={{
                  justifyContent: 'flex-start',
                  textAlign: 'left',
                  padding: '8px 10px',
                  whiteSpace: 'normal',
                  width: '100%',
                }}
                onClick={() => pushPro({ resamplerQuality: q })}
              >
                <div>
                  <div style={{ fontWeight: 600 }}>{title}</div>
                  <div className="panel-subtitle">{desc}</div>
                </div>
              </button>
            ))}
          </div>
        </section>

        {/* Tauri v2 Extreme Performance & Tray Optimization */}
        <section className="rack-panel">
          <div className="panel-header">
            <div className="panel-title-group">
              <Cpu size={15} style={{ color: 'var(--sig-accent)' }} />
              <h3 className="panel-title">Tauri v2 Optimization &amp; System Tray</h3>
            </div>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <label style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <div>
                <div style={{ fontWeight: 600 }}>Zero-WebView Background Mode</div>
                <div className="panel-subtitle">
                  ทำลายหน้าต่าง WebView2 เมื่อพับลง Tray คืนแรม UI 100% เหลือเฉพาะ Rust Audio Engine (~15–25 MB)
                </div>
              </div>
              <input
                type="checkbox"
                checked={config.destroy_webview_on_close}
                onChange={(e) => push({ destroyWebviewOnClose: e.target.checked })}
              />
            </label>

            <label style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <div>
                <div style={{ fontWeight: 600 }}>Start with Windows</div>
                <div className="panel-subtitle">เปิดใช้งานอัตโนมัติพร้อม Windows</div>
              </div>
              <input
                type="checkbox"
                checked={config.start_with_windows}
                onChange={(e) => push({ startWithWindows: e.target.checked })}
              />
            </label>

            <label style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <div>
                <div style={{ fontWeight: 600 }}>Start Minimized to Tray</div>
                <div className="panel-subtitle">เริ่มทำงานเงียบๆ ใน System Tray โดยไม่เด้งหน้าต่าง</div>
              </div>
              <input
                type="checkbox"
                checked={config.start_minimized}
                onChange={(e) => push({ startMinimized: e.target.checked })}
              />
            </label>
          </div>
        </section>

        {/* Hearing Safe Dose Monitor Calibration */}
        <section className="rack-panel">
          <div className="panel-header">
            <div className="panel-title-group">
              <ShieldCheck size={15} style={{ color: 'var(--sig-safe)' }} />
              <h3 className="panel-title">Hearing Safe Dose Monitor (NIOSH 85 dB)</h3>
            </div>
            <button className="btn btn-sm" onClick={onResetDose}>
              Reset Dose
            </button>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <label style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span>เปิดใช้งานตัววัดพลังงานเสียงสะสมถนอมหู</span>
              <input
                type="checkbox"
                checked={config.hearing_safety.enabled}
                onChange={(e) =>
                  push({
                    hearingSafety: { ...config.hearing_safety, enabled: e.target.checked },
                  })
                }
              />
            </label>

            <div>
              <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11 }}>
                <span>0 dBFS Headphone Reference SPL</span>
                <span className="mono">{config.hearing_safety.reference_spl_0dbfs} dB SPL</span>
              </div>
              <input
                type="range"
                className="studio-slider"
                style={{ width: '100%' }}
                min={85}
                max={115}
                step={1}
                value={config.hearing_safety.reference_spl_0dbfs}
                onChange={(e) =>
                  push({
                    hearingSafety: {
                      ...config.hearing_safety,
                      reference_spl_0dbfs: parseFloat(e.target.value),
                    },
                  })
                }
              />
            </div>

            <div>
              <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11 }}>
                <span>Safe 8-Hour Exposure Limit</span>
                <span className="mono">{config.hearing_safety.safe_limit_db} dBA</span>
              </div>
              <input
                type="range"
                className="studio-slider"
                style={{ width: '100%' }}
                min={75}
                max={90}
                step={1}
                value={config.hearing_safety.safe_limit_db}
                onChange={(e) =>
                  push({
                    hearingSafety: {
                      ...config.hearing_safety,
                      safe_limit_db: parseFloat(e.target.value),
                    },
                  })
                }
              />
            </div>
          </div>
        </section>

        {/* Global Hotkeys */}
        <section className="rack-panel">
          <div className="panel-header">
            <div className="panel-title-group">
              <Keyboard size={15} style={{ color: 'var(--sig-warn)' }} />
              <h3 className="panel-title">Global Hotkeys (In-Game Control)</h3>
            </div>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {(
              [
                ['toggle_master_bypass', 'Toggle Global EQ Bypass'],
                ['toggle_night_mode', 'Toggle Night Mode (LUFS)'],
                ['toggle_autoeq', 'Toggle Real-Time AutoEQ'],
                ['cycle_priority_device', 'Cycle Priority Output Device'],
              ] as const
            ).map(([key, label]) => (
              <div key={key} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <label htmlFor={`hotkey-${key}`} style={{ fontSize: 12 }}>{label}</label>
                <input
                  id={`hotkey-${key}`}
                  aria-label={label}
                  className="studio-input mono"
                  style={{ width: 135, textAlign: 'center' }}
                  value={config.hotkeys[key]}
                  onChange={(e) =>
                    push({ hotkeys: { ...config.hotkeys, [key]: e.target.value } })
                  }
                />
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
};
