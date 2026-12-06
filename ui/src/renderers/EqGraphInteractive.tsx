import React, { useEffect, useRef, useState } from 'react';
import {
  AUTOEQ_RT_FREQS,
  type DecodedVisFrame,
  type EqBand,
  type EqProfile,
} from '../types/nada';

interface Props {
  profile: EqProfile;
  selectedBandId: number | null;
  onSelectBand: (id: number | null) => void;
  onChangeProfile: (next: EqProfile) => void;
  frameRef: React.MutableRefObject<DecodedVisFrame | null>;
  autoEqEnabled: boolean;
}

const MIN_FREQ = 20;
const MAX_FREQ = 20000;
const MIN_DB = -24;
const MAX_DB = 24;
const GRID_FREQS = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];
const GRID_DBS = [-18, -12, -6, 0, 6, 12, 18];

function freqToX(freq: number, w: number): number {
  const t = Math.log10(Math.max(MIN_FREQ, Math.min(MAX_FREQ, freq)) / MIN_FREQ) / Math.log10(MAX_FREQ / MIN_FREQ);
  return t * w;
}

function xToFreq(x: number, w: number): number {
  const t = Math.max(0, Math.min(1, x / Math.max(1, w)));
  return MIN_FREQ * Math.pow(MAX_FREQ / MIN_FREQ, t);
}

function dbToY(db: number, h: number): number {
  const t = (MAX_DB - Math.max(MIN_DB, Math.min(MAX_DB, db))) / (MAX_DB - MIN_DB);
  return t * h;
}

function yToDb(y: number, h: number): number {
  const t = Math.max(0, Math.min(1, y / Math.max(1, h)));
  return MAX_DB - t * (MAX_DB - MIN_DB);
}

/** Fast client-side SVF magnitude approximation matching backend Cytomic SVF for 120fps drag feedback */
function bandMagnitudeDb(band: EqBand, freq: number): number {
  if (!band.enabled) return 0;
  const f0 = Math.max(15, band.freq_hz);
  const ratio = freq / f0;
  const oct = Math.log2(ratio);
  const q = Math.max(0.15, band.q);
  const stages =
    band.slope === 'db48' ? 4 : band.slope === 'db36' ? 3 : band.slope === 'db24' ? 2 : 1;

  switch (band.filter_type) {
    case 'peaking': {
      const bw = 1 / q;
      return band.gain_db * Math.exp(-0.5 * Math.pow(oct / (bw * 0.62), 2));
    }
    case 'low_shelf': {
      const s = 1 / (1 + Math.exp(oct * q * 3.2));
      return band.gain_db * s;
    }
    case 'high_shelf': {
      const s = 1 / (1 + Math.exp(-oct * q * 3.2));
      return band.gain_db * s;
    }
    case 'low_pass': {
      if (ratio <= 0.5) return 0;
      return -10 * stages * Math.log10(1 + Math.pow(ratio, 4));
    }
    case 'high_pass': {
      if (ratio >= 2.0) return 0;
      return -10 * stages * Math.log10(1 + Math.pow(1 / ratio, 4));
    }
    case 'notch': {
      const bw = 0.35 / q;
      return -24 * Math.exp(-0.5 * Math.pow(oct / bw, 2));
    }
    case 'band_pass': {
      const bw = 0.7 / q;
      return -10 * Math.log10(1 + Math.pow(oct / bw, 2));
    }
    case 'tilt': {
      const s = 1 / (1 + Math.exp(-oct * 2.2));
      return band.gain_db * (s - 0.5);
    }
    case 'all_pass':
      return 0;
  }
}

function evalAutoEqCurveDb(gains: Float32Array, freq: number): number {
  let sum = 0;
  for (let i = 0; i < Math.min(gains.length, AUTOEQ_RT_FREQS.length); i++) {
    const g = gains[i];
    if (Math.abs(g) < 0.03) continue;
    const oct = Math.log2(freq / AUTOEQ_RT_FREQS[i]);
    sum += g * Math.exp(-0.5 * Math.pow(oct / 0.58, 2));
  }
  return sum;
}

