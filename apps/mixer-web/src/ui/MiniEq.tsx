import { useMemo } from 'react';
import { responseDb } from '../lib/eq';
import type { EqConfig } from '../lib/types';

const W = 60;
const H = 20;

/** Curva do EQ em miniatura: mostra de relance onde o EQ está mexendo. */
export function MiniEq({ eq, sampleRate = 48000, color }: { eq: EqConfig; sampleRate?: number; color: string }) {
  const pts = useMemo(() => {
    const out: string[] = [];
    for (let i = 0; i <= 40; i++) {
      const f = 20 * Math.pow(1000, i / 40);
      const db = Math.max(-15, Math.min(15, responseDb(eq, f, sampleRate)));
      out.push(`${((i / 40) * W).toFixed(1)},${(H / 2 - (db / 15) * (H / 2 - 1.5)).toFixed(1)}`);
    }
    return out.join(' ');
  }, [eq, sampleRate]);
  const flat = eq.enabled && !eq.high_pass_enabled && eq.bands.every((b) => !b.enabled || b.gain_db === 0);
  return (
    <svg viewBox={`0 0 ${W} ${H}`} className="h-5 w-full rounded-[5px] bg-deep" role="img" aria-label={eq.enabled ? (flat ? 'EQ sem alteração' : 'Curva do EQ') : 'EQ desligado'}>
      <line x1={0} x2={W} y1={H / 2} y2={H / 2} style={{ stroke: 'var(--color-line)' }} />
      <polyline points={pts} fill="none" strokeWidth="1.5" opacity={eq.enabled ? 1 : 0.3} style={{ stroke: eq.enabled && !flat ? color : 'var(--color-muted)' }} />
    </svg>
  );
}
