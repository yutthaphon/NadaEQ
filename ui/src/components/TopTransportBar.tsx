import React, { useRef, useState } from 'react';
import {
  Activity,
  Download,
  Minimize2,
  Power,
  ShieldAlert,
  ShieldCheck,
  Sliders,
  Volume2,
  VolumeX,
  Waves,
  Zap,
} from 'lucide-react';
import { useI18n } from '../i18n';
import { formatDeviceName } from '../i18n/formatters';
import type { DecodedVisFrame, EngineMode, EngineSnapshot, GlobalConfig } from '../types/nada';

interface Props {
  config: GlobalConfig;
  snapshot: EngineSnapshot;
  visHud: {
    lufs: number;
    peakDb: number;
    dosePct: number;
    clipping: boolean;
    hearingWarning: boolean;
    silenceFreeze: boolean;
    systemVolume: number;
    systemMuted: boolean;
  };
  installingDriver: boolean;
  telemetryStale?: boolean;
  appVersion?: string;
  updateVersion?: string | null;
  languagePref: string;
  onChangeLanguage: (lang: string) => void;
  onOpenAbout?: () => void;
  onToggleBypass: () => void;
  onToggleTestSignal: () => void;
  onChangeMode: (mode: EngineMode, sinkId: string | null) => void;
  onInstallDriver: () => void;
  onResetDose: () => void;
  onSetMasterVolume: (vol: number) => void;
  onSetMasterMute: (muted: boolean) => void;
  onMinimizeToTray: () => void;
}

export function extractHudMetrics(frame: DecodedVisFrame | null) {
  if (!frame) {
    return {
      lufs: -70,
      peakDb: -96,
      dosePct: 0,
      clipping: false,
      hearingWarning: false,
      silenceFreeze: false,
      systemVolume: 1,
      systemMuted: false,
    };
  }
  const peak = Math.max(frame.peakL, frame.peakR, 1e-5);
  return {
    lufs: frame.shortTermLufs,
    peakDb: 20 * Math.log10(peak),
    dosePct: frame.hearingDosePercent,
    clipping: frame.clipping,
    hearingWarning: frame.hearingWarning,
    silenceFreeze: frame.silenceFreeze,
    systemVolume: frame.systemVolume,
    systemMuted: frame.systemMuted,
  };
}

