import React from 'react';
import {
  Activity,
  Download,
  Minimize2,
  Power,
  ShieldAlert,
  ShieldCheck,
  Sliders,
  Waves,
  Zap,
} from 'lucide-react';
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
  };
  installingDriver: boolean;
  onToggleBypass: () => void;
  onToggleTestSignal: () => void;
  onChangeMode: (mode: EngineMode, sinkId: string | null) => void;
  onInstallDriver: () => void;
  onResetDose: () => void;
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
  };
}

export const TopTransportBar: React.FC<Props> = ({
  config,
  snapshot,
  visHud,
  installingDriver,
  onToggleBypass,
  onToggleTestSignal,
  onChangeMode,
  onInstallDriver,
  onResetDose,
  onMinimizeToTray,
}) => {
  const virtualCandidates = snapshot.devices.filter((d) => d.is_virtual_candidate);

  return (
    <header className="transport-bar">
      <div className="brand-cluster">
        <div className="brand-mark">
          <Activity size={17} />
        </div>
        <div>
          <div className="brand-title">NadaEQ Studio</div>
          <div className="brand-sub mono">RUST REAL-TIME DSP • WASAPI ROUTER</div>
        </div>
      </div>

      <div className="transport-controls">
        {/* Safe Engine Mode Switcher */}
        <select
          className="studio-select"
          style={{ maxWidth: 168 }}
          value={config.engine_mode}
          onChange={(e) => onChangeMode(e.target.value as EngineMode, config.virtual_sink_id)}
          title="โหมดทำงานของระบบเสียง"
        >
          <option value="passive_monitor">Monitor + OS Priority</option>
          <option value="active_virtual_sink" disabled={!config.virtual_sink_id}>
            Active Per-App DSP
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
          title="เลือกอุปกรณ์ Virtual Sink ตัวกลาง (ป้องกันเสียงลูปอัตโนมัติ)"
        >
          <option value="">Virtual Sink: ยังไม่เลือก</option>
          {virtualCandidates.map((d) => (
            <option key={d.device_id} value={d.device_id}>
              Sink: {d.friendly_name}
            </option>
          ))}
          {snapshot.devices
            .filter((d) => !d.is_virtual_candidate)
            .map((d) => (
              <option key={d.device_id} value={d.device_id}>
                [Other] {d.friendly_name}
              </option>
            ))}
        </select>

        {/* 1-Click WHQL Virtual Driver Installer when no virtual cable is detected */}
        {virtualCandidates.length === 0 && (
          <button
            className="btn btn-sm btn-primary"
            disabled={installingDriver}
            onClick={onInstallDriver}
            title="ติดตั้งไดรเวอร์เสียงจำลอง WHQL (VB-Audio Virtual Cable) แบบคลิกเดียวสำหรับ Per-App DSP"
          >
            <Download size={12} />
            {installingDriver ? 'Installing Driver...' : 'Install Virtual Driver'}
          </button>
        )}

        {/* Watchdog Armed Indicator */}
        <span
          className={`pill-badge ${snapshot.watchdog_armed ? 'safe' : ''}`}
          title="Safe Exit & Crash Watchdog คืนค่าลำโพงหลักอัตโนมัติหากปิดแอปหรือแครช"
        >
          {snapshot.watchdog_armed ? <ShieldCheck size={12} /> : <Sliders size={12} />}
          {snapshot.watchdog_armed ? 'Watchdog Armed' : 'Safe Standby'}
        </span>

        {/* Built-in Studio Test Signal */}
        <button
          className={`btn btn-sm ${snapshot.test_signal_active ? 'btn-safe active' : ''}`}
          onClick={onToggleTestSignal}
          title="เปิดสัญญาณเสียงทดสอบในตัว (Bass Kick + Mid Chord + Treble Shimmer) สำหรับทดสอบ EQ/AutoEQ และกราฟคลื่นเสียง"
        >
          <Waves size={12} />
          {snapshot.test_signal_active ? 'Test Signal ON' : 'Test Signal'}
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
            title="ขณะนี้อยู่ในโหมด Monitor Only (เสียงยังไม่ผ่าน EQ / ViPER FX) • คลิกเพื่อเปิดใช้งานระบบปรับแต่งเสียงจริง"
          >
            <Zap size={12} />
            MONITOR ONLY • เปิด DSP
          </button>
        ) : (
          <button
            className={`btn ${config.global_bypass ? 'btn-danger active' : 'btn-safe active'}`}
            onClick={onToggleBypass}
            title="ปิด/เปิดการประมวลผล EQ และเอฟเฟกต์ทั้งหมด (Ctrl+Alt+E)"
          >
            <Power size={13} />
            {config.global_bypass ? 'BYPASSED' : 'DSP ACTIVE'}
          </button>
        )}
      </div>

      {/* Live Calibrated Telemetry Strip */}
      <div className="telemetry-strip">
        <div className="telemetry-cell">
          <span className="telemetry-label">Output</span>
          <span className="telemetry-val mono" style={{ maxWidth: 108, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            {snapshot.active_primary_device_name}
          </span>
        </div>
        <div className="telemetry-cell">
          <span className="telemetry-label">Short LUFS</span>
          <span className="telemetry-val mono">
            {visHud.lufs > -69 ? `${visHud.lufs.toFixed(1)}` : '—'}
          </span>
        </div>
        <div className="telemetry-cell">
          <span className="telemetry-label">Peak dBFS</span>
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
          title="ปริมาณเสียงสะสมถนอมหู (NIOSH 85dB 8h) • คลิกเพื่อรีเซ็ต"
        >
          {visHud.hearingWarning ? <ShieldAlert size={12} /> : <ShieldCheck size={12} />}
          <span className="mono">Dose {visHud.dosePct.toFixed(1)}%</span>
        </button>
        <button
          className="btn btn-sm"
          onClick={onMinimizeToTray}
          title="พับหน้าต่างลง System Tray แบบประหยัดหน่วยความจำสูงสุด (คืน RAM หน้าจอ WebView2 เหลือ 0 MB โดยที่ระบบเสียง EQ / ViPER FX ยังทำงานต่อปกติ 100%)"
        >
          <Minimize2 size={12} />
          <span className="mono">0 MB Tray</span>
        </button>
      </div>
    </header>
  );
};
