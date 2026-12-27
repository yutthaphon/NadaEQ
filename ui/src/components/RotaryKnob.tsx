import React, { useRef } from 'react';
import { useI18n } from '../i18n';

interface RotaryKnobProps {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  defaultValue?: number;
  disabled?: boolean;
  size?: number;
  accentVar?: string;
  formatValue?: (val: number) => string;
  onChange: (val: number) => void;
}

const START_ANGLE = -135;
const END_ANGLE = 135;
const SWEEP_DEG = END_ANGLE - START_ANGLE;

function polarToCartesian(cx: number, cy: number, r: number, angleDeg: number) {
  const rad = ((angleDeg - 90) * Math.PI) / 180;
  return {
    x: cx + r * Math.cos(rad),
    y: cy + r * Math.sin(rad),
  };
}

function describeArc(cx: number, cy: number, r: number, startAngle: number, endAngle: number) {
  const start = polarToCartesian(cx, cy, r, endAngle);
  const end = polarToCartesian(cx, cy, r, startAngle);
  const largeArc = endAngle - startAngle <= 180 ? '0' : '1';
  return `M ${start.x.toFixed(2)} ${start.y.toFixed(2)} A ${r.toFixed(2)} ${r.toFixed(2)} 0 ${largeArc} 0 ${end.x.toFixed(2)} ${end.y.toFixed(2)}`;
}

function clampAndStep(val: number, min: number, max: number, step: number): number {
  const clamped = Math.max(min, Math.min(max, val));
  if (step <= 0) return clamped;
  const snapped = Math.round((clamped - min) / step) * step + min;
  return Number(Math.max(min, Math.min(max, snapped)).toFixed(4));
}

