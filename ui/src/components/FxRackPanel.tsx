import React from 'react';
import {
  AlertTriangle,
  Disc3,
  Flame,
  Orbit,
  Power,
  RotateCcw,
  Sparkles,
  Volume2,
  Waves,
} from 'lucide-react';
import { useI18n, type TranslationKey } from '../i18n';
import { formatDeviceName } from '../i18n/formatters';
import { RotaryKnob } from './RotaryKnob';
import {
  DEFAULT_FX_RACK,
  type AppRule,
  type BassMode,
  type DeviceProfile,
  type EngineSnapshot,
  type FxRackConfig,
  type GlobalConfig,
} from '../types/nada';

interface Props {
  config: GlobalConfig;
  snapshot: EngineSnapshot;
  editTarget: { kind: 'device'; id: string } | { kind: 'app'; exeKey: string };
  onSelectTarget: (target: { kind: 'device'; id: string } | { kind: 'app'; exeKey: string }) => void;
  onUpdateDeviceProfile: (profile: DeviceProfile) => void;
  onUpdateAppRule: (rule: AppRule) => void;
}

interface FxPreset {
  id: string;
  labelKey: TranslationKey;
  descKey: TranslationKey;
  fx: FxRackConfig;
}

const FX_PRESETS: FxPreset[] = [
  {
    id: 'viper_audiophile',
    labelKey: 'fx.presetViperLabel',
    descKey: 'fx.presetViperDesc',
    fx: {
      ...DEFAULT_FX_RACK,
      enabled: true,
      bass_enabled: true,
      bass_mode: 'natural',
      bass_freq_hz: 70,
      bass_boost: 0.42,
      clarity_enabled: true,
      clarity_amount: 0.36,
      ambience_amount: 0.22,
      surround_enabled: true,
      stereo_width: 1.18,
      haas_delay_ms: 1.5,
      tube_enabled: true,
      tube_drive: 0.24,
      analog_warmth: 0.38,
      dynamic_boost_enabled: true,
      dynamic_punch: 0.28,
      reverb_enabled: false,
      reverb_room_size: 0.38,
      reverb_mix: 0.12,
    },
  },
  {
    id: 'fxsound_clarity',
    labelKey: 'fx.presetFxSoundLabel',
    descKey: 'fx.presetFxSoundDesc',
    fx: {
      ...DEFAULT_FX_RACK,
      enabled: true,
      bass_enabled: true,
      bass_mode: 'pure_punch',
      bass_freq_hz: 80,
      bass_boost: 0.54,
      clarity_enabled: true,
      clarity_amount: 0.56,
      ambience_amount: 0.36,
      surround_enabled: true,
      stereo_width: 1.32,
      haas_delay_ms: 2.0,
      tube_enabled: false,
      tube_drive: 0.0,
      analog_warmth: 0.2,
      dynamic_boost_enabled: true,
      dynamic_punch: 0.46,
      reverb_enabled: false,
      reverb_room_size: 0.42,
      reverb_mix: 0.14,
    },
  },
  {
    id: 'cinema_3d',
    labelKey: 'fx.presetCinemaLabel',
    descKey: 'fx.presetCinemaDesc',
    fx: {
      ...DEFAULT_FX_RACK,
      enabled: true,
      bass_enabled: true,
      bass_mode: 'subwoofer',
      bass_freq_hz: 62,
      bass_boost: 0.58,
      clarity_enabled: true,
      clarity_amount: 0.30,
      ambience_amount: 0.44,
      surround_enabled: true,
      stereo_width: 1.56,
      haas_delay_ms: 5.5,
      tube_enabled: false,
      tube_drive: 0.12,
      analog_warmth: 0.25,
      dynamic_boost_enabled: true,
      dynamic_punch: 0.35,
      reverb_enabled: true,
      reverb_room_size: 0.58,
      reverb_mix: 0.24,
    },
  },
  {
    id: 'warm_tube_6n1j',
    labelKey: 'fx.presetTubeLabel',
    descKey: 'fx.presetTubeDesc',
    fx: {
      ...DEFAULT_FX_RACK,
      enabled: true,
      bass_enabled: true,
      bass_mode: 'natural',
      bass_freq_hz: 85,
      bass_boost: 0.28,
      clarity_enabled: true,
      clarity_amount: 0.14,
      ambience_amount: 0.20,
      surround_enabled: false,
      stereo_width: 1.08,
      haas_delay_ms: 0.0,
      tube_enabled: true,
      tube_drive: 0.52,
      analog_warmth: 0.68,
      dynamic_boost_enabled: false,
      dynamic_punch: 0.15,
      reverb_enabled: true,
      reverb_room_size: 0.36,
      reverb_mix: 0.14,
    },
  },
  {
    id: 'concert_hall',
    labelKey: 'fx.presetHallLabel',
    descKey: 'fx.presetHallDesc',
    fx: {
      ...DEFAULT_FX_RACK,
      enabled: true,
      bass_enabled: true,
      bass_mode: 'natural',
      bass_freq_hz: 70,
      bass_boost: 0.22,
      clarity_enabled: true,
      clarity_amount: 0.28,
      ambience_amount: 0.48,
      surround_enabled: true,
      stereo_width: 1.42,
      haas_delay_ms: 4.0,
      tube_enabled: true,
      tube_drive: 0.15,
      analog_warmth: 0.30,
      dynamic_boost_enabled: false,
      dynamic_punch: 0.0,
      reverb_enabled: true,
      reverb_room_size: 0.78,
      reverb_mix: 0.34,
    },
  },
];

