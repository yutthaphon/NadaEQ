import React, { useRef, useState } from 'react';
import {
  AlertTriangle,
  Download,
  Ear,
  Moon,
  Plus,
  RotateCcw,
  Sparkles,
  Trash2,
  Upload,
  Volume2,
  VolumeX,
  Waves,
} from 'lucide-react';
import { useI18n } from '../i18n';
import { formatDeviceName, formatPresetName } from '../i18n/formatters';
import { exportApoTxt, fitFrCsvToHarman, importApoTxt } from '../ipc/bridge';
import { EqGraphInteractive } from '../renderers/EqGraphInteractive';
import {
  GRAPHIC_10_FREQS,
  GRAPHIC_31_FREQS,
  type AbSlot,
  type AppRule,
  type AutoEqRealtimeConfig,
  type ComfortConfig,
  type ConvolutionConfig,
  type CrossfeedLevel,
  type DecodedVisFrame,
  type DeviceProfile,
  type EngineSnapshot,
  type EqMode,
  type EqProfile,
  type FilterSlope,
  type FilterType,
  type GlobalConfig,
  type ResponseSpeed,
  type TargetToneStyle,
} from '../types/nada';

interface Props {
  config: GlobalConfig;
  snapshot: EngineSnapshot;
  factoryPresets: EqProfile[];
  editTarget: { kind: 'device'; id: string } | { kind: 'app'; exeKey: string };
  onSelectTarget: (target: { kind: 'device'; id: string } | { kind: 'app'; exeKey: string }) => void;
  onUpdateDeviceProfile: (profile: DeviceProfile) => void;
  onUpdateAppRule: (rule: AppRule) => void;
  onUpdateMasterAutoeq: (autoeq: AutoEqRealtimeConfig) => void;
  onCommitLearnedRef: () => void;
  systemVolume: number;
  systemMuted: boolean;
  onSetMasterVolume: (vol: number) => void;
  onSetMasterMute: (muted: boolean) => void;
  frameRef: React.MutableRefObject<DecodedVisFrame | null>;
}

