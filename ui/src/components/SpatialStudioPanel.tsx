import React, { useState } from 'react';
import { AlertTriangle, CheckCircle2, FileAudio, Headphones, Orbit, Power, Radio } from 'lucide-react';
import { inspectHrtfFile } from '../ipc/bridge';
import { RotaryKnob } from './RotaryKnob';
import {
  DEFAULT_BINAURAL,
  type BinauralConfig,
  type DeviceProfile,
  type EngineSnapshot,
  type GlobalConfig,
  type HrtfProfile,
} from '../types/nada';

interface Props {
  config: GlobalConfig;
  snapshot: EngineSnapshot;
  selectedDeviceId: string;
  onSelectDevice: (deviceId: string) => void;
  onUpdateDeviceProfile: (profile: DeviceProfile) => void;
}

const HRTF_PROFILES: { id: HrtfProfile; label: string; desc: string }[] = [
  {
    id: 'kemar_standard',
    label: 'KEMAR Reference',
    desc: 'MIT KEMAR balanced spherical-head binaural response',
  },
  {
    id: 'gaming_fps71',
    label: 'Gaming FPS 7.1',
    desc: 'Sharp rear/side footstep cues & tight low-reverb pinna imaging',
  },
  {
    id: 'cinema_theater71',
    label: 'Cinema Theater 7.1',
    desc: 'Expansive Dolby-style surround stage with deep LFE warmth',
  },
  {
    id: 'studio_reference',
    label: 'Studio Nearfield',
    desc: 'Natural ±30° nearfield speaker crosstalk for accurate mixing',
  },
  {
    id: 'custom_sofa',
    label: 'Custom .wav / .sofa HRIR',
    desc: 'Load HeSuVi / KEMAR .wav HRIR or Uncompressed .sofa',
  },
];

const VIRTUAL_SPEAKERS = [
  { id: 'FC', label: 'FC', angleDeg: 0, radius: 74, sub: false, surround: false },
  { id: 'FL', label: 'FL', angleDeg: -32, radius: 74, sub: false, surround: false },
  { id: 'FR', label: 'FR', angleDeg: 32, radius: 74, sub: false, surround: false },
  { id: 'LFE', label: 'LFE', angleDeg: 18, radius: 52, sub: true, surround: false },
  { id: 'SL', label: 'SL', angleDeg: -95, radius: 74, sub: false, surround: true },
  { id: 'SR', label: 'SR', angleDeg: 95, radius: 74, sub: false, surround: true },
  { id: 'BL', label: 'BL', angleDeg: -145, radius: 74, sub: false, surround: true },
  { id: 'BR', label: 'BR', angleDeg: 145, radius: 74, sub: false, surround: true },
];