export const TopTransportBar: React.FC<Props> = ({
  config,
  snapshot,
  visHud,
  installingDriver,
  telemetryStale,
  appVersion,
  updateVersion,
  languagePref,
  onChangeLanguage,
  onOpenAbout,
  onToggleBypass,
  onToggleTestSignal,
  onChangeMode,
  onInstallDriver,
  onResetDose,
  onSetMasterVolume,
  onSetMasterMute,
  onMinimizeToTray,
}) => {
  const { t, availableLocales } = useI18n();
  const virtualCandidates = snapshot.devices.filter((d) => d.is_virtual_candidate);
  const [draggingVol, setDraggingVol] = useState<number | null>(null);
  const isPointerDraggingRef = useRef(false);
  const lastCommittedVolRef = useRef<{ vol: number; untilMs: number }>({ vol: 1, untilMs: 0 });

  const liveSysVol = visHud.systemVolume ?? snapshot.system_volume ?? 1;
  const liveSysMuted = visHud.systemMuted ?? snapshot.system_muted ?? false;
  const displayVol =
    draggingVol !== null
      ? draggingVol
      : performance.now() < lastCommittedVolRef.current.untilMs
        ? lastCommittedVolRef.current.vol
        : liveSysVol;
  const isEffectivelyMuted = liveSysMuted || displayVol <= 0.001;

  return (
    <header className="transport-bar">
      <div className="brand-cluster">
        <div className="brand-mark">
          <Activity size={17} />
        </div>
        <div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <div className="brand-title">{t('transport.brandTitle')}</div>
            {appVersion && (
              <button
                type="button"
                className="brand-version-btn"
                onClick={onOpenAbout}
                title={t('transport.aboutTooltip')}
              >
                v{appVersion}
              </button>
            )}
            {updateVersion && (
              <button
                type="button"
                className="brand-update-btn"
                onClick={onOpenAbout}
                title={t('transport.updateTooltip', { version: updateVersion })}
              >
                <Download size={10} /> v{updateVersion}
              </button>
            )}
          </div>
          <div className="brand-sub mono">{t('transport.brandSub')}</div>
        </div>
      </div>

      <div className="transport-controls">
        {/* Safe Engine Mode Switcher */}
        <select
          className="studio-select"
          style={{ maxWidth: 168 }}
          value={config.engine_mode}
          onChange={(e) => onChangeMode(e.target.value as EngineMode, config.virtual_sink_id)}
          title={t('transport.modeTooltip')}
        >
          <option value="passive_monitor">{t('transport.modePassive')}</option>
          <option value="active_virtual_sink" disabled={!config.virtual_sink_id}>
            {t('transport.modeActive')}
          </option>
        </select>

        {/* Virtual Sink Selector */}
        <select
          className="studio-select"
          style={{ maxWidth: 152 }}
          value={config.virtual_sink_id ?? ''}
          onChange={(e) => {
            const id = e.target.value || null;
            onChangeMode(id ? config.engine_mode : 'passive_monitor', id);
          }}
          title={t('transport.sinkTooltip')}
        >
          <option value="">{t('transport.sinkUnselected')}</option>
          {virtualCandidates.map((d) => (
            <option key={d.device_id} value={d.device_id}>
              {t('transport.sinkOption', { name: formatDeviceName(d.device_id, d.friendly_name, t) })}
            </option>
          ))}
          {snapshot.devices
            .filter((d) => !d.is_virtual_candidate)
            .map((d) => (
              <option key={d.device_id} value={d.device_id}>
                {t('transport.sinkOtherOption', { name: formatDeviceName(d.device_id, d.friendly_name, t) })}
              </option>
            ))}
        </select>

        {/* 1-Click WHQL Virtual Driver Installer when no virtual cable is detected */}
        {virtualCandidates.length === 0 && (
          <button
            className="btn btn-sm btn-primary"
            disabled={installingDriver}
            onClick={onInstallDriver}
            title={t('transport.installDriverTooltip')}
          >
            <Download size={12} />
            {installingDriver ? t('transport.installingDriver') : t('transport.installDriver')}
          </button>
        )}

        {/* Watchdog Armed Indicator */}
        <span
          className={`pill-badge ${snapshot.watchdog_armed ? 'safe' : ''}`}
          title={t('transport.watchdogTooltip')}
        >
          {snapshot.watchdog_armed ? <ShieldCheck size={12} /> : <Sliders size={12} />}
          {snapshot.watchdog_armed ? t('transport.watchdogArmed') : t('transport.safeStandby')}
        </span>

        {/* Built-in Studio Test Signal */}
        <button
          className={`btn btn-sm ${snapshot.test_signal_active ? 'btn-safe active' : ''}`}
          aria-pressed={snapshot.test_signal_active}
          onClick={onToggleTestSignal}
          title={t('transport.testSignalTooltip')}
        >
          <Waves size={12} />
          {snapshot.test_signal_active ? t('transport.testSignalOn') : t('transport.testSignalOff')}
        </button>

        {/* Honest Engine DSP Status / Global Bypass */}
        {config.engine_mode === 'passive_monitor' ? (
          <button
            className="btn btn-sm"
            style={{
              background: 'rgba(245, 158, 11, 0.16)',
              borderColor: 'rgba(245, 158, 11, 0.55)',
              color: '#fbbf24',
              fontWeight: 600,
            }}
            onClick={() => {
              const targetSink = config.virtual_sink_id || virtualCandidates[0]?.device_id || null;
              if (targetSink) {
                onChangeMode('active_virtual_sink', targetSink);
              } else {
                onInstallDriver();
              }
            }}
            title={t('transport.monitorOnlyTooltip')}
          >
            <Zap size={12} />
            {t('transport.monitorOnlyActivate')}
          </button>
        ) : (
          <button
            className={`btn ${config.global_bypass ? 'btn-danger active' : 'btn-safe active'}`}
            aria-pressed={config.global_bypass}
            onClick={onToggleBypass}
            title={t('transport.bypassTooltip')}
          >
            <Power size={13} />
            {config.global_bypass ? t('transport.dspBypassed') : t('transport.dspActive')}
          </button>
        )}

        {/* Quick Display Language Switcher */}
        <select
          className="studio-select mono"
          aria-label={t('transport.languageAria')}
          title={t('transport.languageTooltip')}
          value={languagePref}
          onChange={(e) => onChangeLanguage(e.target.value)}
          style={{ paddingLeft: 6, paddingRight: 6 }}
        >
          <option value="auto">{t('transport.languageAuto')}</option>
          {availableLocales.map((loc) => (
            <option key={loc.code} value={loc.code}>
              {loc.shortLabel} • {loc.nativeName}
            </option>
          ))}
        </select>
      </div>

      {/* Live Calibrated Telemetry Strip */}
      <div className="telemetry-strip">
        {/* 2-Way Synced System Master Volume & Mute */}
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 6,
            paddingRight: 8,
            borderRight: '1px solid var(--border-hairline)',
          }}
          title={t('transport.masterVolumeTooltip')}
        >
          <button
            className={`btn btn-sm ${isEffectivelyMuted ? 'btn-danger active' : ''}`}
            style={{ padding: '4px 6px' }}
            aria-label={liveSysMuted ? t('transport.unmuteMasterAria') : t('transport.muteMasterAria')}
            aria-pressed={liveSysMuted}
            onClick={() => onSetMasterMute(!liveSysMuted)}
            title={liveSysMuted ? t('transport.unmuteMasterTooltip') : t('transport.muteMasterTooltip')}
          >
            {isEffectivelyMuted ? <VolumeX size={13} /> : <Volume2 size={13} />}
          </button>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 1 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
              <span className="telemetry-label">{t('transport.masterLabel')}</span>
              <span
                className="mono"
                style={{
                  fontSize: 10,
                  fontWeight: 600,
                  color: isEffectivelyMuted ? 'var(--sig-clip)' : 'var(--text-primary)',
                }}
              >
                {liveSysMuted ? t('transport.mutedLabel') : `${Math.round(displayVol * 100)}%`}
              </span>
            </div>
            <input
              type="range"
              aria-label={t('transport.systemMasterVolumeAria')}
              className="studio-slider"
              style={{ width: 76 }}
              min={0}
              max={1}
              step={0.01}
              value={displayVol}
              onPointerDown={() => {
                isPointerDraggingRef.current = true;
                setDraggingVol(liveSysVol);
              }}
              onChange={(e) => {
                const v = parseFloat(e.target.value);
                if (isPointerDraggingRef.current) {
                  setDraggingVol(v);
                }
                lastCommittedVolRef.current = { vol: v, untilMs: performance.now() + 180 };
                onSetMasterVolume(v);
              }}
              onPointerUp={() => {
                isPointerDraggingRef.current = false;
                if (draggingVol !== null) {
                  lastCommittedVolRef.current = { vol: draggingVol, untilMs: performance.now() + 180 };
                }
                setDraggingVol(null);
              }}
              onPointerCancel={() => {
                isPointerDraggingRef.current = false;
                setDraggingVol(null);
              }}
              onBlur={() => {
                isPointerDraggingRef.current = false;
                if (draggingVol !== null) {
                  lastCommittedVolRef.current = { vol: draggingVol, untilMs: performance.now() + 180 };
                }
                setDraggingVol(null);
              }}
            />
          </div>
        </div>

        <div className="telemetry-cell">
          <span className="telemetry-label">{t('transport.outputLabel')}</span>
          <span className="telemetry-val mono" style={{ maxWidth: 108, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            {formatDeviceName(snapshot.active_primary_device_id, snapshot.active_primary_device_name, t)}
          </span>
        </div>
        <div className="telemetry-cell">
          <span className="telemetry-label">{t('transport.shortLufs')}</span>
          <span className="telemetry-val mono" style={telemetryStale ? { color: 'var(--sig-warn)' } : undefined}>
            {telemetryStale ? t('transport.stale') : visHud.lufs > -69 ? `${visHud.lufs.toFixed(1)}` : '—'}
          </span>
        </div>
        <div className="telemetry-cell">
          <span className="telemetry-label">{t('transport.peakDbfs')}</span>
          <span
            className="telemetry-val mono"
            style={{ color: visHud.clipping ? 'var(--sig-clip)' : 'var(--text-primary)' }}
          >
            {visHud.peakDb > -90 ? `${visHud.peakDb.toFixed(1)}` : '-∞'}
          </span>
        </div>
        <button
          className={`btn btn-sm ${visHud.hearingWarning ? 'btn-danger active' : ''}`}
          onClick={onResetDose}
          title={t('transport.doseTooltip')}
        >
          {visHud.hearingWarning ? <ShieldAlert size={12} /> : <ShieldCheck size={12} />}
          <span className="mono">{t('transport.dose', { pct: visHud.dosePct.toFixed(1) })}</span>
        </button>
        <button
          className="btn btn-sm"
          onClick={onMinimizeToTray}
          title={t('transport.trayBtnTooltip')}
        >
          <Minimize2 size={12} />
          <span className="mono">{t('transport.trayBtn')}</span>
        </button>
      </div>
    </header>
  );
};