export const EqGraphInteractive: React.FC<Props> = ({
  profile,
  selectedBandId,
  onSelectBand,
  onChangeProfile,
  frameRef,
  autoEqEnabled,
}) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const draggingRef = useRef<number | null>(null);
  const [hoverBandId, setHoverBandId] = useState<number | null>(null);

  const profileRef = useRef(profile);
  profileRef.current = profile;
  const selectedRef = useRef(selectedBandId);
  selectedRef.current = selectedBandId;
  const hoverRef = useRef(hoverBandId);
  hoverRef.current = hoverBandId;
  const autoEqRef = useRef(autoEqEnabled);
  autoEqRef.current = autoEqEnabled;
  const dirtyRef = useRef(true);

  useEffect(() => {
    dirtyRef.current = true;
  }, [profile, selectedBandId, hoverBandId, autoEqEnabled]);

  useEffect(() => {
    const container = containerRef.current;
    const canvas = canvasRef.current;
    if (!container || !canvas) return;
    const ctx = canvas.getContext('2d', { alpha: false });
    if (!ctx) return;

    // Cache CSS tokens ONCE on mount (eliminates 18 getComputedStyle calls per animation frame!)
    const cs = getComputedStyle(document.documentElement);
    const tok = (k: string, fb: string) => cs.getPropertyValue(k).trim() || fb;
    const colors = {
      bgInset: tok('--bg-inset', '#080a0d'),
      bgElevated: tok('--bg-elevated', '#171c25'),
      bgPanel: tok('--bg-panel', '#11151c'),
      borderHairline: tok('--border-hairline', '#1f2632'),
      borderActive: tok('--border-active', '#3c4d66'),
      textMuted: tok('--text-muted', '#647285'),
      textPrimary: tok('--text-primary', '#eef2f7'),
      textInverse: tok('--text-inverse', '#090c10'),
      sigAutoeq: tok('--sig-autoeq', '#22d3ee'),
      sigAccent: tok('--sig-accent', '#38bdf8'),
      sigWarn: tok('--sig-warn', '#f59e0b'),
    };

    let logicalW = 0;
    let logicalH = 0;
    const syncSize = () => {
      const rect = container.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 1.25);
      logicalW = rect.width;
      logicalH = rect.height;
      const pw = Math.max(1, Math.floor(rect.width * dpr));
      const ph = Math.max(1, Math.floor(rect.height * dpr));
      if (canvas.width !== pw || canvas.height !== ph) {
        canvas.width = pw;
        canvas.height = ph;
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      dirtyRef.current = true;
    };
    syncSize();
    const ro = new ResizeObserver(syncSize);
    ro.observe(container);

    let rafId = 0;
    let lastDrawnSeq = -1;
    let lastDrawMs = 0;
    const draw = () => {
      const nowMs = performance.now();
      const frame = frameRef.current;
      const hasFreshSpectrum =
        frame !== null && frame.wfSeq !== lastDrawnSeq && frame.spectrumPostDb.length > 0;
      if (
        document.visibilityState === 'visible' &&
        (dirtyRef.current || (hasFreshSpectrum && nowMs - lastDrawMs >= 16))
      ) {
        const w = logicalW;
        const h = logicalH;
        if (w > 10 && h > 10) {
          dirtyRef.current = false;
          lastDrawMs = nowMs;
          if (frame) lastDrawnSeq = frame.wfSeq;
          const prof = profileRef.current;

          ctx.fillStyle = colors.bgInset;
          ctx.fillRect(0, 0, w, h);

          // 1. Log-Frequency & dB Reticle
          ctx.strokeStyle = colors.borderHairline;
          ctx.lineWidth = 1;
          ctx.font = '10px "Cascadia Mono", Consolas, monospace';
          ctx.fillStyle = colors.textMuted;

          for (const f of GRID_FREQS) {
            const x = freqToX(f, w);
            ctx.beginPath();
            ctx.moveTo(x, 0);
            ctx.lineTo(x, h);
            ctx.stroke();
            const label = f >= 1000 ? `${f / 1000}k` : `${f}`;
            ctx.fillText(label, Math.min(w - 26, x + 3), h - 6);
          }

          for (const db of GRID_DBS) {
            const y = dbToY(db, h);
            ctx.strokeStyle = db === 0 ? colors.borderActive : colors.borderHairline;
            ctx.beginPath();
            ctx.moveTo(0, y);
            ctx.lineTo(w, y);
            ctx.stroke();
            if (db !== 0) {
              ctx.fillText(`${db > 0 ? '+' : ''}${db}`, 5, y - 3);
            }
          }

          // 2. Real-Time 256-bin RTA Spectrum (Pre-EQ + Post-EQ Fill + Peak Hold)
          if (frame && frame.spectrumPostDb.length > 0) {
            const bins = frame.spectrumPostDb.length;
            const mapSpecY = (db: number) => {
              const norm = (Math.max(-90, Math.min(0, db)) + 90) / 90;
              return h - norm * h * 0.92;
            };

            // Pre-EQ subtle outline
            ctx.strokeStyle = 'rgba(154, 167, 184, 0.25)';
            ctx.lineWidth = 1;
            ctx.beginPath();
            for (let i = 0; i < bins; i++) {
              const sx = (i / (bins - 1)) * w;
              const sy = mapSpecY(frame.spectrumPreDb[i]);
              if (i === 0) ctx.moveTo(sx, sy);
              else ctx.lineTo(sx, sy);
            }
            ctx.stroke();

            // Post-EQ spectrum fill
            ctx.beginPath();
            ctx.moveTo(0, h);
            for (let i = 0; i < bins; i++) {
              const sx = (i / (bins - 1)) * w;
              const sy = mapSpecY(frame.spectrumPostDb[i]);
              ctx.lineTo(sx, sy);
            }
            ctx.lineTo(w, h);
            ctx.closePath();
            ctx.fillStyle = 'rgba(56, 189, 248, 0.13)';
            ctx.fill();

            // Peak Hold trace
            ctx.strokeStyle = 'rgba(56, 189, 248, 0.42)';
            ctx.lineWidth = 1;
            ctx.beginPath();
            for (let i = 0; i < bins; i++) {
              const sx = (i / (bins - 1)) * w;
              const sy = mapSpecY(frame.peakHoldDb[i]);
              if (i === 0) ctx.moveTo(sx, sy);
              else ctx.lineTo(sx, sy);
            }
            ctx.stroke();
          }

          // 3. Live Breathing Real-Time Adaptive AutoEQ Curve Overlay
          if (frame && frame.autoeqLiveGainsDb.length > 0 && autoEqRef.current) {
            ctx.strokeStyle = colors.sigAutoeq;
            ctx.lineWidth = 1.8;
            ctx.setLineDash([5, 3]);
            ctx.beginPath();
            for (let px = 0; px <= w; px += 3) {
              const f = xToFreq(px, w);
              const db = evalAutoEqCurveDb(frame.autoeqLiveGainsDb, f);
              const py = dbToY(db, h);
              if (px === 0) ctx.moveTo(px, py);
              else ctx.lineTo(px, py);
            }
            ctx.stroke();
            ctx.setLineDash([]);
          }

          // 4. Composite Parametric EQ Response Curve + Area Fill
          const samples = Math.floor(w / 2);
          const zeroY = dbToY(0, h);
          ctx.beginPath();
          ctx.moveTo(0, zeroY);
          for (let i = 0; i <= samples; i++) {
            const px = (i / samples) * w;
            const f = xToFreq(px, w);
            let totalDb = 0;
            if (!prof.bypassed) {
              for (const b of prof.bands) {
                totalDb += bandMagnitudeDb(b, f);
              }
            }
            ctx.lineTo(px, dbToY(totalDb, h));
          }
          ctx.lineTo(w, zeroY);
          ctx.closePath();
          ctx.fillStyle = prof.bypassed ? 'rgba(100,114,133,0.08)' : 'rgba(56, 189, 248, 0.14)';
          ctx.fill();

          ctx.strokeStyle = prof.bypassed ? colors.textMuted : colors.sigAccent;
          ctx.lineWidth = 2.2;
          ctx.beginPath();
          for (let i = 0; i <= samples; i++) {
            const px = (i / samples) * w;
            const f = xToFreq(px, w);
            let totalDb = 0;
            if (!prof.bypassed) {
              for (const b of prof.bands) {
                totalDb += bandMagnitudeDb(b, f);
              }
            }
            const py = dbToY(totalDb, h);
            if (i === 0) ctx.moveTo(px, py);
            else ctx.lineTo(px, py);
          }
          ctx.stroke();

          // 5. Interactive Draggable Band Nodes
          for (const band of prof.bands) {
            const bx = freqToX(band.freq_hz, w);
            const by = dbToY(band.gain_db, h);
            const isSel = band.id === selectedRef.current;
            const isHov = band.id === hoverRef.current;
            const isSolo = prof.solo_band_id === band.id;

            const r = isSel ? 9 : isHov ? 8 : 6.5;
            ctx.beginPath();
            ctx.arc(bx, by, r, 0, Math.PI * 2);
            ctx.fillStyle = isSolo
              ? colors.sigWarn
              : !band.enabled
                ? colors.bgElevated
                : isSel
                  ? colors.sigAccent
                  : colors.bgPanel;
            ctx.fill();
            ctx.lineWidth = isSel ? 2.5 : 1.8;
            ctx.strokeStyle = isSolo
              ? colors.sigWarn
              : band.enabled
                ? colors.sigAccent
                : colors.textMuted;
            ctx.stroke();

            ctx.fillStyle = isSel || isSolo ? colors.textInverse : colors.textPrimary;
            ctx.font = 'bold 9px "Cascadia Mono", Consolas, monospace';
            ctx.textAlign = 'center';
            ctx.textBaseline = 'middle';
            ctx.fillText(String(band.id), bx, by + 0.5);
            ctx.textAlign = 'left';
            ctx.textBaseline = 'alphabetic';
          }
        }
      }
      rafId = requestAnimationFrame(draw);
    };

    rafId = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(rafId);
      ro.disconnect();
    };
  }, [frameRef]);

  const hitTestBand = (clientX: number, clientY: number): EqBand | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const x = clientX - rect.left;
    const y = clientY - rect.top;
    for (const band of profile.bands) {
      const bx = freqToX(band.freq_hz, rect.width);
      const by = dbToY(band.gain_db, rect.height);
      if (Math.hypot(x - bx, y - by) <= 13) return band;
    }
    return null;
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const hit = hitTestBand(e.clientX, e.clientY);
    if (hit) {
      if (e.button === 2) {
        // Right-click toggles enabled
        onChangeProfile({
          ...profile,
          bands: profile.bands.map((b) => (b.id === hit.id ? { ...b, enabled: !b.enabled } : b)),
        });
        return;
      }
      draggingRef.current = hit.id;
      onSelectBand(hit.id);
      canvas.setPointerCapture(e.pointerId);
      return;
    }

    // Left-click empty canvas adds a new parametric band (up to 24 bands)
    if (e.button === 0 && profile.bands.length < 24) {
      const rect = canvas.getBoundingClientRect();
      const freq_hz = Math.round(xToFreq(e.clientX - rect.left, rect.width));
      const gain_db = Math.round(yToDb(e.clientY - rect.top, rect.height) * 10) / 10;
      const nextId = profile.bands.reduce((m, b) => Math.max(m, b.id), 0) + 1;
      const newBand: EqBand = {
        id: nextId,
        enabled: true,
        filter_type: 'peaking',
        freq_hz,
        gain_db,
        q: 1.4,
        slope: 'db12',
      };
      onChangeProfile({ ...profile, bands: [...profile.bands, newBand] });
      onSelectBand(nextId);
      draggingRef.current = nextId;
      canvas.setPointerCapture(e.pointerId);
    }
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    if (draggingRef.current !== null) {
      const rect = canvas.getBoundingClientRect();
      const id = draggingRef.current;
      const freq_hz = Math.round(xToFreq(e.clientX - rect.left, rect.width));
      const gain_db = Math.round(yToDb(e.clientY - rect.top, rect.height) * 10) / 10;
      onChangeProfile({
        ...profile,
        bands: profile.bands.map((b) => (b.id === id ? { ...b, freq_hz, gain_db } : b)),
      });
      return;
    }
    const hit = hitTestBand(e.clientX, e.clientY);
    setHoverBandId(hit ? hit.id : null);
  };

  const handlePointerUp = () => {
    draggingRef.current = null;
  };

  const handleWheel = (e: React.WheelEvent<HTMLCanvasElement>) => {
    const targetId = hoverBandId ?? selectedBandId;
    if (targetId === null) return;
    e.preventDefault();
    const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
    onChangeProfile({
      ...profile,
      bands: profile.bands.map((b) =>
        b.id === targetId
          ? { ...b, q: Math.round(Math.max(0.15, Math.min(24, b.q * factor)) * 100) / 100 }
          : b,
      ),
    });
  };

  return (
    <div
      ref={containerRef}
      className="canvas-frame"
      style={{ height: 245, cursor: hoverBandId ? 'grab' : 'crosshair' }}
      title="คลิกพื้นที่ว่างเพื่อเพิ่มจุด EQ • ลากจุดเพื่อปรับ Hz/dB • หมุนลูกกลิ้งปรับค่า Q • คลิกขวาเปิด/ปิดจุด"
    >
      <canvas
        ref={canvasRef}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onWheel={handleWheel}
        onContextMenu={(e) => e.preventDefault()}
      />
    </div>
  );
};
