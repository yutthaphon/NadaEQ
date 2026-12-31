import React, { useEffect, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  Copy,
  Download,
  Headphones,
  Search,
  Shield,
  Sliders,
  Sparkles,
} from 'lucide-react';
import { useI18n } from '../i18n';
import { formatDeviceName, formatDeviceStatus } from '../i18n/formatters';
import { searchHeadphoneCatalog } from '../ipc/bridge';
import {
  DEFAULT_BINAURAL,
  DEFAULT_FX_RACK,
  type DeviceProfile,
  type EngineSnapshot,
  type GlobalConfig,
  type HeadphoneEntry,
  type LiveDeviceInfo,
} from '../types/nada';

interface Props {
  config: GlobalConfig;
  snapshot: EngineSnapshot;
  installingDriver: boolean;
  isMsStore?: boolean;
  onSetPriority: (priorityIds: string[]) => void;
  onUpdateDeviceProfile: (profile: DeviceProfile) => void;
  onEditDeviceEq: (deviceId: string) => void;
  onInstallDriver: () => void;
}

export const DevicePriorityPanel: React.FC<Props> = ({
  config,
  snapshot,
  installingDriver,
  isMsStore = false,
  onSetPriority,
  onUpdateDeviceProfile,
  onEditDeviceEq,
  onInstallDriver,
}) => {
  const { t } = useI18n();
  const [hpQuery, setHpQuery] = useState('');
  const [hpResults, setHpResults] = useState<HeadphoneEntry[]>([]);
  const [hpLoading, setHpLoading] = useState(false);
  const [hpError, setHpError] = useState<string | null>(null);
  const [selectedDevForHp, setSelectedDevForHp] = useState<string>(
    snapshot.active_primary_device_id ?? '',
  );

  useEffect(() => {
    if (!selectedDevForHp && snapshot.active_primary_device_id) {
      setSelectedDevForHp(snapshot.active_primary_device_id);
    }
  }, [snapshot.active_primary_device_id, selectedDevForHp]);

  useEffect(() => {
    let alive = true;
    setHpLoading(true);
    setHpError(null);
    const timer = window.setTimeout(() => {
      searchHeadphoneCatalog(hpQuery)
        .then((res) => {
          if (alive) {
            setHpResults(res);
            setHpLoading(false);
          }
        })
        .catch((err) => {
          if (alive) {
            setHpError(String(err));
            setHpLoading(false);
          }
        });
    }, 180);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [hpQuery]);

  // Sort visible physical devices by priority list so Up/Down matches exact visible rank
  const physicalDevices = snapshot.devices
    .filter((d) => !d.is_designated_sink)
    .sort((a, b) => {
      const ia = config.device_priority.indexOf(a.device_id);
      const ib = config.device_priority.indexOf(b.device_id);
      const ra = ia === -1 ? Number.MAX_SAFE_INTEGER : ia;
      const rb = ib === -1 ? Number.MAX_SAFE_INTEGER : ib;
      return ra - rb;
    });
  const virtualCandidates = snapshot.devices.filter((d) => d.is_virtual_candidate);

  const movePriority = (deviceId: string, dir: -1 | 1) => {
    // Build full ordered priority array from currently visible physical list + any offline remembered IDs
    const visibleIds = physicalDevices.map((d) => d.device_id);
    const offlineIds = config.device_priority.filter((id) => !visibleIds.includes(id));
    const idx = visibleIds.indexOf(deviceId);
    const swapIdx = idx + dir;
    if (idx < 0 || swapIdx < 0 || swapIdx >= visibleIds.length) return;
    [visibleIds[idx], visibleIds[swapIdx]] = [visibleIds[swapIdx], visibleIds[idx]];
    onSetPriority([...visibleIds, ...offlineIds]);
  };

  const getOrCreateProfile = (dev: LiveDeviceInfo): DeviceProfile => {
    return (
      config.devices[dev.device_id] ?? {
        device_id: dev.device_id,
        friendly_name: dev.friendly_name,
        mirror_enabled: false,
        delay_ms: 0,
        volume: 1,
        muted: false,
        headphone_autoeq_model: null,
        active_slot: 'a',
        master_eq_a: {
          name: 'Flat',
          mode: 'parametric',
          bypassed: false,
          preamp_db: 0,
          auto_gain: true,
          limiter_enabled: true,
          limiter_ceiling_db: -0.1,
          solo_band_id: null,
          bands: [],
          graphic10_gains: Array(10).fill(0),
          graphic31_gains: Array(31).fill(0),
        },
        master_eq_b: {
          name: 'Flat',
          mode: 'parametric',
          bypassed: false,
          preamp_db: 0,
          auto_gain: true,
          limiter_enabled: true,
          limiter_ceiling_db: -0.1,
          solo_band_id: null,
          bands: [],
          graphic10_gains: Array(10).fill(0),
          graphic31_gains: Array(31).fill(0),
        },
        comfort: {
          night_mode_enabled: false,
          night_target_lufs: -18,
          night_strength: 0.65,
          dynamic_loudness_enabled: false,
          dynamic_loudness_ref_volume: 0.8,
          crossfeed: 'off',
          stereo_balance: 0,
          mono_sum: false,
        },
        fx_rack: { ...DEFAULT_FX_RACK },
        binaural: { ...DEFAULT_BINAURAL },
        convolution: {
          enabled: false,
          preset_id: null,
          file_path: null,
          wet_mix: 0.35,
          preamp_db: 0,
        },
        exclusive_mode: false,
        bit_perfect_bypass: false,
      }
    );
  };

  const selectedHpDevice = physicalDevices.find((d) => d.device_id === selectedDevForHp) ?? null;

  const applyHeadphoneProfile = (hp: HeadphoneEntry) => {
    // No silent fallback to physicalDevices[0] if selected target disconnected
    if (!selectedHpDevice) return;
    const prof = getOrCreateProfile(selectedHpDevice);
    const nextEq = {
      ...prof.master_eq_a,
      name: `AutoEQ: ${hp.brand} ${hp.model}`,
      mode: 'parametric' as const,
      preamp_db: hp.preamp_db,
      auto_gain: false,
      bands: hp.bands,
    };
    onUpdateDeviceProfile({
      ...prof,
      headphone_autoeq_model: `${hp.brand} ${hp.model}`,
      active_slot: 'a',
      master_eq_a: nextEq,
    });
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {/* WHQL Virtual Audio Driver Manager (VB-Audio Virtual Cable 1-Click Installer) */}
      {(!isMsStore || virtualCandidates.length > 0) && (
        <section className="rack-panel driver-banner">
          <div className="panel-title-group">
            {virtualCandidates.length > 0 ? (
              <CheckCircle2 size={16} style={{ color: 'var(--sig-safe)' }} />
            ) : (
              <Download size={16} style={{ color: 'var(--sig-accent)' }} />
            )}
            <div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                <span className="panel-title">{t('devices.driverTitle')}</span>
                <span className={`pill-badge ${virtualCandidates.length > 0 ? 'safe' : 'warn'}`}>
                  {virtualCandidates.length > 0
                    ? t('devices.driverActiveBadge')
                    : t('devices.driverMissingBadge')}
                </span>
              </div>
              <div className="panel-subtitle">
                {virtualCandidates.length > 0
                  ? t('devices.driverReadyDesc', {
                      names: virtualCandidates
                        .map((d) => formatDeviceName(d.device_id, d.friendly_name, t))
                        .join(', '),
                    })
                  : t('devices.driverMissingDesc')}
              </div>
            </div>
          </div>

          {!isMsStore && (
            <button
              className={`btn ${virtualCandidates.length > 0 ? 'btn-sm' : 'btn-primary'}`}
              disabled={installingDriver}
              onClick={onInstallDriver}
            >
              <Download size={13} />
              {installingDriver
                ? t('devices.installingBtn')
                : virtualCandidates.length > 0
                  ? t('devices.reverifyBtn')
                  : t('devices.install1ClickBtn')}
            </button>
          )}
        </section>
      )}

      <section className="rack-panel">
        <div className="panel-header">
          <div className="panel-title-group">
            <h2 className="panel-title">{t('devices.priorityTitle')}</h2>
            <span className="pill-badge safe">
              <Shield size={11} /> {t('devices.antiLoopGuard')}
            </span>
          </div>
          <span className="panel-subtitle">
            {t('devices.prioritySubtitle')}
          </span>
        </div>

        <div className="priority-list">
          {physicalDevices.map((dev, index) => {
            const prof = getOrCreateProfile(dev);
            const displayName = formatDeviceName(dev.device_id, dev.friendly_name, t);
            const statusClass =
              dev.status === 'active' ? 'safe' : dev.status === 'standby' ? 'accent' : 'warn';
            return (
              <div
                key={dev.device_id}
                className={`device-row ${dev.is_primary_active ? 'primary' : ''}`}
              >
                <div className="rank-badge">#{index + 1}</div>

                <div style={{ minWidth: 0 }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                    <span style={{ fontWeight: 600 }}>{displayName}</span>
                    {dev.is_primary_active && (
                      <span className="pill-badge safe">{t('devices.primaryActiveBadge')}</span>
                    )}
                    <span className={`pill-badge ${statusClass}`}>
                      {formatDeviceStatus(dev.status, t)}
                    </span>
                    {prof.headphone_autoeq_model && (
                      <span className="pill-badge accent">
                        <Headphones size={10} /> {prof.headphone_autoeq_model}
                      </span>
                    )}
                    {dev.exclusive_active && (
                      <span className="pill-badge safe">{t('devices.exclusiveLockedBadge')}</span>
                    )}
                    {prof.bit_perfect_bypass && (
                      <span className="pill-badge warn">{t('devices.bitPerfectBadge')}</span>
                    )}
                  </div>
                  <div className="panel-subtitle mono">
                    {t('devices.sampleDelayLine', {
                      khz: (dev.sample_rate / 1000).toFixed(1),
                      ms: prof.delay_ms.toFixed(0),
                    })}
                  </div>
                </div>

                {/* Audiophile Exclusive DAC / Bit-Perfect & Multi-Output Mirroring */}
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                  <button
                    className={`btn btn-sm ${prof.exclusive_mode ? 'btn-primary' : ''}`}
                    aria-pressed={Boolean(prof.exclusive_mode)}
                    onClick={() =>
                      onUpdateDeviceProfile({ ...prof, exclusive_mode: !prof.exclusive_mode })
                    }
                    title={t('devices.exclusiveTooltip')}
                  >
                    {t('devices.exclusiveBtn')}
                  </button>

                  <button
                    className={`btn btn-sm ${prof.bit_perfect_bypass ? 'btn-warn active' : ''}`}
                    aria-pressed={Boolean(prof.bit_perfect_bypass)}
                    onClick={() =>
                      onUpdateDeviceProfile({
                        ...prof,
                        bit_perfect_bypass: !prof.bit_perfect_bypass,
                      })
                    }
                    title={t('devices.bitPerfectTooltip')}
                  >
                    {t('devices.bitPerfectBtn')}
                  </button>

                  <button
                    className={`btn btn-sm ${prof.mirror_enabled ? 'btn-safe active' : ''}`}
                    disabled={dev.is_primary_active}
                    aria-pressed={prof.mirror_enabled}
                    onClick={() =>
                      onUpdateDeviceProfile({ ...prof, mirror_enabled: !prof.mirror_enabled })
                    }
                    title={t('devices.mirrorTooltip')}
                  >
                    <Copy size={11} /> {prof.mirror_enabled ? t('devices.mirrorOn') : t('devices.mirrorOff')}
                  </button>

                  <div style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
                    <span className="panel-subtitle mono">{t('devices.delayLabel')}</span>
                    <input
                      type="range"
                      aria-label={t('devices.delayAria', { name: displayName })}
                      className="studio-slider"
                      style={{ width: 82 }}
                      min={0}
                      max={500}
                      step={1}
                      value={prof.delay_ms}
                      onChange={(e) =>
                        onUpdateDeviceProfile({ ...prof, delay_ms: parseFloat(e.target.value) })
                      }
                      title={t('devices.delayTooltip')}
                    />
                    <span className="mono" style={{ fontSize: 11, width: 42 }}>
                      {Math.round(prof.delay_ms)}ms
                    </span>
                  </div>
                </div>

                {/* Per-Device Master EQ */}
                <button
                  className="btn btn-sm btn-primary"
                  onClick={() => onEditDeviceEq(dev.device_id)}
                >
                  <Sliders size={11} /> {t('devices.masterEqBtn')}
                </button>

                {/* Priority Order Controls */}
                <div style={{ display: 'flex', gap: 4 }}>
                  <button
                    className="btn btn-sm"
                    disabled={index === 0}
                    aria-label={t('devices.moveUpAria', { name: displayName })}
                    onClick={() => movePriority(dev.device_id, -1)}
                    title={t('devices.moveUpTooltip')}
                  >
                    <ArrowUp size={12} />
                  </button>
                  <button
                    className="btn btn-sm"
                    disabled={index === physicalDevices.length - 1}
                    aria-label={t('devices.moveDownAria', { name: displayName })}
                    onClick={() => movePriority(dev.device_id, 1)}
                    title={t('devices.moveDownTooltip')}
                  >
                    <ArrowDown size={12} />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </section>

      {/* Built-in Headphone AutoEQ Matcher */}
      <section className="rack-panel">
        <div className="panel-header">
          <div className="panel-title-group">
            <Sparkles size={15} style={{ color: 'var(--sig-autoeq)' }} />
            <h3 className="panel-title">{t('devices.hpTitle')}</h3>
          </div>
          <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
            <select
              className="studio-select"
              aria-label={t('devices.hpTargetAria')}
              value={selectedDevForHp}
              onChange={(e) => setSelectedDevForHp(e.target.value)}
            >
              {!selectedHpDevice && (
                <option value="">{t('devices.hpSelectTarget')}</option>
              )}
              {physicalDevices.map((d) => (
                <option key={d.device_id} value={d.device_id}>
                  {t('devices.hpApplyTo', { name: formatDeviceName(d.device_id, d.friendly_name, t) })}
                </option>
              ))}
            </select>
            <div style={{ position: 'relative', display: 'flex', alignItems: 'center' }}>
              <Search size={12} style={{ position: 'absolute', left: 8, color: 'var(--text-muted)' }} />
              <input
                aria-label={t('devices.hpSearchAria')}
                className="studio-input"
                style={{ paddingLeft: 26, width: 220 }}
                placeholder={t('devices.hpSearchPlaceholder')}
                value={hpQuery}
                onChange={(e) => setHpQuery(e.target.value)}
              />
            </div>
          </div>
        </div>

        {hpError && (
          <div className="pill-badge clip" role="alert" style={{ marginBottom: 8 }}>
            {t('devices.hpSearchFailed', { error: hpError })}
          </div>
        )}

        {hpLoading ? (
          <div className="panel-subtitle mono" style={{ padding: '14px 4px' }}>
            {t('devices.hpSearching')}
          </div>
        ) : hpResults.length === 0 ? (
          <div className="panel-subtitle" style={{ padding: '14px 4px' }}>
            {t('devices.hpEmpty', { query: hpQuery })}
          </div>
        ) : (
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fill, minmax(240px, 1fr))',
              gap: 8,
              maxHeight: 220,
              overflowY: 'auto',
            }}
          >
            {hpResults.map((hp) => (
              <div
                key={hp.id}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  padding: '8px 10px',
                  background: 'var(--bg-elevated)',
                  border: '1px solid var(--border-hairline)',
                  borderRadius: 'var(--radius-sm)',
                }}
              >
                <div>
                  <div style={{ fontWeight: 600, fontSize: 12 }}>
                    {hp.brand} {hp.model}
                  </div>
                  <div className="panel-subtitle mono">
                    {hp.category} • {hp.target} ({hp.preamp_db.toFixed(1)} dB)
                  </div>
                </div>
                <button
                  className="btn btn-sm btn-primary"
                  disabled={!selectedHpDevice}
                  title={
                    selectedHpDevice
                      ? `${hp.brand} ${hp.model} → ${formatDeviceName(
                          selectedHpDevice.device_id,
                          selectedHpDevice.friendly_name,
                          t,
                        )}`
                      : t('devices.hpSelectTarget')
                  }
                  onClick={() => applyHeadphoneProfile(hp)}
                >
                  {t('common.apply')}
                </button>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
};
