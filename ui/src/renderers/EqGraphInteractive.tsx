import React, { useEffect, useRef, useState } from 'react';
import { evalEqResponse, isTauriRuntime } from '../ipc/bridge';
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
  disabled?: boolean;
}

const MIN_FREQ = 20;
const MAX_FREQ = 20000;
const MIN_DB = -24;
const MAX_DB = 24;
const GRID_FREQS = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];
const GRID_DBS = [-18, -12, -6, 0, 6, 12, 18];

// Precomputed 192-point log-spaced frequency grid matching Rust `eval_eq_response`
const CURVE_POINTS = 192;
const LOG_GRID_FREQS: number[] = Array.from({ length: CURVE_POINTS }, (_, i) => {
  const t = i / (CURVE_POINTS - 1);
  return MIN_FREQ * Math.pow(MAX_FREQ / MIN_FREQ, t);
});

function freqToX(freq: number, w: number): number {
  const t =
    Math.log10(Math.max(MIN_FREQ, Math.min(MAX_FREQ, freq)) / MIN_FREQ) /
    Math.log10(MAX_FREQ / MIN_FREQ);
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

/** Fast client-side SVF magnitude approximation used while dragging or before Rust response arrives */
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

function sampleBackendCurve(curve: number[], tNorm: number): number {
  const pos = Math.max(0, Math.min(1, tNorm)) * (curve.length - 1);
  const idx = Math.floor(pos);
  const frac = pos - idx;
  const a = curve[idx] ?? 0;
  const b = curve[Math.min(curve.length - 1, idx + 1)] ?? a;
  return a + (b - a) * frac;
}

export const EqGraphInteractive: React.FC<Props> = ({
  profile,
  selectedBandId,
  onSelectBand,
  onChangeProfile,
  frameRef,
  autoEqEnabled,
  disabled = false,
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
  const backendCurveRef = useRef<number[] | null>(null);
  const curveReqSeqRef = useRef(0);
  const dirtyRef = useRef(true);

  useEffect(() => {
    dirtyRef.current = true;
  }, [profile, selectedBandId, hoverBandId, autoEqEnabled]);

  // Query exact Rust transfer function (includes Preamp, Auto-Gain Trim, Solo Band, and exact SVF slopes)
  useEffect(() => {
    if (!isTauriRuntime()) {
      backendCurveRef.current = null;
      return;
    }
    const seq = ++curveReqSeqRef.current;
    const delayMs = draggingRef.current !== null ? 45 : 16;
    const timer = window.setTimeout(() => {
      evalEqResponse(profile, LOG_GRID_FREQS)
        .then((curve) => {
          if (curveReqSeqRef.current === seq && curve.length === CURVE_POINTS) {
            backendCurveRef.current = curve;
            dirtyRef.current = true;
          }
        })
        .catch(() => {});
    }, delayMs);
    return () => {
      window.clearTimeout(timer);
    };
  }, [profile]);

  useEffect(() => {
    const container = containerRef.current;
    const canvas = canvasRef.current;
    if (!container || !canvas) return;
    const ctx = canvas.getContext('2d', { alpha: false });
    if (!ctx) return;

    // Cache CSS tokens ONCE on mount
    const cs = getComputedStyle(document.documentElement);
    const tok = (k: string, fb: string) => cs.getPropertyValue(k).trim() || fb;
    const colors = {
      bgInset: tok('--bg-inset', '#080a0d'),
      bgElevated: tok('--bg-elevated', '#171c25'),
      bgPanel: tok('--bg-panel', '#11151c'),
      borderHairline: tok('--border-hairline', '#1f2632'),
      borderActive: tok('--border-active', '#3c4d66'),
      textMuted: tok('--text-muted', '#8b9bb0'),
      textPrimary: tok('--text-primary', '#eef2f7'),
      textInverse: tok('--text-inverse', '#090c10'),
      sigAutoeq: tok('--sig-autoeq', '#22d3ee'),
      sigAccent: tok('--sig-accent', '#38bdf8'),
      sigWarn: tok('--sig-warn', '#f59e0b'),
    };

    let logicalW = 0;
    let logicalH = 0;
    const syncSize = () => {
      const rect = canvas.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 2.0);
      logicalW = rect.width;
      logicalH = rect.height;
      const pw = Math.max(1, Math.round(rect.width * dpr));
      const ph = Math.max(1, Math.round(rect.height * dpr));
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

    let dprMql: MediaQueryList | null = null;
    const bindDpr = () => {
      dprMql?.removeEventListener('change', onDprChange);
      dprMql = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
      dprMql.addEventListener('change', onDprChange);
    };
    const onDprChange = () => {
      syncSize();
      bindDpr();
    };
    bindDpr();

    const motionMql = window.matchMedia('(prefers-reduced-motion: reduce)');
    let reducedMotion = motionMql.matches;
    const onMotionChange = (e: MediaQueryListEvent) => {
      reducedMotion = e.matches;
    };
    motionMql.addEventListener('change', onMotionChange);

    let rafId = 0;
    let lastDrawnSeq = -1;
    let lastDrawMs = 0;
    const draw = () => {
      const nowMs = performance.now();
      const frame = frameRef.current;
      const hasFreshSpectrum =
        frame !== null && frame.wfSeq !== lastDrawnSeq && frame.spectrumPostDb.length > 0;
      const spectrumDue = reducedMotion ? nowMs - lastDrawMs >= 100 : true;
      if (
        document.visibilityState === 'visible' &&
        (dirtyRef.current || (hasFreshSpectrum && spectrumDue))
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

          // 4. Composite Parametric EQ Response Curve + Area Fill (exact Rust transfer response when ready)
          const samples = Math.max(64, Math.floor(w / 2));
          const zeroY = dbToY(0, h);
          const backendCurve = draggingRef.current === null ? backendCurveRef.current : null;
          const evalCurveDb = (tNorm: number, f: number): number => {
            if (prof.bypassed) return 0;
            if (backendCurve && backendCurve.length === CURVE_POINTS) {
              return sampleBackendCurve(backendCurve, tNorm);
            }
            let totalDb = prof.preamp_db;
            for (const b of prof.bands) {
              if (prof.solo_band_id !== null && b.id !== prof.solo_band_id) continue;
              totalDb += bandMagnitudeDb(b, f);
            }
            return totalDb;
          };

          ctx.beginPath();
          ctx.moveTo(0, zeroY);
          for (let i = 0; i <= samples; i++) {
            const tNorm = i / samples;
            const px = tNorm * w;
            const f = xToFreq(px, w);
            ctx.lineTo(px, dbToY(evalCurveDb(tNorm, f), h));
          }
          ctx.lineTo(w, zeroY);
          ctx.closePath();
          ctx.fillStyle = prof.bypassed ? 'rgba(139,155,176,0.08)' : 'rgba(56, 189, 248, 0.14)';
          ctx.fill();

          ctx.strokeStyle = prof.bypassed ? colors.textMuted : colors.sigAccent;
          ctx.lineWidth = 2.2;
          ctx.beginPath();
          for (let i = 0; i <= samples; i++) {
            const tNorm = i / samples;
            const px = tNorm * w;
            const f = xToFreq(px, w);
            const py = dbToY(evalCurveDb(tNorm, f), h);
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
      dprMql?.removeEventListener('change', onDprChange);
      motionMql.removeEventListener('change', onMotionChange);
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

  const releaseDrag = (e?: React.PointerEvent<HTMLCanvasElement>) => {
    if (draggingRef.current !== null) {
      if (e && canvasRef.current?.hasPointerCapture(e.pointerId)) {
        try {
          canvasRef.current.releasePointerCapture(e.pointerId);
        } catch {}
      }
      draggingRef.current = null;
      dirtyRef.current = true;
    }
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (disabled) return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    canvas.focus();
    const hit = hitTestBand(e.clientX, e.clientY);
    if (hit) {
      if (e.button === 2) {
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
    if (disabled) return;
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

  const handleWheel = (e: React.WheelEvent<HTMLCanvasElement>) => {
    if (disabled) return;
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

  const handleKeyDown = (e: React.KeyboardEvent<HTMLCanvasElement>) => {
    if (disabled || profile.bands.length === 0) return;
    const bands = profile.bands;
    const curIdx = bands.findIndex((b) => b.id === selectedBandId);
    const activeBand = curIdx >= 0 ? bands[curIdx] : bands[0];

    if (e.key === '[' || e.key === ']') {
      e.preventDefault();
      const idx = curIdx >= 0 ? curIdx : 0;
      const nextIdx = (idx + (e.key === ']' ? 1 : -1) + bands.length) % bands.length;
      onSelectBand(bands[nextIdx].id);
      return;
    }
    if (!activeBand) return;

    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      const ratio = e.shiftKey ? 1.01 : 1.05;
      const mult = e.key === 'ArrowRight' ? ratio : 1 / ratio;
      const nextFreq = Math.round(Math.max(MIN_FREQ, Math.min(MAX_FREQ, activeBand.freq_hz * mult)));
      onChangeProfile({
        ...profile,
        bands: bands.map((b) => (b.id === activeBand.id ? { ...b, freq_hz: nextFreq } : b)),
      });
    } else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      const step = e.shiftKey ? 0.1 : 0.5;
      const delta = e.key === 'ArrowUp' ? step : -step;
      const nextGain =
        Math.round(Math.max(MIN_DB, Math.min(MAX_DB, activeBand.gain_db + delta)) * 10) / 10;
      onChangeProfile({
        ...profile,
        bands: bands.map((b) => (b.id === activeBand.id ? { ...b, gain_db: nextGain } : b)),
      });
    } else if (e.key === '+' || e.key === '=' || e.key === '-' || e.key === '_') {
      e.preventDefault();
      const factor = e.key === '+' || e.key === '=' ? 1.12 : 1 / 1.12;
      const nextQ = Math.round(Math.max(0.15, Math.min(24, activeBand.q * factor)) * 100) / 100;
      onChangeProfile({
        ...profile,
        bands: bands.map((b) => (b.id === activeBand.id ? { ...b, q: nextQ } : b)),
      });
    } else if (e.key === ' ') {
      e.preventDefault();
      onChangeProfile({
        ...profile,
        bands: bands.map((b) => (b.id === activeBand.id ? { ...b, enabled: !b.enabled } : b)),
      });
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      const remaining = bands.filter((b) => b.id !== activeBand.id);
      onChangeProfile({
        ...profile,
        solo_band_id: profile.solo_band_id === activeBand.id ? null : profile.solo_band_id,
        bands: remaining,
      });
      onSelectBand(remaining[0]?.id ?? null);
    }
  };

  return (
    <div
      ref={containerRef}
      className="canvas-frame"
      style={{
        height: 245,
        cursor: disabled ? 'not-allowed' : hoverBandId ? 'grab' : 'crosshair',
        opacity: disabled ? 0.55 : 1,
      }}
      title="คลิกพื้นที่ว่างเพื่อเพิ่มจุด EQ • ลากจุดหรือใช้ปุ่มลูกศรเพื่อปรับ Hz/dB • หมุนลูกกลิ้งหรือกด +/- ปรับ Q • [ / ] สลับจุด • Space เปิด/ปิด • Delete ลบ"
    >
      <canvas
        ref={canvasRef}
        tabIndex={disabled ? -1 : 0}
        role="application"
        aria-label="Interactive Parametric EQ Graph (Arrow keys adjust frequency and gain, +/- adjusts Q, [ and ] switch bands, Space toggles band, Delete removes band)"
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={releaseDrag}
        onPointerCancel={releaseDrag}
        onLostPointerCapture={() => {
          draggingRef.current = null;
          dirtyRef.current = true;
        }}
        onWheel={handleWheel}
        onKeyDown={handleKeyDown}
        onContextMenu={(e) => e.preventDefault()}
      />
    </div>
  );
};