export const FxRackPanel: React.FC<Props> = ({
  config,
  snapshot,
  editTarget,
  onSelectTarget,
  onUpdateDeviceProfile,
  onUpdateAppRule,
}) => {
  const { t } = useI18n();
  const primaryDevId =
    snapshot.active_primary_device_id ??
    snapshot.devices.find((d) => !d.is_designated_sink)?.device_id ??
    Object.keys(config.devices)[0] ??
    '';

  const resolvedDevId =
    editTarget.kind === 'device' ? editTarget.id || primaryDevId : primaryDevId;

  const activeDeviceProfile: DeviceProfile | null =
    editTarget.kind === 'device'
      ? config.devices[resolvedDevId] ?? null
      : config.devices[primaryDevId] ?? null;

  const activeAppRule: AppRule | null =
    editTarget.kind === 'app'
      ? config.app_rules[editTarget.exeKey] ??
        snapshot.active_apps.find((a) => a.exe_name.toLowerCase() === editTarget.exeKey)?.rule ??
        null
      : null;

  const targetMissing =
    (editTarget.kind === 'device' && resolvedDevId !== '' && activeDeviceProfile === null) ||
    (editTarget.kind === 'app' && activeAppRule === null);

  const isAppMode = editTarget.kind === 'app' && activeAppRule !== null;

  const fx: FxRackConfig = isAppMode
    ? activeAppRule!.fx_rack ?? DEFAULT_FX_RACK
    : activeDeviceProfile?.fx_rack ?? DEFAULT_FX_RACK;

  const pushFx = (nextFx: FxRackConfig) => {
    if (targetMissing) return;
    if (isAppMode && activeAppRule) {
      onUpdateAppRule({ ...activeAppRule, fx_rack: nextFx });
    } else if (activeDeviceProfile) {
      onUpdateDeviceProfile({ ...activeDeviceProfile, fx_rack: nextFx });
    }
  };

  const patchFx = (patch: Partial<FxRackConfig>) => {
    pushFx({ ...fx, ...patch });
  };

  const targetValue =
    editTarget.kind === 'app'
      ? `app:${editTarget.exeKey}`
      : `dev:${resolvedDevId}`;

  const rackOff = !fx.enabled || targetMissing;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {/* Rack Header, Target Scope, Master Power & Instant Presets */}
      <section className="rack-panel">
        {targetMissing && (
          <div
            role="alert"
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 10,
              marginBottom: 10,
              padding: '8px 12px',
              borderRadius: 'var(--radius-sm)',
              background: 'rgba(245, 158, 11, 0.12)',
              border: '1px solid rgba(245, 158, 11, 0.45)',
              color: '#fde68a',
              fontSize: 12,
            }}
          >
            <span style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <AlertTriangle size={14} style={{ color: '#fbbf24' }} />
              {t('banners.targetMissingDeviceOrApp')}
            </span>
            {primaryDevId && (
              <button
                className="btn btn-sm btn-primary"
                onClick={() => onSelectTarget({ kind: 'device', id: primaryDevId })}
              >
                {t('common.switchToPrimary')}
              </button>
            )}
          </div>
        )}
        <div className="panel-header" style={{ flexWrap: 'wrap' }}>
          <div className="panel-title-group">
            <Disc3 size={16} style={{ color: 'var(--sig-accent)' }} />
            <div>
              <h2 className="panel-title">{t('fx.title')}</h2>
              <div className="panel-subtitle">
                {t('fx.subtitle')}
              </div>
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <select
              className="studio-select"
              value={targetValue}
              onChange={(e) => {
                const v = e.target.value;
                if (v.startsWith('app:')) {
                  onSelectTarget({ kind: 'app', exeKey: v.slice(4) });
                } else {
                  onSelectTarget({ kind: 'device', id: v.slice(4) });
                }
              }}
              title={t('fx.targetTooltip')}
            >
              <optgroup label={t('fx.groupMasterFx')}>
                {snapshot.devices
                  .filter((d) => !d.is_designated_sink)
                  .map((d) => (
                    <option key={d.device_id} value={`dev:${d.device_id}`}>
                      {t('fx.masterOption', { name: formatDeviceName(d.device_id, d.friendly_name, t) })}
                    </option>
                  ))}
              </optgroup>
              {snapshot.active_apps.length > 0 && (
                <optgroup label={t('fx.groupAppFx')}>
                  {snapshot.active_apps.map((a) => (
                    <option key={a.exe_name} value={`app:${a.exe_name.toLowerCase()}`}>
                      {t('fx.appOption', { name: a.display_name, exe: a.exe_name })}
                    </option>
                  ))}
                </optgroup>
              )}
            </select>

            <button
              className={`btn ${fx.enabled ? 'btn-safe active' : 'btn-primary'}`}
              disabled={targetMissing}
              aria-pressed={fx.enabled}
              onClick={() => patchFx({ enabled: !fx.enabled })}
              title={t('fx.rackToggleTooltip')}
            >
              <Power size={13} />
              {fx.enabled ? t('fx.rackOn') : t('fx.rackOff')}
            </button>

            <button
              className="btn btn-sm"
              disabled={targetMissing}
              onClick={() => pushFx({ ...DEFAULT_FX_RACK, enabled: fx.enabled })}
              title={t('fx.resetTooltip')}
            >
              <RotateCcw size={12} /> {t('common.resetFlat')}
            </button>
          </div>
        </div>

        {/* One-Click Signature FX Presets */}
        <div className="fx-preset-bar">
          <span className="panel-subtitle mono" style={{ marginRight: 4 }}>
            {t('fx.presetsLabel')}
          </span>
          {FX_PRESETS.map((preset) => (
            <button
              key={preset.id}
              className="btn btn-sm"
              title={t(preset.descKey)}
              onClick={() => pushFx(preset.fx)}
            >
              <Sparkles size={11} /> {t(preset.labelKey)}
            </button>
          ))}
        </div>
      </section>

      {/* 5 Hardware Effect Rack Cards */}
      <div className="fx-rack-grid">
        {/* Module 1: ViPER Bass & Sub-Harmonic Synth */}
        <section className={`fx-module-card ${!rackOff && fx.bass_enabled ? 'is-live' : ''}`}>
          <div className="fx-module-head">
            <div className="fx-module-title">
              <Volume2 size={15} style={{ color: 'var(--sig-bass)' }} />
              <div>
                <div className="fx-module-name">{t('fx.bassTitle')}</div>
                <div className="panel-subtitle">{t('fx.bassSubtitle')}</div>
              </div>
            </div>
            <button
              className={`btn btn-sm ${fx.bass_enabled ? 'btn-warn active' : ''}`}
              disabled={rackOff}
              onClick={() => patchFx({ bass_enabled: !fx.bass_enabled })}
            >
              {fx.bass_enabled ? t('common.on') : t('common.off')}
            </button>
          </div>

          <div className="fx-mode-pills">
            {(
              [
                ['natural', t('fx.bassModeNatural')],
                ['pure_punch', t('fx.bassModePurePunch')],
                ['subwoofer', t('fx.bassModeSubwoofer')],
              ] as [BassMode, string][]
            ).map(([mode, label]) => (
              <button
                key={mode}
                className={`btn btn-sm ${fx.bass_mode === mode ? 'btn-primary' : ''}`}
                disabled={rackOff || !fx.bass_enabled}
                onClick={() => patchFx({ bass_mode: mode })}
              >
                {label}
              </button>
            ))}
          </div>

          <div className="fx-knobs-row">
            <RotaryKnob
              label={t('fx.bassBoost')}
              value={fx.bass_boost}
              min={0}
              max={1}
              step={0.01}
              defaultValue={0}
              disabled={rackOff || !fx.bass_enabled}
              accentVar="var(--sig-bass)"
              formatValue={(v) => `+${Math.round(v * 100)}%`}
              onChange={(v) => patchFx({ bass_boost: v })}
            />
            <RotaryKnob
              label={t('fx.subFreq')}
              value={fx.bass_freq_hz}
              min={40}
              max={140}
              step={1}
              defaultValue={75}
              disabled={rackOff || !fx.bass_enabled}
              accentVar="var(--sig-bass)"
              formatValue={(v) => `${Math.round(v)} Hz`}
              onChange={(v) => patchFx({ bass_freq_hz: v })}
            />
          </div>
        </section>

        {/* Module 2: FxSound Clarity & Ambience Exciter */}
        <section className={`fx-module-card ${!rackOff && fx.clarity_enabled ? 'is-live' : ''}`}>
          <div className="fx-module-head">
            <div className="fx-module-title">
              <Sparkles size={15} style={{ color: 'var(--sig-accent)' }} />
              <div>
                <div className="fx-module-name">{t('fx.clarityTitle')}</div>
                <div className="panel-subtitle">{t('fx.claritySubtitle')}</div>
              </div>
            </div>
            <button
              className={`btn btn-sm ${fx.clarity_enabled ? 'btn-primary' : ''}`}
              disabled={rackOff}
              onClick={() => patchFx({ clarity_enabled: !fx.clarity_enabled })}
            >
              {fx.clarity_enabled ? t('common.on') : t('common.off')}
            </button>
          </div>

          <div className="fx-knobs-row" style={{ marginTop: 'auto' }}>
            <RotaryKnob
              label={t('fx.clarity')}
              value={fx.clarity_amount}
              min={0}
              max={1}
              step={0.01}
              defaultValue={0}
              disabled={rackOff || !fx.clarity_enabled}
              accentVar="var(--sig-accent)"
              formatValue={(v) => `${Math.round(v * 100)}%`}
              onChange={(v) => patchFx({ clarity_amount: v })}
            />
            <RotaryKnob
              label={t('fx.ambience')}
              value={fx.ambience_amount}
              min={0}
              max={1}
              step={0.01}
              defaultValue={0}
              disabled={rackOff || !fx.clarity_enabled}
              accentVar="var(--sig-accent)"
              formatValue={(v) => `${Math.round(v * 100)}%`}
              onChange={(v) => patchFx({ ambience_amount: v })}
            />
          </div>
        </section>

        {/* Module 3: 3D Haas Surround & Soundstage */}
        <section className={`fx-module-card ${!rackOff && fx.surround_enabled ? 'is-live' : ''}`}>
          <div className="fx-module-head">
            <div className="fx-module-title">
              <Orbit size={15} style={{ color: 'var(--sig-autoeq)' }} />
              <div>
                <div className="fx-module-name">{t('fx.surroundTitle')}</div>
                <div className="panel-subtitle">{t('fx.surroundSubtitle')}</div>
              </div>
            </div>
            <button
              className={`btn btn-sm ${fx.surround_enabled ? 'btn-primary' : ''}`}
              disabled={rackOff}
              onClick={() => patchFx({ surround_enabled: !fx.surround_enabled })}
            >
              {fx.surround_enabled ? t('common.on') : t('common.off')}
            </button>
          </div>

          <div className="fx-knobs-row" style={{ marginTop: 'auto' }}>
            <RotaryKnob
              label={t('fx.stereoWidth')}
              value={fx.stereo_width}
              min={0}
              max={2}
              step={0.02}
              defaultValue={1.0}
              disabled={rackOff || !fx.surround_enabled}
              accentVar="var(--sig-autoeq)"
              formatValue={(v) => `${v.toFixed(2)}×`}
              onChange={(v) => patchFx({ stereo_width: v })}
            />
            <RotaryKnob
              label={t('fx.haasDelay')}
              value={fx.haas_delay_ms}
              min={0}
              max={15}
              step={0.5}
              defaultValue={0}
              disabled={rackOff || !fx.surround_enabled}
              accentVar="var(--sig-autoeq)"
              formatValue={(v) => `${v.toFixed(1)} ms`}
              onChange={(v) => patchFx({ haas_delay_ms: v })}
            />
          </div>
        </section>

        {/* Module 4: 6N1J Tube Simulator & Analog Warmth */}
        <section className={`fx-module-card ${!rackOff && fx.tube_enabled ? 'is-live' : ''}`}>
          <div className="fx-module-head">
            <div className="fx-module-title">
              <Flame size={15} style={{ color: 'var(--sig-unmask)' }} />
              <div>
                <div className="fx-module-name">{t('fx.tubeTitle')}</div>
                <div className="panel-subtitle">{t('fx.tubeSubtitle')}</div>
              </div>
            </div>
            <button
              className={`btn btn-sm ${fx.tube_enabled ? 'btn-warn active' : ''}`}
              disabled={rackOff}
              onClick={() => patchFx({ tube_enabled: !fx.tube_enabled })}
            >
              {fx.tube_enabled ? t('common.on') : t('common.off')}
            </button>
          </div>

          <div className="fx-knobs-row" style={{ marginTop: 'auto' }}>
            <RotaryKnob
              label={t('fx.tubeDrive')}
              value={fx.tube_drive}
              min={0}
              max={1}
              step={0.01}
              defaultValue={0}
              disabled={rackOff || !fx.tube_enabled}
              accentVar="var(--sig-unmask)"
              formatValue={(v) => `${Math.round(v * 100)}%`}
              onChange={(v) => patchFx({ tube_drive: v })}
            />
            <RotaryKnob
              label={t('fx.analogWarmth')}
              value={fx.analog_warmth}
              min={0}
              max={1}
              step={0.01}
              defaultValue={0.25}
              disabled={rackOff || !fx.tube_enabled}
              accentVar="var(--sig-unmask)"
              formatValue={(v) => `${Math.round(v * 100)}%`}
              onChange={(v) => patchFx({ analog_warmth: v })}
            />
          </div>
        </section>

        {/* Module 5: FxSound Dynamic Boost & Wavelet Room Reverb */}
        <section
          className={`fx-module-card fx-module-wide ${
            !rackOff && (fx.dynamic_boost_enabled || fx.reverb_enabled) ? 'is-live' : ''
          }`}
        >
          <div className="fx-module-head">
            <div className="fx-module-title">
              <Waves size={15} style={{ color: 'var(--sig-mid)' }} />
              <div>
                <div className="fx-module-name">{t('fx.dynamicTitle')}</div>
                <div className="panel-subtitle">{t('fx.dynamicSubtitle')}</div>
              </div>
            </div>
            <div style={{ display: 'flex', gap: 5 }}>
              <button
                className={`btn btn-sm ${fx.dynamic_boost_enabled ? 'btn-safe active' : ''}`}
                disabled={rackOff}
                onClick={() => patchFx({ dynamic_boost_enabled: !fx.dynamic_boost_enabled })}
              >
                {t('fx.punchBtn', { state: fx.dynamic_boost_enabled ? t('common.on') : t('common.off') })}
              </button>
              <button
                className={`btn btn-sm ${fx.reverb_enabled ? 'btn-safe active' : ''}`}
                disabled={rackOff}
                onClick={() => patchFx({ reverb_enabled: !fx.reverb_enabled })}
              >
                {t('fx.reverbBtn', { state: fx.reverb_enabled ? t('common.on') : t('common.off') })}
              </button>
            </div>
          </div>

          <div className="fx-knobs-row" style={{ marginTop: 'auto' }}>
            <RotaryKnob
              label={t('fx.dynamicPunch')}
              value={fx.dynamic_punch}
              min={0}
              max={1}
              step={0.01}
              defaultValue={0}
              disabled={rackOff || !fx.dynamic_boost_enabled}
              accentVar="var(--sig-mid)"
              formatValue={(v) => `${Math.round(v * 100)}%`}
              onChange={(v) => patchFx({ dynamic_punch: v })}
            />
            <RotaryKnob
              label={t('fx.roomSize')}
              value={fx.reverb_room_size}
              min={0}
              max={1}
              step={0.01}
              defaultValue={0.45}
              disabled={rackOff || !fx.reverb_enabled}
              accentVar="var(--sig-mid)"
              formatValue={(v) => `${Math.round(v * 100)}%`}
              onChange={(v) => patchFx({ reverb_room_size: v })}
            />
            <RotaryKnob
              label={t('fx.reverbMix')}
              value={fx.reverb_mix}
              min={0}
              max={0.6}
              step={0.01}
              defaultValue={0.18}
              disabled={rackOff || !fx.reverb_enabled}
              accentVar="var(--sig-mid)"
              formatValue={(v) => `${Math.round(v * 100)}%`}
              onChange={(v) => patchFx({ reverb_mix: v })}
            />
          </div>
        </section>
      </div>
    </div>
  );
};