export const EqStudioPanel: React.FC<Props> = ({
  config,
  snapshot,
  factoryPresets,
  editTarget,
  onSelectTarget,
  onUpdateDeviceProfile,
  onUpdateAppRule,
  onUpdateMasterAutoeq,
  onCommitLearnedRef,
  systemVolume,
  systemMuted,
  onSetMasterVolume,
  onSetMasterMute,
  frameRef,
}) => {
  const { t } = useI18n();
  const [selectedBandId, setSelectedBandId] = useState<number | null>(1);
  const [draggingSysVol, setDraggingSysVol] = useState<number | null>(null);
  const isSysVolDraggingRef = useRef(false);
  const [apoModalOpen, setApoModalOpen] = useState(false);
  const [apoText, setApoText] = useState('');
  const [apoStatus, setApoStatus] = useState('');

  // Resolve active target profile explicitly without silent fallback to an unrelated device
  const primaryDevId =
    snapshot.active_primary_device_id ??
    snapshot.devices.find((d) => !d.is_designated_sink)?.device_id ??
    Object.keys(config.devices)[0] ??
    '';

  const resolvedDeviceId =
    editTarget.kind === 'device' ? editTarget.id || primaryDevId : primaryDevId;

  const activeDeviceProfile: DeviceProfile | null =
    editTarget.kind === 'device'
      ? config.devices[resolvedDeviceId] ?? null
      : config.devices[primaryDevId] ?? null;

  const activeAppRule: AppRule | null =
    editTarget.kind === 'app'
      ? config.app_rules[editTarget.exeKey] ??
        snapshot.active_apps.find((a) => a.exe_name.toLowerCase() === editTarget.exeKey)?.rule ??
        null
      : null;

  const targetMissing =
    (editTarget.kind === 'device' && resolvedDeviceId !== '' && activeDeviceProfile === null) ||
    (editTarget.kind === 'app' && activeAppRule === null);

  const isAppMode = editTarget.kind === 'app' && activeAppRule !== null;

  const currentSlot: AbSlot = isAppMode
    ? activeAppRule!.active_slot
    : activeDeviceProfile?.active_slot ?? 'a';

  const currentEq: EqProfile = isAppMode
    ? currentSlot === 'a'
      ? activeAppRule!.eq_a
      : activeAppRule!.eq_b
    : activeDeviceProfile
      ? currentSlot === 'a'
        ? activeDeviceProfile.master_eq_a
        : activeDeviceProfile.master_eq_b
      : factoryPresets[0] ?? {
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
        };

  const currentAutoEq: AutoEqRealtimeConfig = isAppMode
    ? activeAppRule!.autoeq
    : config.master_autoeq;

  const pushEq = (nextEq: EqProfile) => {
    if (targetMissing) return;
    if (isAppMode && activeAppRule) {
      onUpdateAppRule({
        ...activeAppRule,
        ...(currentSlot === 'a' ? { eq_a: nextEq } : { eq_b: nextEq }),
      });
    } else if (activeDeviceProfile) {
      onUpdateDeviceProfile({
        ...activeDeviceProfile,
        ...(currentSlot === 'a' ? { master_eq_a: nextEq } : { master_eq_b: nextEq }),
      });
    }
  };

  const pushSlot = (slot: AbSlot) => {
    if (targetMissing) return;
    if (isAppMode && activeAppRule) {
      onUpdateAppRule({ ...activeAppRule, active_slot: slot });
    } else if (activeDeviceProfile) {
      onUpdateDeviceProfile({ ...activeDeviceProfile, active_slot: slot });
    }
  };

  const pushAutoEq = (next: AutoEqRealtimeConfig) => {
    if (targetMissing) return;
    if (isAppMode && activeAppRule) {
      onUpdateAppRule({ ...activeAppRule, autoeq: next });
    } else {
      onUpdateMasterAutoeq(next);
    }
  };

  const pushComfort = (next: ComfortConfig) => {
    if (activeDeviceProfile) {
      onUpdateDeviceProfile({ ...activeDeviceProfile, comfort: next });
    }
  };

  const pushConvolution = (next: ConvolutionConfig) => {
    if (activeDeviceProfile) {
      onUpdateDeviceProfile({ ...activeDeviceProfile, convolution: next });
    }
  };

  const selectedBand = currentEq.bands.find((b) => b.id === selectedBandId) ?? currentEq.bands[0] ?? null;

  const handleAddBand = () => {
    if (targetMissing || currentEq.bands.length >= 24) return;
    const nextId = currentEq.bands.reduce((m, b) => Math.max(m, b.id), 0) + 1;
    pushEq({
      ...currentEq,
      bands: [
        ...currentEq.bands,
        {
          id: nextId,
          enabled: true,
          filter_type: 'peaking',
          freq_hz: 1000,
          gain_db: 0,
          q: 1.4,
          slope: 'db12',
        },
      ],
    });
    setSelectedBandId(nextId);
  };

  const handleExportApo = async () => {
    try {
      const txt = await exportApoTxt(currentEq);
      setApoText(txt);
      setApoStatus(t('studio.apoExportReady'));
      setApoModalOpen(true);
    } catch (e) {
      setApoStatus(String(e));
    }
  };

  const handleImportApo = async () => {
    if (targetMissing) return;
    // Pin target & slot BEFORE await so switching tabs/targets mid-parse cannot write to the wrong profile
    const pinnedApp = isAppMode ? activeAppRule : null;
    const pinnedDev = !isAppMode ? activeDeviceProfile : null;
    const pinnedSlot = currentSlot;
    const applyPinned = (imported: EqProfile) => {
      if (pinnedApp) {
        onUpdateAppRule({
          ...pinnedApp,
          ...(pinnedSlot === 'a' ? { eq_a: imported } : { eq_b: imported }),
        });
      } else if (pinnedDev) {
        onUpdateDeviceProfile({
          ...pinnedDev,
          ...(pinnedSlot === 'a' ? { master_eq_a: imported } : { master_eq_b: imported }),
        });
      }
    };
    try {
      const parsed = await importApoTxt('Imported APO', apoText);
      applyPinned(parsed);
      setApoStatus(t('studio.apoImported', { count: parsed.bands.length }));
    } catch {
      // Try Squig.link CSV curve fitting automatically if not APO format
      try {
        const fitted = await fitFrCsvToHarman('Fitted Harman CSV', apoText, 0, 0);
        applyPinned(fitted);
        setApoStatus(t('studio.apoFitted'));
      } catch (err) {
        setApoStatus(t('studio.apoParseFailed', { error: String(err) }));
      }
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {/* Main EQ Graph Rack */}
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
          <div className="panel-title-group" style={{ flexWrap: 'wrap' }}>
            <h2 className="panel-title">{t('studio.title')}</h2>

            {/* Target Scope Switcher: Per-Device Master vs Per-App */}
            <select
              className="studio-select"
              value={editTarget.kind === 'device' ? `dev:${editTarget.id}` : `app:${editTarget.exeKey}`}
              onChange={(e) => {
                const v = e.target.value;
                if (v.startsWith('dev:')) onSelectTarget({ kind: 'device', id: v.slice(4) });
                else onSelectTarget({ kind: 'app', exeKey: v.slice(4) });
              }}
            >
              <optgroup label={t('studio.groupMasterEq')}>
                {snapshot.devices
                  .filter((d) => !d.is_designated_sink)
                  .map((d) => (
                    <option key={d.device_id} value={`dev:${d.device_id}`}>
                      {t('studio.masterOption', { name: formatDeviceName(d.device_id, d.friendly_name, t) })}
                    </option>
                  ))}
              </optgroup>
              <optgroup label={t('studio.groupAppEq')}>
                {snapshot.active_apps.map((a) => (
                  <option key={a.exe_name} value={`app:${a.exe_name.toLowerCase()}`}>
                    {t('studio.appOption', { name: a.display_name, exe: a.exe_name })}
                  </option>
                ))}
              </optgroup>
            </select>

            {/* EQ Mode Switch */}
            <div style={{ display: 'flex', gap: 4 }}>
              {(['parametric', 'graphic10', 'graphic31'] as EqMode[]).map((m) => (
                <button
                  key={m}
                  className={`btn btn-sm ${currentEq.mode === m ? 'btn-primary' : ''}`}
                  onClick={() => pushEq({ ...currentEq, mode: m })}
                >
                  {m === 'parametric'
                    ? t('studio.modeParametric')
                    : m === 'graphic10'
                      ? t('studio.modeGraphic10')
                      : t('studio.modeGraphic31')}
                </button>
              ))}
            </div>

            {/* Phase Engine Switch: Zero-Latency Minimum-Phase vs Audiophile Linear-Phase FIR */}
            <div style={{ display: 'flex', gap: 4 }}>
              <button
                className={`btn btn-sm ${(currentEq.phase_mode ?? 'minimum_phase') === 'minimum_phase' ? 'btn-safe active' : ''}`}
                onClick={() => pushEq({ ...currentEq, phase_mode: 'minimum_phase' })}
                title={t('studio.minPhaseTooltip')}
              >
                {t('studio.minPhase')}
              </button>
              <button
                className={`btn btn-sm ${currentEq.phase_mode === 'linear_phase' ? 'btn-primary' : ''}`}
                onClick={() => pushEq({ ...currentEq, phase_mode: 'linear_phase' })}
                title={t('studio.linearPhaseTooltip')}
              >
                {t('studio.linearPhase')}
              </button>
            </div>
          </div>

          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
            {/* Factory Preset Picker */}
            <select
              className="studio-select"
              value=""
              onChange={(e) => {
                const found = factoryPresets.find((p) => p.name === e.target.value);
                if (found) pushEq({ ...found, mode: currentEq.mode });
              }}
            >
              <option value="">{t('studio.presetsPlaceholder')}</option>
              {factoryPresets.map((p) => (
                <option key={p.name} value={p.name}>
                  {formatPresetName(p.name, t)}
                </option>
              ))}
            </select>

            {/* A/B Slots */}
            <button
              className={`btn btn-sm ${currentSlot === 'a' ? 'btn-primary' : ''}`}
              onClick={() => pushSlot('a')}
            >
              {t('studio.slotA')}
            </button>
            <button
              className={`btn btn-sm ${currentSlot === 'b' ? 'btn-primary' : ''}`}
              onClick={() => pushSlot('b')}
            >
              {t('studio.slotB')}
            </button>

            <button
              className={`btn btn-sm btn-danger ${currentEq.bypassed ? 'active' : ''}`}
              onClick={() => pushEq({ ...currentEq, bypassed: !currentEq.bypassed })}
            >
              {currentEq.bypassed ? t('common.bypassed') : t('common.active')}
            </button>

            <button className="btn btn-sm" onClick={() => setApoModalOpen(!apoModalOpen)} title={t('studio.apoCsvTooltip')}>
              <Upload size={11} /> {t('studio.apoCsvBtn')}
            </button>
            <button className="btn btn-sm" onClick={handleExportApo} title={t('studio.exportApoTooltip')}>
              <Download size={11} />
            </button>
          </div>
        </div>

        {/* Parametric Canvas OR Graphic Sliders */}
        {currentEq.mode === 'parametric' ? (
          <>
            <EqGraphInteractive
              profile={currentEq}
              selectedBandId={selectedBand?.id ?? null}
              onSelectBand={setSelectedBandId}
              onChangeProfile={pushEq}
              frameRef={frameRef}
              autoEqEnabled={currentAutoEq.enabled}
              disabled={targetMissing}
            />

            {/* Selected Band Precision Inspector */}
            <div
              style={{
                display: 'flex',
                flexWrap: 'wrap',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 10,
                marginTop: 10,
                padding: '8px 10px',
                background: 'var(--bg-elevated)',
                border: '1px solid var(--border-hairline)',
                borderRadius: 'var(--radius-sm)',
              }}
            >
              {selectedBand ? (
                <>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <span className="pill-badge accent mono">{t('studio.bandBadge', { id: selectedBand.id })}</span>

                    <select
                      className="studio-select"
                      value={selectedBand.filter_type}
                      onChange={(e) =>
                        pushEq({
                          ...currentEq,
                          bands: currentEq.bands.map((b) =>
                            b.id === selectedBand.id
                              ? { ...b, filter_type: e.target.value as FilterType }
                              : b,
                          ),
                        })
                      }
                    >
                      <option value="peaking">{t('studio.filterPeaking')}</option>
                      <option value="low_shelf">{t('studio.filterLowShelf')}</option>
                      <option value="high_shelf">{t('studio.filterHighShelf')}</option>
                      <option value="low_pass">{t('studio.filterLowPass')}</option>
                      <option value="high_pass">{t('studio.filterHighPass')}</option>
                      <option value="notch">{t('studio.filterNotch')}</option>
                      <option value="band_pass">{t('studio.filterBandPass')}</option>
                      <option value="tilt">{t('studio.filterTilt')}</option>
                      <option value="all_pass">{t('studio.filterAllPass')}</option>
                    </select>

                    {(selectedBand.filter_type === 'low_pass' ||
                      selectedBand.filter_type === 'high_pass' ||
                      selectedBand.filter_type === 'all_pass') && (
                      <select
                        className="studio-select"
                        value={selectedBand.slope}
                        onChange={(e) =>
                          pushEq({
                            ...currentEq,
                            bands: currentEq.bands.map((b) =>
                              b.id === selectedBand.id
                                ? { ...b, slope: e.target.value as FilterSlope }
                                : b,
                            ),
                          })
                        }
                      >
                        <option value="db12">
                          {selectedBand.filter_type === 'all_pass' ? t('studio.allPassStage1') : t('studio.slope12')}
                        </option>
                        <option value="db24">
                          {selectedBand.filter_type === 'all_pass' ? t('studio.allPassStage2') : t('studio.slope24')}
                        </option>
                        <option value="db36">
                          {selectedBand.filter_type === 'all_pass' ? t('studio.allPassStage3') : t('studio.slope36')}
                        </option>
                        <option value="db48">
                          {selectedBand.filter_type === 'all_pass' ? t('studio.allPassStage4') : t('studio.slope48')}
                        </option>
                      </select>
                    )}

                    <label className="mono" style={{ fontSize: 11 }}>
                      Hz{' '}
                      <input
                        type="number"
                        className="studio-input mono"
                        style={{ width: 72 }}
                        min={20}
                        max={20000}
                        value={Math.round(selectedBand.freq_hz)}
                        onChange={(e) =>
                          pushEq({
                            ...currentEq,
                            bands: currentEq.bands.map((b) =>
                              b.id === selectedBand.id
                                ? { ...b, freq_hz: Math.max(20, Math.min(20000, Number(e.target.value) || 20)) }
                                : b,
                            ),
                          })
                        }
                      />
                    </label>

                    <label className="mono" style={{ fontSize: 11 }}>
                      dB{' '}
                      <input
                        type="number"
                        className="studio-input mono"
                        style={{ width: 64 }}
                        min={-24}
                        max={24}
                        step={0.5}
                        value={selectedBand.gain_db}
                        onChange={(e) =>
                          pushEq({
                            ...currentEq,
                            bands: currentEq.bands.map((b) =>
                              b.id === selectedBand.id
                                ? { ...b, gain_db: Math.max(-24, Math.min(24, Number(e.target.value) || 0)) }
                                : b,
                            ),
                          })
                        }
                      />
                    </label>

                    <label className="mono" style={{ fontSize: 11 }}>
                      Q{' '}
                      <input
                        type="number"
                        className="studio-input mono"
                        style={{ width: 60 }}
                        min={0.1}
                        max={24}
                        step={0.1}
                        value={selectedBand.q}
                        onChange={(e) =>
                          pushEq({
                            ...currentEq,
                            bands: currentEq.bands.map((b) =>
                              b.id === selectedBand.id
                                ? { ...b, q: Math.max(0.1, Math.min(24, Number(e.target.value) || 1)) }
                                : b,
                            ),
                          })
                        }
                      />
                    </label>
                  </div>

                  <div style={{ display: 'flex', gap: 6 }}>
                    <button
                      className={`btn btn-sm btn-warn ${currentEq.solo_band_id === selectedBand.id ? 'active' : ''}`}
                      disabled={targetMissing}
                      aria-pressed={currentEq.solo_band_id === selectedBand.id}
                      aria-label={t('studio.holdSoloAria', { id: selectedBand.id })}
                      onPointerDown={(e) => {
                        e.currentTarget.setPointerCapture(e.pointerId);
                        pushEq({ ...currentEq, solo_band_id: selectedBand.id });
                      }}
                      onPointerUp={() => {
                        if (currentEq.solo_band_id === selectedBand.id) {
                          pushEq({ ...currentEq, solo_band_id: null });
                        }
                      }}
                      onPointerCancel={() => {
                        if (currentEq.solo_band_id === selectedBand.id) {
                          pushEq({ ...currentEq, solo_band_id: null });
                        }
                      }}
                      onLostPointerCapture={() => {
                        if (currentEq.solo_band_id === selectedBand.id) {
                          pushEq({ ...currentEq, solo_band_id: null });
                        }
                      }}
                      onKeyDown={(e) => {
                        if ((e.key === ' ' || e.key === 'Enter') && !e.repeat) {
                          e.preventDefault();
                          pushEq({ ...currentEq, solo_band_id: selectedBand.id });
                        }
                      }}
                      onKeyUp={(e) => {
                        if (e.key === ' ' || e.key === 'Enter') {
                          e.preventDefault();
                          pushEq({ ...currentEq, solo_band_id: null });
                        }
                      }}
                      onBlur={() => {
                        if (currentEq.solo_band_id === selectedBand.id) {
                          pushEq({ ...currentEq, solo_band_id: null });
                        }
                      }}
                      title={t('studio.holdSoloTooltip')}
                    >
                      {t('studio.holdSolo')}
                    </button>
                    <button
                      className="btn btn-sm"
                      disabled={targetMissing || currentEq.bands.length >= 24}
                      aria-label={t('studio.addBandAria')}
                      onClick={handleAddBand}
                    >
                      <Plus size={11} /> {t('common.add')}
                    </button>
                    <button
                      className="btn btn-sm btn-danger"
                      disabled={targetMissing}
                      aria-label={t('studio.deleteBandAria', { id: selectedBand.id })}
                      onClick={() => {
                        pushEq({
                          ...currentEq,
                          solo_band_id:
                            currentEq.solo_band_id === selectedBand.id ? null : currentEq.solo_band_id,
                          bands: currentEq.bands.filter((b) => b.id !== selectedBand.id),
                        });
                        setSelectedBandId(null);
                      }}
                    >
                      <Trash2 size={11} />
                    </button>
                  </div>
                </>
              ) : (
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', width: '100%', gap: 8 }}>
                  <span className="panel-subtitle">{t('studio.emptyBandsHint')}</span>
                  <button
                    className="btn btn-sm btn-primary"
                    disabled={targetMissing}
                    aria-label={t('studio.addBandAria')}
                    onClick={handleAddBand}
                  >
                    <Plus size={11} /> {t('studio.addBandBtn')}
                  </button>
                </div>
              )}
            </div>
          </>
        ) : (
          <div className="graphic-sliders-row">
            {(currentEq.mode === 'graphic10' ? GRAPHIC_10_FREQS : GRAPHIC_31_FREQS).map(
              (freq, idx) => {
                const arr =
                  currentEq.mode === 'graphic10'
                    ? currentEq.graphic10_gains
                    : currentEq.graphic31_gains;
                const val = arr[idx] ?? 0;
                return (
                  <div className="gband-col" key={freq}>
                    <span className="mono" style={{ fontSize: 9, color: 'var(--sig-accent)' }}>
                      {val > 0 ? `+${val.toFixed(0)}` : val.toFixed(0)}
                    </span>
                    <input
                      type="range"
                      className="gband-slider"
                      min={-15}
                      max={15}
                      step={0.5}
                      value={val}
                      onChange={(e) => {
                        const next = [...arr];
                        next[idx] = parseFloat(e.target.value);
                        pushEq(
                          currentEq.mode === 'graphic10'
                            ? { ...currentEq, graphic10_gains: next }
                            : { ...currentEq, graphic31_gains: next },
                        );
                      }}
                    />
                    <span className="mono" style={{ fontSize: 9, color: 'var(--text-muted)' }}>
                      {freq >= 1000 ? `${(freq / 1000).toFixed(freq % 1000 === 0 ? 0 : 1)}k` : Math.round(freq)}
                    </span>
                  </div>
                );
              },
            )}
          </div>
        )}

        {/* Preamp, Auto-Gain & Safety Limiter Strip */}
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12, marginTop: 10, flexWrap: 'wrap' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <span className="panel-subtitle">{t('studio.preamp')}</span>
            <input
              type="range"
              aria-label={t('studio.preampAria')}
              className="studio-slider"
              style={{ width: 120 }}
              min={-18}
              max={12}
              step={0.5}
              disabled={targetMissing}
              value={currentEq.preamp_db}
              onChange={(e) => pushEq({ ...currentEq, preamp_db: parseFloat(e.target.value) })}
            />
            <span className="mono" style={{ fontSize: 11, width: 52 }}>
              {currentEq.preamp_db >= 0 ? '+' : ''}
              {currentEq.preamp_db.toFixed(1)} dB
            </span>
          </div>

          <div style={{ display: 'flex', gap: 8 }}>
            <button
              className={`btn btn-sm ${currentEq.auto_gain ? 'btn-primary' : ''}`}
              onClick={() => pushEq({ ...currentEq, auto_gain: !currentEq.auto_gain })}
            >
              {t('studio.autoGainTrim')}
            </button>
            <button
              className={`btn btn-sm ${currentEq.limiter_enabled ? 'btn-safe active' : ''}`}
              onClick={() => pushEq({ ...currentEq, limiter_enabled: !currentEq.limiter_enabled })}
            >
              {t('studio.limiter', { ceiling: currentEq.limiter_ceiling_db })}
            </button>
            <button
              className="btn btn-sm"
              onClick={() =>
                pushEq({
                  ...currentEq,
                  preamp_db: 0,
                  bands: currentEq.bands.map((b) => ({ ...b, gain_db: 0 })),
                  graphic10_gains: Array(10).fill(0),
                  graphic31_gains: Array(31).fill(0),
                })
              }
            >
              <RotateCcw size={11} /> {t('common.resetFlat')}
            </button>
          </div>
        </div>

        {/* Equalizer APO / Squig.link CSV Importer Drawer */}
        {apoModalOpen && (
          <div style={{ marginTop: 10, padding: 10, background: 'var(--bg-inset)', border: '1px solid var(--border-subtle)', borderRadius: 'var(--radius-sm)' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 6 }}>
              <span style={{ fontWeight: 600, fontSize: 12 }}>
                {t('studio.apoDrawerTitle')}
              </span>
              <span className="mono" style={{ fontSize: 11, color: 'var(--sig-accent)' }}>{apoStatus}</span>
            </div>
            <textarea
              className="studio-textarea mono"
              rows={5}
              style={{ width: '100%' }}
              placeholder={t('studio.apoPlaceholder')}
              value={apoText}
              onChange={(e) => setApoText(e.target.value)}
            />
            <div style={{ display: 'flex', gap: 8, marginTop: 6 }}>
              <button className="btn btn-sm btn-primary" onClick={handleImportApo}>
                {t('studio.apoParseApply')}
              </button>
              <button className="btn btn-sm" onClick={() => setApoModalOpen(false)}>
                {t('common.close')}
              </button>
            </div>
          </div>
        )}
      </section>

      {/* Bottom 3-Card Rack: Real-Time AutoEQ + Listening Comfort + Convolution Studio */}
      <div className="studio-controls-grid">
        {/* 1. Real-Time Adaptive AutoEQ */}
        <section className="rack-panel">
          <div className="panel-header">
            <div className="panel-title-group">
              <Sparkles size={14} style={{ color: 'var(--sig-autoeq)' }} />
              <h3 className="panel-title">{t('studio.autoeqTitle')}</h3>
            </div>
            <button
              className={`btn btn-sm ${currentAutoEq.enabled ? 'btn-safe active' : ''}`}
              onClick={() => pushAutoEq({ ...currentAutoEq, enabled: !currentAutoEq.enabled })}
            >
              {currentAutoEq.enabled ? t('studio.autoeqLiveOn') : t('common.off')}
            </button>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 9 }}>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <select
                className="studio-select"
                value={currentAutoEq.target_style}
                onChange={(e) =>
                  pushAutoEq({ ...currentAutoEq, target_style: e.target.value as TargetToneStyle })
                }
              >
                <option value="balanced">{t('studio.autoeqBalanced')}</option>
                <option value="vocal_clarity">{t('studio.autoeqVocal')}</option>
                <option value="warm_cinema">{t('studio.autoeqCinema')}</option>
                <option value="fps_tactical">{t('studio.autoeqFps')}</option>
                <option value="custom_reference">{t('studio.autoeqCustom')}</option>
              </select>

              <select
                className="studio-select"
                value={currentAutoEq.speed}
                onChange={(e) =>
                  pushAutoEq({ ...currentAutoEq, speed: e.target.value as ResponseSpeed })
                }
              >
                <option value="smooth">{t('studio.autoeqSpeedSmooth')}</option>
                <option value="medium">{t('studio.autoeqSpeedMedium')}</option>
                <option value="fast">{t('studio.autoeqSpeedFast')}</option>
              </select>
            </div>

            <div>
              <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, marginBottom: 3 }}>
                <span>{t('studio.autoeqIntensity', { db: (currentAutoEq.intensity * 6).toFixed(1) })}</span>
                <span className="mono">{Math.round(currentAutoEq.intensity * 100)}%</span>
              </div>
              <input
                type="range"
                className="studio-slider"
                style={{ width: '100%' }}
                min={0}
                max={1}
                step={0.05}
                value={currentAutoEq.intensity}
                onChange={(e) =>
                  pushAutoEq({ ...currentAutoEq, intensity: parseFloat(e.target.value) })
                }
              />
            </div>

            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              <button
                className={`btn btn-sm ${currentAutoEq.silence_freeze_enabled ? 'btn-primary' : ''}`}
                onClick={() =>
                  pushAutoEq({
                    ...currentAutoEq,
                    silence_freeze_enabled: !currentAutoEq.silence_freeze_enabled,
                  })
                }
              >
                {t('studio.autoeqSilenceFreeze')}
              </button>

              {!isAppMode && (
                <button
                  className={`btn btn-sm ${currentAutoEq.learning_reference ? 'btn-warn active' : ''}`}
                  onClick={() => {
                    if (currentAutoEq.learning_reference) {
                      onCommitLearnedRef();
                    } else {
                      pushAutoEq({ ...currentAutoEq, enabled: true, learning_reference: true });
                    }
                  }}
                >
                  {currentAutoEq.learning_reference
                    ? t('studio.autoeqSaveLearned')
                    : t('studio.autoeqLearnRef')}
                </button>
              )}
            </div>
          </div>
        </section>

        {/* 2. Listening Comfort Suite */}
        {activeDeviceProfile && (
          <section className="rack-panel">
            <div className="panel-header">
              <div className="panel-title-group">
                <Moon size={14} style={{ color: 'var(--sig-bass)' }} />
                <h3 className="panel-title">{t('studio.comfortTitle')}</h3>
              </div>
              <span className="panel-subtitle mono">{t('studio.comfortMasterOutput')}</span>
            </div>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 9 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <button
                  className={`btn btn-sm ${activeDeviceProfile.comfort.night_mode_enabled ? 'btn-safe active' : ''}`}
                  onClick={() =>
                    pushComfort({
                      ...activeDeviceProfile.comfort,
                      night_mode_enabled: !activeDeviceProfile.comfort.night_mode_enabled,
                    })
                  }
                >
                  {t('studio.comfortNightMode', { lufs: activeDeviceProfile.comfort.night_target_lufs })}
                </button>
                <button
                  className={`btn btn-sm ${activeDeviceProfile.comfort.dynamic_loudness_enabled ? 'btn-primary' : ''}`}
                  onClick={() =>
                    pushComfort({
                      ...activeDeviceProfile.comfort,
                      dynamic_loudness_enabled: !activeDeviceProfile.comfort.dynamic_loudness_enabled,
                    })
                  }
                  title={t('studio.comfortDynamicLoudnessTooltip')}
                >
                  {t('studio.comfortDynamicLoudness')}
                </button>
              </div>

              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
                <span style={{ fontSize: 11, display: 'flex', alignItems: 'center', gap: 4 }}>
                  <Ear size={12} /> {t('studio.comfortCrossfeed')}
                </span>
                <select
                  className="studio-select"
                  value={activeDeviceProfile.comfort.crossfeed}
                  onChange={(e) =>
                    pushComfort({
                      ...activeDeviceProfile.comfort,
                      crossfeed: e.target.value as CrossfeedLevel,
                    })
                  }
                >
                  <option value="off">{t('studio.comfortCrossfeedOff')}</option>
                  <option value="light">{t('studio.comfortCrossfeedLight')}</option>
                  <option value="medium">{t('studio.comfortCrossfeedMedium')}</option>
                  <option value="strong">{t('studio.comfortCrossfeedStrong')}</option>
                </select>
              </div>

              <div
                style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}
                title={t('studio.comfortSystemMasterTooltip')}
              >
                <button
                  className={`btn btn-sm ${systemMuted || (draggingSysVol ?? systemVolume) <= 0.001 ? 'btn-danger active' : ''}`}
                  style={{ padding: '4px 6px' }}
                  aria-label={systemMuted ? t('studio.comfortUnmuteAria') : t('studio.comfortMuteAria')}
                  aria-pressed={systemMuted}
                  onClick={() => onSetMasterMute(!systemMuted)}
                >
                  {systemMuted || (draggingSysVol ?? systemVolume) <= 0.001 ? (
                    <VolumeX size={12} />
                  ) : (
                    <Volume2 size={12} />
                  )}
                </button>
                <span style={{ fontSize: 11, whiteSpace: 'nowrap' }}>{t('studio.comfortSystemMaster')}</span>
                <input
                  type="range"
                  aria-label={t('transport.systemMasterVolumeAria')}
                  className="studio-slider"
                  style={{ flex: 1 }}
                  min={0}
                  max={1}
                  step={0.01}
                  value={draggingSysVol ?? systemVolume}
                  onPointerDown={() => {
                    isSysVolDraggingRef.current = true;
                    setDraggingSysVol(systemVolume);
                  }}
                  onChange={(e) => {
                    const v = parseFloat(e.target.value);
                    if (isSysVolDraggingRef.current) {
                      setDraggingSysVol(v);
                    }
                    onSetMasterVolume(v);
                  }}
                  onPointerUp={() => {
                    isSysVolDraggingRef.current = false;
                    setDraggingSysVol(null);
                  }}
                  onPointerCancel={() => {
                    isSysVolDraggingRef.current = false;
                    setDraggingSysVol(null);
                  }}
                  onBlur={() => {
                    isSysVolDraggingRef.current = false;
                    setDraggingSysVol(null);
                  }}
                />
                <span
                  className="mono"
                  style={{
                    fontSize: 11,
                    minWidth: 42,
                    textAlign: 'right',
                    color:
                      systemMuted || (draggingSysVol ?? systemVolume) <= 0.001
                        ? 'var(--sig-clip)'
                        : 'var(--text-primary)',
                  }}
                >
                  {systemMuted ? t('studio.comfortMuteShort') : `${Math.round((draggingSysVol ?? systemVolume) * 100)}%`}
                </span>
              </div>

              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
                <span style={{ fontSize: 11 }}>{t('studio.comfortBalance')}</span>
                <input
                  type="range"
                  className="studio-slider"
                  style={{ flex: 1 }}
                  min={-1}
                  max={1}
                  step={0.05}
                  value={activeDeviceProfile.comfort.stereo_balance}
                  onChange={(e) =>
                    pushComfort({
                      ...activeDeviceProfile.comfort,
                      stereo_balance: parseFloat(e.target.value),
                    })
                  }
                />
                <button
                  className={`btn btn-sm ${activeDeviceProfile.comfort.mono_sum ? 'btn-warn active' : ''}`}
                  onClick={() =>
                    pushComfort({
                      ...activeDeviceProfile.comfort,
                      mono_sum: !activeDeviceProfile.comfort.mono_sum,
                    })
                  }
                >
                  {t('studio.comfortMono')}
                </button>
              </div>
            </div>
          </section>
        )}

        {/* 3. Partitioned FFT Convolution IR Engine */}
        {activeDeviceProfile && (
          <section className="rack-panel">
            <div className="panel-header">
              <div className="panel-title-group">
                <Waves size={14} style={{ color: 'var(--sig-mid)' }} />
                <h3 className="panel-title">{t('studio.convTitle')}</h3>
              </div>
              <button
                className={`btn btn-sm ${activeDeviceProfile.convolution.enabled ? 'btn-safe active' : ''}`}
                onClick={() =>
                  pushConvolution({
                    ...activeDeviceProfile.convolution,
                    enabled: !activeDeviceProfile.convolution.enabled,
                    preset_id: activeDeviceProfile.convolution.preset_id ?? 'nearfield_studio',
                  })
                }
              >
                {activeDeviceProfile.convolution.enabled ? t('common.active') : t('common.off')}
              </button>
            </div>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              <select
                className="studio-select"
                value={activeDeviceProfile.convolution.preset_id ?? 'nearfield_studio'}
                onChange={(e) =>
                  pushConvolution({
                    ...activeDeviceProfile.convolution,
                    preset_id: e.target.value,
                    file_path: null,
                  })
                }
              >
                <option value="nearfield_studio">{t('studio.convNearfield')}</option>
                <option value="warm_listening_room">{t('studio.convWarmRoom')}</option>
                <option value="tight_vocal_booth">{t('studio.convVocalBooth')}</option>
              </select>

              <input
                className="studio-input mono"
                placeholder={t('studio.convPathPlaceholder')}
                value={activeDeviceProfile.convolution.file_path ?? ''}
                onChange={(e) =>
                  pushConvolution({
                    ...activeDeviceProfile.convolution,
                    file_path: e.target.value.trim() ? e.target.value : null,
                  })
                }
              />

              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, marginBottom: 3 }}>
                  <span>{t('studio.convWetDryMix')}</span>
                  <span className="mono">{Math.round(activeDeviceProfile.convolution.wet_mix * 100)}%</span>
                </div>
                <input
                  type="range"
                  className="studio-slider"
                  style={{ width: '100%' }}
                  min={0}
                  max={1}
                  step={0.02}
                  value={activeDeviceProfile.convolution.wet_mix}
                  onChange={(e) =>
                    pushConvolution({
                      ...activeDeviceProfile.convolution,
                      wet_mix: parseFloat(e.target.value),
                    })
                  }
                />
              </div>
            </div>
          </section>
        )}
      </div>
    </div>
  );
};