export const SpatialStudioPanel: React.FC<Props> = ({
  config,
  snapshot,
  selectedDeviceId,
  onSelectDevice,
  onUpdateDeviceProfile,
}) => {
  const [sofaStatus, setSofaStatus] = useState<string>('');
  const [sofaError, setSofaError] = useState<string>('');

  const defaultPrimaryId =
    snapshot.active_primary_device_id ||
    snapshot.devices.find((d) => !d.is_designated_sink)?.device_id ||
    Object.keys(config.devices)[0] ||
    '';

  const resolvedDevId = selectedDeviceId || defaultPrimaryId;
  const activeDeviceProfile: DeviceProfile | null = resolvedDevId
    ? config.devices[resolvedDevId] ?? null
    : null;
  const targetMissing = resolvedDevId !== '' && activeDeviceProfile === null;

  const binaural: BinauralConfig = activeDeviceProfile?.binaural ?? DEFAULT_BINAURAL;

  const patchBinaural = (patch: Partial<BinauralConfig>) => {
    if (!activeDeviceProfile || targetMissing) return;
    onUpdateDeviceProfile({
      ...activeDeviceProfile,
      binaural: { ...binaural, ...patch },
    });
  };

  const handleVerifySofa = async () => {
    if (!activeDeviceProfile || targetMissing) return;
    const pinnedProfile = activeDeviceProfile;
    const pinnedBinaural = binaural;
    const path = (pinnedBinaural.sofa_file_path ?? '').trim();
    if (!path) {
      setSofaError('กรุณาระบุเส้นทางไฟล์ HeSuVi / KEMAR .wav HRIR หรือ Uncompressed .sofa');
      setSofaStatus('');
      return;
    }
    setSofaError('');
    try {
      const desc = await inspectHrtfFile(path);
      setSofaStatus(desc);
      onUpdateDeviceProfile({
        ...pinnedProfile,
        binaural: {
          ...pinnedBinaural,
          enabled: true,
          profile: 'custom_sofa',
          sofa_file_path: path,
        },
      });
    } catch (e) {
      setSofaError(String(e));
      setSofaStatus('');
    }
  };

  const off = !binaural.enabled || targetMissing;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {/* Spatial Header & Profile Bar */}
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
              อุปกรณ์ที่เลือกไว้ไม่พบในระบบแล้ว (หยุดการแก้ไขเพื่อป้องกันการเขียนทับอุปกรณ์อื่น)
            </span>
            {defaultPrimaryId && (
              <button
                className="btn btn-sm btn-primary"
                onClick={() => onSelectDevice(defaultPrimaryId)}
              >
                Switch to Primary
              </button>
            )}
          </div>
        )}
        <div className="panel-header" style={{ flexWrap: 'wrap' }}>
          <div className="panel-title-group">
            <Orbit size={16} style={{ color: 'var(--sig-autoeq)' }} />
            <div>
              <h2 className="panel-title">HRTF Virtual 7.1 Binaural Surround &amp; HRIR Spatial Studio</h2>
              <div className="panel-subtitle">
                จำลองเวทีเสียงรอบทิศทาง 7.1 รอบศีรษะด้วย Woodworth ITD/ILD + Pinna Cues และรองรับไฟล์ HeSuVi / KEMAR .wav HRIR หรือ Uncompressed .sofa
              </div>
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <select
              className="studio-select"
              aria-label="Target Output Device for HRTF"
              value={resolvedDevId}
              onChange={(e) => onSelectDevice(e.target.value)}
            >
              {snapshot.devices
                .filter((d) => !d.is_designated_sink)
                .map((d) => (
                  <option key={d.device_id} value={d.device_id}>
                    Output: {d.friendly_name}
                  </option>
                ))}
            </select>

            <button
              className={`btn btn-sm ${binaural.virtual_71_enabled ? 'btn-primary' : ''}`}
              disabled={off}
              aria-pressed={binaural.virtual_71_enabled}
              onClick={() => patchBinaural({ virtual_71_enabled: !binaural.virtual_71_enabled })}
            >
              <Radio size={12} /> {binaural.virtual_71_enabled ? 'Virtual 7.1 ON' : 'Stereo Binaural'}
            </button>

            <button
              className={`btn ${binaural.enabled ? 'btn-safe active' : 'btn-primary'}`}
              disabled={targetMissing}
              aria-pressed={binaural.enabled}
              onClick={() => patchBinaural({ enabled: !binaural.enabled })}
            >
              <Power size={13} /> {binaural.enabled ? 'HRTF ACTIVE' : 'HRTF OFF'}
            </button>
          </div>
        </div>

        <div className="fx-preset-bar">
          <span className="panel-subtitle mono" style={{ marginRight: 4 }}>
            HRTF MODEL:
          </span>
          {HRTF_PROFILES.map((p) => (
            <button
              key={p.id}
              className={`btn btn-sm ${binaural.profile === p.id ? 'btn-primary' : ''}`}
              title={p.desc}
              onClick={() => patchBinaural({ enabled: true, profile: p.id })}
            >
              {p.label}
            </button>
          ))}
        </div>
      </section>

      {/* Main Spatial Split: 7.1 Radar Stage + Biometric Rotary Knobs & .sofa Loader */}
      <div className="spatial-grid">
        {/* Virtual 7.1 Speaker Stage Radar */}
        <section className={`rack-panel spatial-radar-card ${!off ? 'is-live' : ''}`}>
          <div className="panel-header" style={{ marginBottom: 6 }}>
            <div className="panel-title-group">
              <Headphones size={14} style={{ color: 'var(--sig-autoeq)' }} />
              <span className="panel-title">Virtual 7.1 Soundstage Radar</span>
            </div>
            <span className={`pill-badge mono ${!off ? 'accent' : ''}`}>
              {off ? 'BYPASSED' : binaural.virtual_71_enabled ? '7.1 CHANNELS' : '2.0 BINAURAL'}
            </span>
          </div>

          <div className="radar-svg-wrap">
            <svg viewBox="0 0 220 220" width="210" height="210" aria-label="Virtual 7.1 Speaker Stage">
              {/* Concentric Acoustic Distance Rings */}
              <circle cx="110" cy="110" r="88" fill="var(--bg-inset)" stroke="var(--border-hairline)" strokeWidth="1" />
              <circle cx="110" cy="110" r="62" fill="none" stroke="var(--border-hairline)" strokeDasharray="3 3" strokeWidth="1" />
              <circle cx="110" cy="110" r="36" fill="none" stroke="var(--border-hairline)" strokeWidth="1" />
              <line x1="110" y1="22" x2="110" y2="198" stroke="var(--border-hairline)" strokeWidth="1" />
              <line x1="22" y1="110" x2="198" y2="110" stroke="var(--border-hairline)" strokeWidth="1" />

              {/* Listener Head & Ears */}
              <path
                d="M 103 94 L 110 86 L 117 94"
                fill="none"
                stroke={off ? 'var(--text-muted)' : 'var(--sig-autoeq)'}
                strokeWidth="2"
                strokeLinecap="round"
              />
              <circle
                cx="110"
                cy="110"
                r={12 + (binaural.head_width_cm - 12) * 0.4}
                fill="var(--bg-elevated)"
                stroke={off ? 'var(--border-subtle)' : 'var(--sig-accent)'}
                strokeWidth="2"
              />
              {/* Left & Right Ear Indicators */}
              <rect x="92" y="105" width="4" height="10" rx="2" fill="var(--text-secondary)" />
              <rect x="124" y="105" width="4" height="10" rx="2" fill="var(--text-secondary)" />

              {/* Virtual 7.1 Speaker Nodes */}
              {VIRTUAL_SPEAKERS.map((spk) => {
                const rad = ((spk.angleDeg - 90) * Math.PI) / 180;
                const x = 110 + spk.radius * Math.cos(rad);
                const y = 110 + spk.radius * Math.sin(rad);
                const active = !off && (!spk.surround || binaural.virtual_71_enabled);
                const color = spk.sub
                  ? 'var(--sig-bass)'
                  : spk.surround
                    ? 'var(--sig-autoeq)'
                    : 'var(--sig-accent)';
                return (
                  <g key={spk.id}>
                    {active && (
                      <line
                        x1="110"
                        y1="110"
                        x2={x}
                        y2={y}
                        stroke={color}
                        strokeWidth="1.2"
                        strokeDasharray="2 3"
                        opacity="0.45"
                      />
                    )}
                    <circle
                      cx={x}
                      cy={y}
                      r={spk.sub ? 10 : 12}
                      fill={active ? 'var(--bg-elevated)' : 'var(--bg-panel)'}
                      stroke={active ? color : 'var(--border-subtle)'}
                      strokeWidth={active ? 2 : 1}
                      style={active ? { filter: `drop-shadow(0 0 5px ${color})` } : undefined}
                    />
                    <text
                      x={x}
                      y={y + 3.5}
                      textAnchor="middle"
                      fontSize="8.5"
                      fontFamily="var(--font-mono)"
                      fontWeight="700"
                      fill={active ? 'var(--text-primary)' : 'var(--text-muted)'}
                    >
                      {spk.label}
                    </text>
                  </g>
                );
              })}
            </svg>
          </div>
          <div className="panel-subtitle mono" style={{ textAlign: 'center' }}>
            ITD Model: Woodworth Sphere ({binaural.head_width_cm.toFixed(1)} cm) • Rear Pinna Notch 7.8 kHz
          </div>
        </section>

        {/* Biometric HRTF Knobs & Personalized .sofa Loader */}
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <section className="rack-panel">
            <div className="panel-header">
              <div className="panel-title-group">
                <h3 className="panel-title">Biometric Acoustic Tuning</h3>
              </div>
              <span className="panel-subtitle">ปรับขนาดศีรษะและมิติใบหูให้ตรงกับการได้ยินจริง</span>
            </div>

            <div className="fx-knobs-row">
              <RotaryKnob
                label="Head Width"
                value={binaural.head_width_cm}
                min={12}
                max={22}
                step={0.2}
                defaultValue={15.2}
                disabled={off}
                accentVar="var(--sig-autoeq)"
                formatValue={(v) => `${v.toFixed(1)} cm`}
                onChange={(v) => patchBinaural({ head_width_cm: v })}
              />
              <RotaryKnob
                label="Pinna Cue"
                value={binaural.pinna_cue_strength}
                min={0}
                max={1.5}
                step={0.05}
                defaultValue={1.0}
                disabled={off}
                accentVar="var(--sig-accent)"
                formatValue={(v) => `${Math.round(v * 100)}%`}
                onChange={(v) => patchBinaural({ pinna_cue_strength: v })}
              />
              <RotaryKnob
                label="Room Space"
                value={binaural.room_ambience}
                min={0}
                max={1}
                step={0.02}
                defaultValue={0.25}
                disabled={off}
                accentVar="var(--sig-mid)"
                formatValue={(v) => `${Math.round(v * 100)}%`}
                onChange={(v) => patchBinaural({ room_ambience: v })}
              />
              <RotaryKnob
                label="Sub LFE"
                value={binaural.lfe_gain_db}
                min={-12}
                max={12}
                step={0.5}
                defaultValue={0}
                disabled={off}
                accentVar="var(--sig-bass)"
                formatValue={(v) => `${v >= 0 ? '+' : ''}${v.toFixed(1)} dB`}
                onChange={(v) => patchBinaural({ lfe_gain_db: v })}
              />
            </div>
          </section>

          {/* Personalized .sofa / HeSuVi .wav HRIR Loader */}
          <section className="rack-panel">
            <div className="panel-header">
              <div className="panel-title-group">
                <FileAudio size={15} style={{ color: 'var(--sig-accent)' }} />
                <h3 className="panel-title">HeSuVi / KEMAR .wav HRIR &amp; Uncompressed .sofa Loader</h3>
              </div>
            </div>

            <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
              <input
                aria-label="HRIR WAV or Uncompressed SOFA file path"
                className="studio-input mono"
                style={{ flex: 1 }}
                disabled={targetMissing}
                placeholder="C:\Path\To\HeSuVi_71.wav หรือ Uncompressed_KEMAR.sofa"
                value={binaural.sofa_file_path ?? ''}
                onChange={(e) => patchBinaural({ sofa_file_path: e.target.value || null })}
              />
              <button className="btn btn-primary" disabled={targetMissing} onClick={handleVerifySofa}>
                <CheckCircle2 size={13} /> Load &amp; Verify
              </button>
            </div>

            {sofaStatus && (
              <div className="pill-badge safe mono" role="status" style={{ marginTop: 8 }}>
                {sofaStatus}
              </div>
            )}
            {sofaError && (
              <div className="pill-badge clip mono" role="alert" style={{ marginTop: 8 }}>
                {sofaError}
              </div>
            )}
            <div className="panel-subtitle" style={{ marginTop: 6 }}>
              รองรับ HeSuVi / KEMAR .wav HRIR (2-ch / 7-ch / 14-ch) หรือ Uncompressed .sofa (ไฟล์ .sofa ที่บีบอัดด้วย HDF5 zlib/deflate จะไม่ถูกจำลองหลอกและจะแจ้งให้ใช้ไฟล์ .wav HRIR แทน)
            </div>
          </section>
        </div>
      </div>
    </div>
  );
};
