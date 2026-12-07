import React from 'react';
import { Mic, Sparkles, ShieldCheck } from 'lucide-react';
import type { EngineSnapshot, GlobalConfig, MicChainConfig } from '../types/nada';

interface Props {
  config: GlobalConfig;
  snapshot: EngineSnapshot;
  onUpdateMic: (mic: MicChainConfig) => void;
}

const MIC_PRESETS: Record<string, { label: string; low: number; mud: number; pres: number; air: number }> = {
  broadcast: { label: 'Broadcast Warm', low: 3.0, mud: -2.5, pres: 2.0, air: 1.5 },
  streamer: { label: 'Streamer Crisp', low: 1.0, mud: -3.0, pres: 3.5, air: 2.5 },
  clean: { label: 'Clean Meeting', low: 0.0, mud: -2.0, pres: 1.5, air: 0.5 },
};

export const MicStudioPanel: React.FC<Props> = ({ config, snapshot, onUpdateMic }) => {
  const mic = config.mic;

  const applyMicPreset = (key: string) => {
    const p = MIC_PRESETS[key];
    if (!p) return;
    const bands = mic.eq.bands.map((b, i) => {
      if (i === 1) return { ...b, gain_db: p.low };
      if (i === 2) return { ...b, gain_db: p.mud };
      if (i === 3) return { ...b, gain_db: p.pres };
      if (i === 4) return { ...b, gain_db: p.air };
      return b;
    });
    onUpdateMic({ ...mic, eq: { ...mic.eq, name: p.label, bands } });
  };

  return (
    <section className="rack-panel">
      <div className="panel-header">
        <div className="panel-title-group">
          <Mic size={16} style={{ color: 'var(--sig-accent)' }} />
          <h2 className="panel-title">AI Microphone Studio (nnnoiseless RNNoise)</h2>
          <span className={`pill-badge ${mic.enabled ? 'safe' : ''}`}>
            {mic.enabled ? 'PROCESSING LIVE' : 'STANDBY'}
          </span>
        </div>

        <button
          className={`btn ${mic.enabled ? 'btn-safe active' : 'btn-primary'}`}
          aria-pressed={mic.enabled}
          onClick={() => onUpdateMic({ ...mic, enabled: !mic.enabled })}
        >
          {mic.enabled ? 'Mic Chain ON' : 'Enable Mic Chain'}
        </button>
      </div>

      {/* Live Voice Activity Detector Meter */}
      <div style={{ marginBottom: 14 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, marginBottom: 4 }}>
          <span style={{ color: 'var(--text-secondary)' }}>AI Voice Activity Probability (RNNoise VAD)</span>
          <span className="mono">{Math.round(snapshot.mic_vad_probability * 100)}%</span>
        </div>
        <div className="meter-bar-track">
          <div
            className="meter-bar-fill"
            style={{
              transform: `scaleX(${Math.max(0, Math.min(1, snapshot.mic_vad_probability)).toFixed(4)})`,
            }}
          />
        </div>
      </div>

      <div className="studio-controls-grid">
        {/* Device Routing */}
        <div className="app-card">
          <h3 className="panel-title">Input & Output Routing</h3>
          <label style={{ fontSize: 11, color: 'var(--text-secondary)' }}>
            ไมโครโฟนต้นทาง (Physical Mic)
            <select
              className="studio-select"
              style={{ width: '100%', marginTop: 4 }}
              value={mic.input_device_id ?? ''}
              onChange={(e) => onUpdateMic({ ...mic, input_device_id: e.target.value || null })}
            >
              <option value="">Default System Microphone</option>
              {snapshot.capture_devices.map((d) => (
                <option key={d.device_id} value={d.device_id}>
                  {d.friendly_name}
                </option>
              ))}
            </select>
          </label>

          <label style={{ fontSize: 11, color: 'var(--text-secondary)' }}>
            ส่งออกไปที่ (Virtual Mic / Monitor)
            <select
              className="studio-select"
              style={{ width: '100%', marginTop: 4 }}
              value={mic.output_virtual_mic_id ?? ''}
              onChange={(e) =>
                onUpdateMic({ ...mic, output_virtual_mic_id: e.target.value || null })
              }
            >
              <option value="">None (Analyze Only)</option>
              {snapshot.devices
                .filter((d) => !d.is_designated_sink)
                .map((d) => (
                  <option key={d.device_id} value={d.device_id}>
                    {d.friendly_name}
                  </option>
                ))}
            </select>
          </label>

          <div>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11 }}>
              <span>Input Gain</span>
              <span className="mono">{mic.input_gain_db >= 0 ? '+' : ''}{mic.input_gain_db.toFixed(1)} dB</span>
            </div>
            <input
              type="range"
              className="studio-slider"
              style={{ width: '100%' }}
              min={-18}
              max={18}
              step={0.5}
              value={mic.input_gain_db}
              onChange={(e) => onUpdateMic({ ...mic, input_gain_db: parseFloat(e.target.value) })}
            />
          </div>
        </div>

        {/* AI Noise Suppression + Rumble HPF */}
        <div className="app-card">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <h3 className="panel-title" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <Sparkles size={13} style={{ color: 'var(--sig-autoeq)' }} /> AI Noise Suppression
            </h3>
            <button
              className={`btn btn-sm ${mic.ai_denoise_enabled ? 'btn-safe active' : ''}`}
              onClick={() => onUpdateMic({ ...mic, ai_denoise_enabled: !mic.ai_denoise_enabled })}
            >
              {mic.ai_denoise_enabled ? 'ON' : 'OFF'}
            </button>
          </div>

          <div>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11 }}>
              <span>Suppression Blend (ตัดเสียงพัดลม/คีย์บอร์ด)</span>
              <span className="mono">{Math.round(mic.ai_denoise_strength * 100)}%</span>
            </div>
            <input
              type="range"
              className="studio-slider"
              style={{ width: '100%' }}
              min={0}
              max={1}
              step={0.05}
              value={mic.ai_denoise_strength}
              onChange={(e) =>
                onUpdateMic({ ...mic, ai_denoise_strength: parseFloat(e.target.value) })
              }
            />
          </div>

          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginTop: 4 }}>
            <button
              className={`btn btn-sm ${mic.rumble_hpf_enabled ? 'btn-primary' : ''}`}
              onClick={() => onUpdateMic({ ...mic, rumble_hpf_enabled: !mic.rumble_hpf_enabled })}
            >
              Rumble HPF ({Math.round(mic.rumble_hpf_hz)} Hz)
            </button>
            <input
              type="range"
              className="studio-slider"
              style={{ width: 110 }}
              min={40}
              max={180}
              step={5}
              value={mic.rumble_hpf_hz}
              onChange={(e) => onUpdateMic({ ...mic, rumble_hpf_hz: parseFloat(e.target.value) })}
            />
          </div>
        </div>

        {/* Gate + Broadcast Compressor + Voice EQ Presets */}
        <div className="app-card">
          <h3 className="panel-title" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <ShieldCheck size={13} style={{ color: 'var(--sig-mid)' }} /> Dynamics & Voice Tone
          </h3>

          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <button
              className={`btn btn-sm ${mic.gate_enabled ? 'btn-primary' : ''}`}
              onClick={() => onUpdateMic({ ...mic, gate_enabled: !mic.gate_enabled })}
            >
              Noise Gate ({mic.gate_threshold_db} dB)
            </button>
            <input
              type="range"
              className="studio-slider"
              style={{ width: 110 }}
              min={-70}
              max={-18}
              step={1}
              value={mic.gate_threshold_db}
              onChange={(e) =>
                onUpdateMic({ ...mic, gate_threshold_db: parseFloat(e.target.value) })
              }
            />
          </div>

          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <button
              className={`btn btn-sm ${mic.compressor_enabled ? 'btn-primary' : ''}`}
              onClick={() => onUpdateMic({ ...mic, compressor_enabled: !mic.compressor_enabled })}
            >
              Compressor ({mic.compressor_ratio.toFixed(1)}:1)
            </button>
            <input
              type="range"
              className="studio-slider"
              style={{ width: 110 }}
              min={1.5}
              max={8}
              step={0.5}
              value={mic.compressor_ratio}
              onChange={(e) =>
                onUpdateMic({ ...mic, compressor_ratio: parseFloat(e.target.value) })
              }
            />
          </div>

          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', paddingTop: 4 }}>
            {Object.entries(MIC_PRESETS).map(([k, p]) => (
              <button
                key={k}
                className={`btn btn-sm ${mic.eq.name === p.label ? 'btn-primary' : ''}`}
                onClick={() => applyMicPreset(k)}
              >
                {p.label}
              </button>
            ))}
          </div>
        </div>
      </div>
    </section>
  );
};
