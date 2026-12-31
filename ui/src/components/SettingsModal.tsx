import React, { useState } from 'react';
import {
  AudioWaveform,
  Cpu,
  Globe,
  Keyboard,
  Plus,
  ShieldCheck,
  Sparkles,
  Trash2,
} from 'lucide-react';
import { useI18n } from '../i18n';
import {
  formatAutoSwitchLabel,
  formatBackendWarning,
  formatPresetName,
} from '../i18n/formatters';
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
  languagePref: string;
  onChangeLanguage: (lang: string) => void;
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
  onToggleAutoCheckUpdates?: (enabled: boolean) => void;
  onResetDose: () => void;
}

export const SettingsModal: React.FC<Props> = ({
  config,
  snapshot,
  factoryPresets,
  languagePref,
  onChangeLanguage,
  onSaveSettings,
  onSaveProAudio,
  onToggleAutoCheckUpdates,
  onResetDose,
}) => {
  const { t, locale, availableLocales } = useI18n();
  const [newExe, setNewExe] = useState('');
  const [newLabel, setNewLabel] = useState('');
  const [newEqPreset, setNewEqPreset] = useState<string>('FPS Footsteps');
  const [newFxPreset, setNewFxPreset] = useState<string>('fxsound_clarity');
  const [newHrtf, setNewHrtf] = useState<string>('gaming_fps71');
  const [newAutoEq, setNewAutoEq] = useState<string>('fps_tactical');

  const resamplerQuality: ResamplerQuality = config.resampler_quality ?? 'fast_cubic';
  const autoSwitchEnabled = Boolean(config.foreground_autoswitch_enabled);
  const autoRules: AutoSwitchRule[] = config.foreground_rules ?? [];
  const activeLocaleInfo = availableLocales.find((l) => l.code === locale) ?? availableLocales[0];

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
      foregroundRules: [
        ...autoRules.filter((r) => r.exe_name.toLowerCase() !== rule.exe_name.toLowerCase()),
        rule,
      ],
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
          {formatBackendWarning(snapshot.last_warning, t)}
        </div>
      )}

      {/* Display Language Studio Card */}
      <section className="rack-panel">
        <div className="panel-header" style={{ flexWrap: 'wrap' }}>
          <div className="panel-title-group">
            <Globe size={15} style={{ color: 'var(--sig-accent)' }} />
            <div>
              <h3 className="panel-title">{t('settings.languageTitle')}</h3>
              <div className="panel-subtitle">{t('settings.languageSubtitle')}</div>
            </div>
          </div>
          <span className="pill-badge safe mono">
            {t('settings.languageResolved', {
              name: activeLocaleInfo ? `${activeLocaleInfo.nativeName} (${activeLocaleInfo.shortLabel})` : locale.toUpperCase(),
            })}
          </span>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <label htmlFor="settings-language-select" style={{ fontSize: 12, fontWeight: 600 }}>
              {t('settings.languageLabel')}
            </label>
            <select
              id="settings-language-select"
              className="studio-select"
              value={languagePref}
              onChange={(e) => onChangeLanguage(e.target.value)}
            >
              <option value="auto">{t('settings.languageAuto')}</option>
              {availableLocales.map((loc) => (
                <option key={loc.code} value={loc.code}>
                  {loc.nativeName} ({loc.name})
                </option>
              ))}
            </select>
          </div>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            <button
              type="button"
              className={`btn btn-sm ${languagePref === 'auto' ? 'btn-primary' : ''}`}
              aria-pressed={languagePref === 'auto'}
              onClick={() => onChangeLanguage('auto')}
            >
              {t('common.auto')}
            </button>
            {availableLocales.map((loc) => (
              <button
                key={loc.code}
                type="button"
                className={`btn btn-sm ${languagePref === loc.code ? 'btn-primary' : ''}`}
                aria-pressed={languagePref === loc.code}
                onClick={() => onChangeLanguage(loc.code)}
              >
                {loc.shortLabel} • {loc.nativeName}
              </button>
            ))}
          </div>
        </div>
        <div className="panel-subtitle" style={{ marginTop: 8 }}>
          {t('settings.languageTranslatorHint')}
        </div>
      </section>

      {/* Feature #5: Foreground App / Game Auto-Profile Switcher */}
      <section className="rack-panel">
        <div className="panel-header" style={{ flexWrap: 'wrap' }}>
          <div className="panel-title-group" style={{ flexWrap: 'wrap' }}>
            <Sparkles size={15} style={{ color: 'var(--sig-autoeq)' }} />
            <h3 className="panel-title">{t('settings.autoSwitchTitle')}</h3>
            <span className={`pill-badge mono ${snapshot.active_autoswitch_rule ? 'safe' : ''}`}>
              {snapshot.active_autoswitch_rule
                ? formatAutoSwitchLabel(snapshot.active_autoswitch_rule, t)
                : t('settings.autoSwitchForeground', { exe: snapshot.foreground_exe ?? 'Desktop' })}
            </span>
          </div>

          <button
            className={`btn btn-sm ${autoSwitchEnabled ? 'btn-safe active' : 'btn-primary'}`}
            onClick={() => pushPro({ foregroundAutoswitchEnabled: !autoSwitchEnabled })}
          >
            {autoSwitchEnabled ? t('settings.autoSwitchOn') : t('settings.autoSwitchOff')}
          </button>
        </div>

        <div className="panel-subtitle" style={{ marginBottom: 10 }}>
          {t('settings.autoSwitchSubtitle')}
        </div>

        {/* Rule Creator Row */}
        <div className="autoswitch-form">
          <input
            className="studio-input mono"
            placeholder={t('settings.autoSwitchExePlaceholder')}
            value={newExe}
            onChange={(e) => setNewExe(e.target.value)}
          />
          <input
            className="studio-input"
            placeholder={t('settings.autoSwitchLabelPlaceholder')}
            value={newLabel}
            onChange={(e) => setNewLabel(e.target.value)}
          />
          <select
            className="studio-select"
            value={newEqPreset}
            onChange={(e) => setNewEqPreset(e.target.value)}
            title="EQ Preset"
          >
            <option value="">{t('settings.autoSwitchEqUnchanged')}</option>
            {factoryPresets.map((p) => (
              <option key={p.name} value={p.name}>
                EQ: {formatPresetName(p.name, t)}
              </option>
            ))}
          </select>
          <select
            className="studio-select"
            value={newFxPreset}
            onChange={(e) => setNewFxPreset(e.target.value)}
            title="FX Rack Preset"
          >
            <option value="">{t('settings.autoSwitchFxUnchanged')}</option>
            <option value="viper_audiophile">{t('settings.fxOptViper')}</option>
            <option value="fxsound_clarity">{t('settings.fxOptFxSound')}</option>
            <option value="cinema_3d">{t('settings.fxOptCinema')}</option>
            <option value="warm_tube_6n1j">{t('settings.fxOptTube')}</option>
            <option value="flat">{t('settings.fxOptFlat')}</option>
          </select>
          <select
            className="studio-select"
            value={newHrtf}
            onChange={(e) => setNewHrtf(e.target.value)}
            title="Virtual 7.1 HRTF Profile"
          >
            <option value="">{t('settings.autoSwitchHrtfUnchanged')}</option>
            <option value="gaming_fps71">{t('settings.hrtfOptFps')}</option>
            <option value="cinema_theater71">{t('settings.hrtfOptCinema')}</option>
            <option value="kemar_standard">{t('settings.hrtfOptKemar')}</option>
            <option value="studio_reference">{t('settings.hrtfOptStudio')}</option>
          </select>
          <select
            className="studio-select"
            value={newAutoEq}
            onChange={(e) => setNewAutoEq(e.target.value)}
            title="Real-Time AutoEQ Target"
          >
            <option value="">{t('settings.autoSwitchAutoEqUnchanged')}</option>
            <option value="fps_tactical">{t('settings.autoEqOptFps')}</option>
            <option value="warm_cinema">{t('settings.autoEqOptCinema')}</option>
            <option value="vocal_clarity">{t('settings.autoEqOptVocal')}</option>
            <option value="balanced">{t('settings.autoEqOptBalanced')}</option>
          </select>
          <button className="btn btn-sm btn-primary" onClick={handleAddRule}>
            <Plus size={12} /> {t('settings.addRuleBtn')}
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
              {t('settings.useLastWindow', { exe: snapshot.foreground_exe })}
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
                    <span className="pill-badge accent">
                      EQ: {formatPresetName(rule.eq_preset_name, t)}
                    </span>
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
                    {rule.enabled ? t('common.on') : t('common.off')}
                  </button>
                  <button
                    className="btn btn-sm btn-danger"
                    aria-label={t('settings.deleteRuleAria', {
                      name: rule.display_name || rule.exe_name,
                    })}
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
              <h3 className="panel-title">{t('settings.resamplerTitle')}</h3>
            </div>
            <span className="pill-badge accent mono">RUBATO 5.1</span>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {(
              [
                ['fast_cubic', t('settings.resamplerFastTitle'), t('settings.resamplerFastDesc')],
                ['high_sinc128', t('settings.resamplerHighTitle'), t('settings.resamplerHighDesc')],
                [
                  'audiophile_sinc256',
                  t('settings.resamplerAudioTitle'),
                  t('settings.resamplerAudioDesc'),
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
              <h3 className="panel-title">{t('settings.optTitle')}</h3>
            </div>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <label style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <div>
                <div style={{ fontWeight: 600 }}>{t('settings.zeroWebviewTitle')}</div>
                <div className="panel-subtitle">{t('settings.zeroWebviewDesc')}</div>
              </div>
              <input
                type="checkbox"
                checked={config.destroy_webview_on_close}
                onChange={(e) => push({ destroyWebviewOnClose: e.target.checked })}
              />
            </label>

            <label style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <div>
                <div style={{ fontWeight: 600 }}>{t('settings.startWindowsTitle')}</div>
                <div className="panel-subtitle">{t('settings.startWindowsDesc')}</div>
              </div>
              <input
                type="checkbox"
                checked={config.start_with_windows}
                onChange={(e) => push({ startWithWindows: e.target.checked })}
              />
            </label>

            <label style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <div>
                <div style={{ fontWeight: 600 }}>{t('settings.startMinTitle')}</div>
                <div className="panel-subtitle">{t('settings.startMinDesc')}</div>
              </div>
              <input
                type="checkbox"
                checked={config.start_minimized}
                onChange={(e) => push({ startMinimized: e.target.checked })}
              />
            </label>

            {onToggleAutoCheckUpdates && (
              <label style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                <div>
                  <div style={{ fontWeight: 600 }}>{t('settings.autoUpdateTitle')}</div>
                  <div className="panel-subtitle">{t('settings.autoUpdateDesc')}</div>
                </div>
                <input
                  type="checkbox"
                  checked={config.auto_check_updates ?? true}
                  onChange={(e) => onToggleAutoCheckUpdates?.(e.target.checked)}
                />
              </label>
            )}
          </div>
        </section>

        {/* Hearing Safe Dose Monitor Calibration */}
        <section className="rack-panel">
          <div className="panel-header">
            <div className="panel-title-group">
              <ShieldCheck size={15} style={{ color: 'var(--sig-safe)' }} />
              <h3 className="panel-title">{t('settings.hearingTitle')}</h3>
            </div>
            <button className="btn btn-sm" onClick={onResetDose}>
              {t('settings.resetDoseBtn')}
            </button>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <label style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span>{t('settings.hearingEnableLabel')}</span>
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
                <span>{t('settings.refSplLabel')}</span>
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
                <span>{t('settings.safeLimitLabel')}</span>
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
              <h3 className="panel-title">{t('settings.hotkeysTitle')}</h3>
            </div>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {(
              [
                ['toggle_master_bypass', t('settings.hotkeyBypass')],
                ['toggle_night_mode', t('settings.hotkeyNight')],
                ['toggle_autoeq', t('settings.hotkeyAutoEq')],
                ['cycle_priority_device', t('settings.hotkeyCycle')],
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