export const RotaryKnob: React.FC<RotaryKnobProps> = ({
  label,
  value,
  min,
  max,
  step = 0.01,
  defaultValue,
  disabled = false,
  size = 66,
  accentVar = 'var(--sig-accent)',
  formatValue,
  onChange,
}) => {
  const { t } = useI18n();
  const dragRef = useRef<{ startY: number; startVal: number } | null>(null);

  const safeRange = Math.max(1e-6, max - min);
  const norm = Math.max(0, Math.min(1, (value - min) / safeRange));
  const currentAngle = START_ANGLE + norm * SWEEP_DEG;

  const cx = 50;
  const cy = 50;
  const arcRadius = 40;
  const capRadius = 30;
  const pointerInner = polarToCartesian(cx, cy, 12, currentAngle);
  const pointerOuter = polarToCartesian(cx, cy, 26, currentAngle);

  const trackPath = describeArc(cx, cy, arcRadius, START_ANGLE, END_ANGLE);
  const valuePath =
    norm > 0.005
      ? describeArc(cx, cy, arcRadius, START_ANGLE, Math.max(START_ANGLE + 1.2, currentAngle))
      : '';

  // Subtle calibration ticks around the perimeter
  const ticks = Array.from({ length: 11 }, (_, idx) => {
    const a = START_ANGLE + (idx / 10) * SWEEP_DEG;
    const p1 = polarToCartesian(cx, cy, 45.5, a);
    const p2 = polarToCartesian(cx, cy, 48.5, a);
    return { p1, p2, active: idx / 10 <= norm + 0.001 };
  });

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (disabled) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = { startY: e.clientY, startVal: value };
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragRef.current || disabled) return;
    const dy = dragRef.current.startY - e.clientY;
    const sensitivity = e.shiftKey ? 520 : 150;
    const delta = (dy / sensitivity) * safeRange;
    const next = clampAndStep(dragRef.current.startVal + delta, min, max, step);
    if (next !== value) onChange(next);
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (dragRef.current) {
      try {
        e.currentTarget.releasePointerCapture(e.pointerId);
      } catch {}
      dragRef.current = null;
    }
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (disabled) return;
    e.preventDefault();
    const dir = e.deltaY < 0 ? 1 : -1;
    const wheelDelta = e.shiftKey ? step : Math.max(step, safeRange / 40);
    const next = clampAndStep(value + dir * wheelDelta, min, max, step);
    if (next !== value) onChange(next);
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (disabled) return;
    const bigStep = Math.max(step * 4, safeRange / 20);
    if (e.key === 'ArrowUp' || e.key === 'ArrowRight') {
      e.preventDefault();
      onChange(clampAndStep(value + (e.shiftKey ? step : bigStep), min, max, step));
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') {
      e.preventDefault();
      onChange(clampAndStep(value - (e.shiftKey ? step : bigStep), min, max, step));
    } else if (e.key === 'Home') {
      e.preventDefault();
      onChange(min);
    } else if (e.key === 'End') {
      e.preventDefault();
      onChange(max);
    }
  };

  const handleDoubleClick = () => {
    if (disabled) return;
    const resetVal = defaultValue !== undefined ? defaultValue : min;
    onChange(clampAndStep(resetVal, min, max, step));
  };

  const displayVal = formatValue ? formatValue(value) : `${Math.round(norm * 100)}%`;

  return (
    <div className={`rotary-knob ${disabled ? 'is-disabled' : ''}`}>
      <div
        className="rotary-dial-hit"
        style={{ width: size, height: size }}
        role="slider"
        tabIndex={disabled ? -1 : 0}
        aria-label={label}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuenow={value}
        aria-valuetext={displayVal}
        title={t('fx.knobTooltip', { label, value: displayVal })}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        onLostPointerCapture={() => {
          dragRef.current = null;
        }}
        onWheel={handleWheel}
        onKeyDown={handleKeyDown}
        onDoubleClick={handleDoubleClick}
      >
        <svg viewBox="0 0 100 100" width={size} height={size} aria-hidden="true">
          {/* Outer calibration ticks */}
          {ticks.map((t, i) => (
            <line
              key={i}
              x1={t.p1.x}
              y1={t.p1.y}
              x2={t.p2.x}
              y2={t.p2.y}
              stroke={!disabled && t.active ? accentVar : 'var(--border-subtle)'}
              strokeWidth={i === 0 || i === 5 || i === 10 ? 1.8 : 1.1}
              strokeLinecap="round"
              opacity={!disabled && t.active ? 0.9 : 0.55}
            />
          ))}

          {/* Recessed background arc */}
          <path
            d={trackPath}
            fill="none"
            stroke="var(--bg-inset)"
            strokeWidth="6.5"
            strokeLinecap="round"
          />

          {/* Active glowing LED value arc */}
          {valuePath && (
            <path
              d={valuePath}
              fill="none"
              stroke={disabled ? 'var(--border-subtle)' : accentVar}
              strokeWidth="6.5"
              strokeLinecap="round"
              style={
                disabled
                  ? undefined
                  : { filter: `drop-shadow(0 0 4px ${accentVar})` }
              }
            />
          )}

          {/* Machined hardware knob body */}
          <circle
            cx={cx}
            cy={cy}
            r={capRadius}
            fill="var(--bg-elevated)"
            stroke={disabled ? 'var(--border-hairline)' : 'var(--border-active)'}
            strokeWidth="2"
          />
          <circle
            cx={cx}
            cy={cy}
            r={capRadius - 5}
            fill="var(--bg-panel)"
            stroke="var(--border-hairline)"
            strokeWidth="1"
          />

          {/* Indicator notch */}
          <line
            x1={pointerInner.x}
            y1={pointerInner.y}
            x2={pointerOuter.x}
            y2={pointerOuter.y}
            stroke={disabled ? 'var(--text-muted)' : accentVar}
            strokeWidth="3.2"
            strokeLinecap="round"
          />
        </svg>
      </div>
      <div className="rotary-label">{label}</div>
      <div className="rotary-readout mono">{displayVal}</div>
    </div>
  );
};
