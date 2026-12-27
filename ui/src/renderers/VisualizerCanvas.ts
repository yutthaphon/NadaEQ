import type { DecodedVisFrame } from '../types/nada';

export type VisualizerMode = 'rgb_waveform' | 'oscilloscope' | 'split';

export interface VisualizerLabels {
  rgbWaveform: string;
  bass: string;
  mid: string;
  high: string;
  clip: string;
  scope: string;
}

const DEFAULT_LABELS: VisualizerLabels = {
  rgbWaveform: 'RGB MULTIBAND WAVEFORM',
  bass: 'BASS',
  mid: 'MID',
  high: 'HIGH',
  clip: 'CLIP',
  scope: 'PRE / POST SCOPE (ZERO-X)',
};

const SCROLL_COLS = 360;
const RING_CAP = 512;
const RING_MASK = RING_CAP - 1;
const FRAME_WF_COLS = 64;
const COLS_PER_SEC = 120.0; // Matches 400 samples/col @ 48 kHz in Rust RealtimeAnalyzer

// Precomputed 8x8x8 quantized RGBA color table — eliminates 360 template-string allocations per frame!
const RGB_PALETTE: string[] = (() => {
  const lut = new Array<string>(512);
  for (let r = 0; r < 8; r++) {
    for (let g = 0; g < 8; g++) {
      for (let b = 0; b < 8; b++) {
        lut[(r << 6) | (g << 3) | b] =
          `rgba(${Math.round((r * 255) / 7)},${Math.round((g * 255) / 7)},${Math.round((b * 255) / 7)},0.88)`;
      }
    }
  }
  return lut;
})();

/**
 * Imperative high-FPS (60–240 Hz) hardware-accelerated Canvas renderer for:
 *  1. Sub-Pixel Sequence-Synced RGB Multiband Scrolling Waveform (Bass=Amber, Mid=Emerald, Treble=Cyan)
 *  2. Zero-Crossing Triggered Pre-EQ vs Post-EQ Oscilloscope
 * Runs completely outside React state reconciliation with monotonic `wfSeq` delta tracking so
 * 60Hz, 120Hz, 144Hz, and 165Hz displays glide with zero duplicate columns and zero judder.
 */
export class StudioVisualizerRenderer {
  private canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;
  private mode: VisualizerMode = 'split';
  private dpr = 1;
  private logicalW = 0;
  private logicalH = 0;

  // Power-of-two ring buffer of scrolling columns: [low, mid, high, peak]
  private history = new Float32Array(RING_CAP * 4);
  private lastWfSeq: number | null = null;
  private writtenCols = 0;
  private smoothHead = 0;
  private lastRenderMs = performance.now();

  private colors = {
    bg: '#080a0d',
    grid: '#18202c',
    axis: '#2a3547',
    bass: '#f59e0b',
    mid: '#10b981',
    treble: '#38bdf8',
    accent: '#38bdf8',
    preTrace: 'rgba(154, 167, 184, 0.38)',
    clip: '#ef4444',
    text: '#8b9bb0',
  };

