import React, { useEffect, useRef } from 'react';
import {
  Volume2,
  VolumeX,
  Headphones,
  Sliders,
  Radio,
  AlertTriangle,
  Disc3,
  Zap,
} from 'lucide-react';
import { useI18n } from '../i18n';
import { formatDeviceName, formatDeviceStatus } from '../i18n/formatters';
import type {
  AppRule,
  DecodedVisFrame,
  EngineMode,
  EngineSnapshot,
  GlobalConfig,
  OutputTarget,
} from '../types/nada';

interface Props {
  config: GlobalConfig;
  snapshot: EngineSnapshot;
  frameRef: React.MutableRefObject<DecodedVisFrame | null>;
  onUpdateAppRule: (rule: AppRule) => void;
  onEditAppEq: (exeKey: string) => void;
  onEditAppFx: (exeKey: string) => void;
  onChangeMode: (mode: EngineMode, sinkId: string | null) => void;
}

export const AppMixerPanel: React.FC<Props> = ({
  config,
  snapshot,
  frameRef,
  onUpdateAppRule,
  onEditAppEq,
  onEditAppFx,
  onChangeMode,
}) => {
  const { t } = useI18n();
  const physicalOutputs = snapshot.devices.filter((d) => !d.is_designated_sink);
  const virtualCandidate = snapshot.devices.find((d) => d.is_virtual_candidate);
  const sinkToActivate = config.virtual_sink_id ?? virtualCandidate?.device_id ?? null;

  // Imperative 60–165 FPS GPU-composited per-app peak meters (zero React re-renders!)
  const meterElsRef = useRef<Map<number, HTMLDivElement>>(new Map());
  const displayPeaksRef = useRef<Map<number, number>>(new Map());
  const lastVisualRef = useRef<Map<number, number>>(new Map());

  useEffect(() => {
    let alive = true;
    let rafId = 0;
    let lastMs = performance.now();
    const liveByPid = new Map<number, number>();

    const animateMeters = () => {
      if (!alive) return;
      if (document.visibilityState === 'visible') {
        const nowMs = performance.now();
        const dtSec = Math.min(0.05, Math.max(0.001, (nowMs - lastMs) * 0.001));
        lastMs = nowMs;

        liveByPid.clear();
        const frame = frameRef.current;
        if (frame && frame.appMeters.length >= 4) {
          const m = frame.appMeters;
          for (let i = 0; i + 3 < m.length; i += 4) {
            const pid = Math.round(m[i]);
            const peak = Math.max(m[i + 1], m[i + 2]);
            const prev = liveByPid.get(pid) ?? 0;
            if (peak > prev) liveByPid.set(pid, peak);
          }
        }

        const attackAlpha = Math.min(1, dtSec * 42);
        const decayFactor = Math.exp(-dtSec / 0.14);

        // Prune exited PIDs so Maps never leak across long sessions
        for (const pid of displayPeaksRef.current.keys()) {
          if (!meterElsRef.current.has(pid)) {
            displayPeaksRef.current.delete(pid);
            lastVisualRef.current.delete(pid);
          }
        }

        for (const [pid, el] of meterElsRef.current.entries()) {
          const raw = liveByPid.get(pid) ?? 0;
          const prev = displayPeaksRef.current.get(pid) ?? 0;
          const next = raw >= prev ? prev + (raw - prev) * attackAlpha : prev * decayFactor;
          const clamped = next < 0.0015 ? 0 : Math.min(1, next);
          displayPeaksRef.current.set(pid, clamped);
          // Perceptual dB-like meter scaling so normal listening volume fills 35–95% smoothly
          const visual = clamped > 0 ? Math.min(1, Math.pow(clamped, 0.62)) : 0;
          const prevVis = lastVisualRef.current.get(pid) ?? -1;
          if (visual !== prevVis && (visual > 0 || prevVis > 0)) {
            lastVisualRef.current.set(pid, visual);
            el.style.transform = `scaleX(${visual.toFixed(4)})`;
          }
        }
      }

      rafId = requestAnimationFrame(animateMeters);
    };
    rafId = requestAnimationFrame(animateMeters);
    return () => {
      alive = false;
      cancelAnimationFrame(rafId);
    };
  }, [frameRef]);

  // Merge currently playing sessions + saved offline app rules
  const liveKeys = new Set(snapshot.active_apps.map((a) => a.exe_name.toLowerCase()));
  const savedOffline = Object.values(config.app_rules).filter(
    (r) => !liveKeys.has(r.exe_name.toLowerCase()),
  );

  const renderCard = (
    rule: AppRule,
    opts: {
      pid?: number;
      isLive: boolean;
      isPlaying: boolean;
      activeOutputName: string;
      isFallback: boolean;
      peak: number;
    },
  ) => {
    const targetVal =
      rule.output_target.type === 'auto_priority'
        ? '__auto__'
        : rule.output_target.device_id;

    const handleTargetChange = (val: string) => {
      const output_target: OutputTarget =
        val === '__auto__'
          ? { type: 'auto_priority' }
          : { type: 'pinned', device_id: val };
      onUpdateAppRule({ ...rule, output_target });
    };

    return (
      <div className="app-card" key={rule.exe_name.toLowerCase()}>
        <div className="app-card-top">
          <div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
              <span style={{ fontWeight: 600, fontSize: 14 }}>{rule.display_name}</span>
              <span className={`pill-badge ${opts.isPlaying ? 'safe' : opts.isLive ? 'accent' : ''}`}>
                {opts.isPlaying
                  ? t('apps.statusPlaying')
                  : opts.isLive
                    ? t('apps.statusIdle')
                    : t('apps.statusSaved')}
              </span>
              {opts.isFallback && (
                <span className="pill-badge warn" title={t('apps.fallbackTooltip')}>
                  <AlertTriangle size={11} /> {t('apps.fallbackBadge')}
                </span>
              )}
            </div>
            <div className="panel-subtitle mono">{rule.exe_name}</div>
          </div>

          <div style={{ display: 'flex', gap: 4 }}>
            <button
              className={`btn btn-sm btn-warn ${rule.solo ? 'active' : ''}`}
              aria-label={t('apps.soloAria', { name: rule.display_name })}
              aria-pressed={rule.solo}
              onClick={() => onUpdateAppRule({ ...rule, solo: !rule.solo })}
              title={t('apps.soloTooltip')}
            >
              S
            </button>
            <button
              className={`btn btn-sm btn-danger ${rule.muted ? 'active' : ''}`}
              aria-label={
                rule.muted
                  ? t('apps.unmuteAria', { name: rule.display_name })
                  : t('apps.muteAria', { name: rule.display_name })
              }
              aria-pressed={rule.muted}
              onClick={() => onUpdateAppRule({ ...rule, muted: !rule.muted })}
              title={t('apps.muteTooltip')}
            >
              {rule.muted ? <VolumeX size={12} /> : <Volume2 size={12} />}
            </button>
            <button
              className="btn btn-sm btn-primary"
              onClick={() => onEditAppEq(rule.exe_name.toLowerCase())}
              title={t('apps.eqBtnTooltip')}
            >
              <Sliders size={12} /> EQ
            </button>
            <button
              className={`btn btn-sm ${rule.fx_rack?.enabled ? 'btn-safe active' : ''}`}
              onClick={() => onEditAppFx(rule.exe_name.toLowerCase())}
              title={t('apps.fxBtnTooltip')}
            >
              <Disc3 size={12} /> FX
            </button>
          </div>
        </div>

        {/* Live 60–165 FPS GPU-Composited Signal Peak Meter */}
        <div className="meter-bar-track">
          <div
            className="meter-bar-fill"
            ref={(el) => {
              if (opts.pid === undefined) return;
              if (el) {
                meterElsRef.current.set(opts.pid, el);
              } else {
                meterElsRef.current.delete(opts.pid);
                displayPeaksRef.current.delete(opts.pid);
                lastVisualRef.current.delete(opts.pid);
              }
            }}
            style={
              opts.pid === undefined
                ? { transform: `scaleX(${Math.min(1, opts.peak)})` }
                : undefined
            }
          />
        </div>

        {/* Volume & Stereo Pan */}
        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
          <div>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, marginBottom: 3 }}>
              <span style={{ color: 'var(--text-secondary)' }}>{t('apps.volumeLabel')}</span>
              <span className="mono">{Math.round(rule.volume * 100)}%</span>
            </div>
            <input
              type="range"
              aria-label={t('apps.volumeAria', { name: rule.display_name })}
              className="studio-slider"
              style={{ width: '100%' }}
              min={0}
              max={1.5}
              step={0.01}
              value={rule.volume}
              onChange={(e) => onUpdateAppRule({ ...rule, volume: parseFloat(e.target.value) })}
            />
          </div>

          <div>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, marginBottom: 3 }}>
              <span style={{ color: 'var(--text-secondary)' }}>{t('apps.stereoPanLabel')}</span>
              <span className="mono">
                {Math.abs(rule.pan) < 0.02
                  ? t('apps.panCenter')
                  : rule.pan < 0
                    ? t('apps.panLeft', { pct: Math.round(-rule.pan * 100) })
                    : t('apps.panRight', { pct: Math.round(rule.pan * 100) })}
              </span>
            </div>
            <input
              type="range"
              aria-label={t('apps.stereoPanAria', { name: rule.display_name })}
              className="studio-slider"
              style={{ width: '100%' }}
              min={-1}
              max={1}
              step={0.05}
              value={rule.pan}
              onChange={(e) => onUpdateAppRule({ ...rule, pan: parseFloat(e.target.value) })}
            />
          </div>
        </div>

        {/* Per-App Output Device Routing */}
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11 }}>
            <span style={{ color: 'var(--text-secondary)', display: 'flex', alignItems: 'center', gap: 4 }}>
              <Headphones size={12} /> {t('apps.outputRouteLabel')}
            </span>
            <span className="mono" style={{ color: opts.isFallback ? 'var(--sig-warn)' : 'var(--sig-accent)' }}>
              {opts.activeOutputName}
            </span>
          </div>
          <select
            className="studio-select"
            value={targetVal}
            onChange={(e) => handleTargetChange(e.target.value)}
          >
            <option value="__auto__">{t('apps.outputAutoOption')}</option>
            {physicalOutputs.map((dev) => (
              <option key={dev.device_id} value={dev.device_id}>
                {t('apps.outputPinOption', {
                  name: formatDeviceName(dev.device_id, dev.friendly_name, t),
                  status: formatDeviceStatus(dev.status, t),
                })}
              </option>
            ))}
          </select>
        </div>

        {/* Cross-App Spectral Unmasking Controls */}
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6, paddingTop: 4, borderTop: '1px solid var(--border-hairline)' }}>
          <button
            className={`btn btn-sm ${rule.is_unmask_source ? 'btn-safe active' : ''}`}
            onClick={() =>
              onUpdateAppRule({
                ...rule,
                is_unmask_source: !rule.is_unmask_source,
                unmask_receive: !rule.is_unmask_source ? false : rule.unmask_receive,
              })
            }
            title={t('apps.voicePriorityTooltip')}
          >
            <Radio size={11} /> {t('apps.voicePriority')}
          </button>

          <button
            className={`btn btn-sm ${rule.unmask_receive ? 'btn-warn active' : ''}`}
            onClick={() =>
              onUpdateAppRule({
                ...rule,
                unmask_receive: !rule.unmask_receive,
                is_unmask_source: !rule.unmask_receive ? false : rule.is_unmask_source,
              })
            }
            title={t('apps.duckVocalsTooltip')}
          >
            {t('apps.duckVocals', { pct: Math.round(rule.unmask_strength * 100) })}
          </button>
        </div>
      </div>
    );
  };

  return (
    <section className="rack-panel">
      <div className="panel-header" style={{ flexWrap: 'wrap' }}>
        <div className="panel-title-group">
          <h2 className="panel-title">{t('apps.title')}</h2>
          <span className="pill-badge accent mono">
            {t('apps.activeAppsBadge', { count: snapshot.active_apps.length })}
          </span>
          <span className={`pill-badge ${config.engine_mode === 'active_virtual_sink' ? 'safe' : 'warn'}`}>
            {config.engine_mode === 'active_virtual_sink'
              ? t('apps.modeInline')
              : t('apps.modeOsSync')}
          </span>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          {config.engine_mode === 'passive_monitor' && sinkToActivate && (
            <button
              className="btn btn-sm btn-primary"
              onClick={() => onChangeMode('active_virtual_sink', sinkToActivate)}
              title={t('apps.activateInlineTooltip')}
            >
              <Zap size={12} /> {t('apps.activateInlineBtn')}
            </button>
          )}
        </div>
      </div>

      {snapshot.active_apps.length === 0 && savedOffline.length === 0 ? (
        <div style={{ padding: '28px 16px', textAlign: 'center', color: 'var(--text-secondary)' }}>
          {t('apps.emptyHint')}
        </div>
      ) : (
        <div className="app-grid">
          {snapshot.active_apps.map((app) =>
            renderCard(app.rule, {
              pid: app.pid,
              isLive: true,
              isPlaying: Boolean(app.is_playing),
              activeOutputName: formatDeviceName(
                app.active_output_device_id,
                app.active_output_name,
                t,
              ),
              isFallback: app.is_fallback,
              peak: app.peak_level,
            }),
          )}
          {savedOffline.map((rule) =>
            renderCard(rule, {
              isLive: false,
              isPlaying: false,
              activeOutputName:
                rule.output_target.type === 'auto_priority'
                  ? t('apps.autoPriorityFallback')
                  : config.device_name_memory[rule.output_target.device_id] ??
                    t('apps.pinnedDeviceFallback'),
              isFallback: false,
              peak: 0,
            }),
          )}
        </div>
      )}
    </section>
  );
};