  private labels: VisualizerLabels = { ...DEFAULT_LABELS };

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    const ctx = canvas.getContext('2d', { alpha: false });
    if (!ctx) {
      throw new Error('2D Canvas context unavailable');
    }
    this.ctx = ctx;
    this.readCssTokens();
  }

  public readCssTokens(): void {
    const cs = getComputedStyle(document.documentElement);
    const get = (name: string, fallback: string) => cs.getPropertyValue(name).trim() || fallback;
    this.colors.bg = get('--bg-inset', this.colors.bg);
    this.colors.grid = get('--border-hairline', this.colors.grid);
    this.colors.axis = get('--border-subtle', this.colors.axis);
    this.colors.bass = get('--sig-bass', this.colors.bass);
    this.colors.mid = get('--sig-mid', this.colors.mid);
    this.colors.treble = get('--sig-treble', this.colors.treble);
    this.colors.accent = get('--sig-accent', this.colors.accent);
    this.colors.clip = get('--sig-clip', this.colors.clip);
    this.colors.text = get('--text-muted', this.colors.text);
  }

  public setMode(mode: VisualizerMode): void {
    this.mode = mode;
  }

  public setLabels(labels: VisualizerLabels): void {
    this.labels = labels;
  }

  public resize(width: number, height: number): void {
    const dpr = Math.min(window.devicePixelRatio || 1, 2.0);
    this.dpr = dpr;
    this.logicalW = width;
    this.logicalH = height;
    const pw = Math.max(1, Math.round(width * dpr));
    const ph = Math.max(1, Math.round(height * dpr));
    if (this.canvas.width !== pw || this.canvas.height !== ph) {
      this.canvas.width = pw;
      this.canvas.height = ph;
    }
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  public render(frame: DecodedVisFrame | null): void {
    const w = this.logicalW || this.canvas.width / this.dpr;
    const h = this.logicalH || this.canvas.height / this.dpr;
    if (w < 8 || h < 8) return;

    const nowMs = performance.now();
    const dtSec = Math.min(0.05, Math.max(0.001, (nowMs - this.lastRenderMs) * 0.001));
    this.lastRenderMs = nowMs;

    // 1. Ingest EXACT delta of newly produced waveform columns via monotonic `wfSeq` (zero duplicates!)
    if (frame && frame.rgbColumns.length >= FRAME_WF_COLS * 4) {
      if (this.lastWfSeq === null) {
        for (let k = 0; k < FRAME_WF_COLS; k++) {
          const dst = (this.writtenCols & RING_MASK) * 4;
          const src = k * 4;
          this.history[dst] = frame.rgbColumns[src];
          this.history[dst + 1] = frame.rgbColumns[src + 1];
          this.history[dst + 2] = frame.rgbColumns[src + 2];
          this.history[dst + 3] = frame.rgbColumns[src + 3];
          this.writtenCols++;
        }
        this.smoothHead = Math.max(0, this.writtenCols - 1.5);
        this.lastWfSeq = frame.wfSeq;
      } else {
        const delta = (frame.wfSeq - this.lastWfSeq) >>> 0;
        if (delta > 0 && delta < 100_000) {
          const take = Math.min(delta, FRAME_WF_COLS);
          const startK = FRAME_WF_COLS - take;
          for (let k = startK; k < FRAME_WF_COLS; k++) {
            const dst = (this.writtenCols & RING_MASK) * 4;
            const src = k * 4;
            this.history[dst] = frame.rgbColumns[src];
            this.history[dst + 1] = frame.rgbColumns[src + 1];
            this.history[dst + 2] = frame.rgbColumns[src + 2];
            this.history[dst + 3] = frame.rgbColumns[src + 3];
            this.writtenCols++;
          }
          this.lastWfSeq = frame.wfSeq;
        }
      }
    }

    // 2. Smooth sub-pixel phase-locked scroll progression across any display refresh rate (60–240Hz)
    if (this.writtenCols > 0) {
      const targetHead = Math.max(0, this.writtenCols - 1.5);
      const err = targetHead - this.smoothHead;
      if (Math.abs(err) > 16) {
        this.smoothHead = targetHead;
      } else if (err > -0.5) {
        const step = Math.max(0, dtSec * COLS_PER_SEC + err * Math.min(1, dtSec * 10.0));
        this.smoothHead = Math.min(this.writtenCols, this.smoothHead + step);
      }
    }

    const ctx = this.ctx;
    ctx.fillStyle = this.colors.bg;
    ctx.fillRect(0, 0, w, h);

    if (this.mode === 'rgb_waveform') {
      this.drawRgbWaveform(ctx, 0, 0, w, h, frame);
    } else if (this.mode === 'oscilloscope') {
      this.drawOscilloscope(ctx, 0, 0, w, h, frame);
    } else {
      const splitX = Math.floor(w * 0.62);
      this.drawRgbWaveform(ctx, 0, 0, splitX - 1, h, frame);
      ctx.fillStyle = this.colors.axis;
      ctx.fillRect(splitX - 1, 0, 1, h);
      this.drawOscilloscope(ctx, splitX, 0, w - splitX, h, frame);
    }
  }

  private drawRgbWaveform(
    ctx: CanvasRenderingContext2D,
    x: number,
    y: number,
    w: number,
    h: number,
    frame: DecodedVisFrame | null,
  ): void {
    const midY = y + h * 0.5;
    const maxAmp = h * 0.44;

    // Subtle horizontal dB guide lines
    ctx.strokeStyle = this.colors.grid;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(x, midY);
    ctx.lineTo(x + w, midY);
    ctx.moveTo(x, midY - maxAmp * 0.5);
    ctx.lineTo(x + w, midY - maxAmp * 0.5);
    ctx.moveTo(x, midY + maxAmp * 0.5);
    ctx.lineTo(x + w, midY + maxAmp * 0.5);
    ctx.stroke();

    const colW = w / SCROLL_COLS;
    const bw = Math.max(1.15, colW - 0.3);
    const headFloor = Math.floor(this.smoothHead);
    const frac = this.smoothHead - headFloor;
    const maxX = x + w;

    for (let i = 0; i <= SCROLL_COLS; i++) {
      const colSeq = headFloor - SCROLL_COLS + i;
      if (colSeq < 0) continue;

      const base = (colSeq & RING_MASK) * 4;
      const low = this.history[base];
      const mid = this.history[base + 1];
      const high = this.history[base + 2];
      const peak = this.history[base + 3];

      if (peak < 0.002 && low + mid + high < 0.002) continue;

      // Exact sub-pixel leftward scroll position (math bounds avoid expensive ctx.save/clip!)
      const cx = x + (i - frac) * colW;
      if (cx < x || cx + bw > maxX) continue;

      // Compute dominant RGB color mix from multiband energies (Bass=Amber, Mid=Emerald, Treble=Cyan)
      const total = low + mid + high + 1e-5;
      const rMix = (low * 245 + mid * 16 + high * 56) / total;
      const gMix = (low * 158 + mid * 185 + high * 189) / total;
      const bMix = (low * 11 + mid * 129 + high * 248) / total;

      const peakH = Math.min(1, peak) * maxAmp;
      const lutIdx =
        (((rMix > 255 ? 255 : rMix | 0) >> 5) << 6) |
        (((gMix > 255 ? 255 : gMix | 0) >> 5) << 3) |
        ((bMix > 255 ? 255 : bMix | 0) >> 5);
      ctx.fillStyle = RGB_PALETTE[lutIdx];
      ctx.fillRect(cx, midY - peakH, bw, Math.max(1.5, peakH * 2));

      // Bright inner core highlighting treble/mid transients
      const coreH = Math.min(peakH, (mid * 0.7 + high * 1.1) * maxAmp);
      if (coreH > 1) {
        ctx.fillStyle = 'rgba(238,246,255,0.32)';
        ctx.fillRect(cx, midY - coreH * 0.5, bw, coreH);
      }
    }

    // Dynamic legend layout so localized labels (e.g. Thai) never overlap
    ctx.font = '10px "Cascadia Mono", Consolas, monospace';
    let lx = x + 8;
    const ly = y + 14;
    ctx.fillStyle = this.colors.text;
    ctx.fillText(this.labels.rgbWaveform, lx, ly);
    lx += ctx.measureText(this.labels.rgbWaveform).width + 12;

    ctx.fillStyle = this.colors.bass;
    ctx.fillText(this.labels.bass, lx, ly);
    lx += ctx.measureText(this.labels.bass).width + 10;

    ctx.fillStyle = this.colors.mid;
    ctx.fillText(this.labels.mid, lx, ly);
    lx += ctx.measureText(this.labels.mid).width + 10;

    ctx.fillStyle = this.colors.treble;
    ctx.fillText(this.labels.high, lx, ly);

    if (frame?.clipping) {
      const clipW = ctx.measureText(this.labels.clip).width;
      ctx.fillStyle = this.colors.clip;
      ctx.fillText(this.labels.clip, x + w - clipW - 8, ly);
    }
  }

  private drawOscilloscope(
    ctx: CanvasRenderingContext2D,
    x: number,
    y: number,
    w: number,
    h: number,
    frame: DecodedVisFrame | null,
  ): void {
    const midY = y + h * 0.5;
    const scaleY = h * 0.42;

    // Reticle grid
    ctx.strokeStyle = this.colors.grid;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(x, midY);
    ctx.lineTo(x + w, midY);
    ctx.moveTo(x + w * 0.5, y);
    ctx.lineTo(x + w * 0.5, y + h);
    ctx.stroke();

    if (frame && frame.scopePost.length > 1) {
      const n = frame.scopePost.length;
      const stepX = w / (n - 1);

      // Pre-EQ reference trace (dimmed)
      ctx.strokeStyle = this.colors.preTrace;
      ctx.lineWidth = 1.25;
      ctx.beginPath();
      for (let i = 0; i < n; i++) {
        const px = x + i * stepX;
        const py = midY - Math.max(-1, Math.min(1, frame.scopePre[i])) * scaleY;
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }
      ctx.stroke();

      // Post-EQ primary trace (crisp luminous cyan)
      ctx.strokeStyle = frame.clipping ? this.colors.clip : this.colors.accent;
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      for (let i = 0; i < n; i++) {
        const px = x + i * stepX;
        const py = midY - Math.max(-1, Math.min(1, frame.scopePost[i])) * scaleY;
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }
      ctx.stroke();
    }

    ctx.font = '10px "Cascadia Mono", Consolas, monospace';
    ctx.fillStyle = this.colors.text;
    ctx.fillText(this.labels.scope, x + 8, y + 14);
  }
}
