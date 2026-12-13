import { useEffect, useRef } from 'react';
import { meterData, onFrame } from '../lib/meters';
import { responseDb } from '../lib/eq';
import { fmtFreq } from '../lib/level';
import type { EqConfig } from '../lib/types';

const W = 520;
const H = 180;
const FMIN = 20;
const FMAX = 20000;
const DB = 18;
const x = (f: number) => (Math.log(f / FMIN) / Math.log(FMAX / FMIN)) * W;
const fx = (px: number) => FMIN * Math.pow(FMAX / FMIN, Math.min(1, Math.max(0, px / W)));
const y = (db: number) => H / 2 - (db / DB) * (H / 2 - 8);
const dy = (py: number) => ((H / 2 - py) / (H / 2 - 8)) * DB;

// Espectro: 32 faixas de terço de oitava de 25 Hz a 16 kHz (espelho de sona-core/src/spectrum.rs).
const SPEC_BANDS = 32;
const specFreq = (i: number) => 25 * Math.pow(16000 / 25, i / (SPEC_BANDS - 1));
const SPEC_TOP = -12; // dB no topo do desenho
const SPEC_FLOOR = -84; // dB no pé
const specY = (db: number) => H - Math.max(0, Math.min(1, (db - SPEC_FLOOR) / (SPEC_TOP - SPEC_FLOOR))) * (H - 14);

function specPath(levels: number[]): string {
  const pts = levels.map((db, i) => `${x(specFreq(i)).toFixed(1)},${specY(db).toFixed(1)}`);
  return `M${x(specFreq(0)).toFixed(1)},${H} L${pts.join(' L')} L${x(specFreq(SPEC_BANDS - 1)).toFixed(1)},${H} Z`;
}

/** Espectro ao vivo do canal `index` atrás da curva: cinza = entrada, cor = depois do EQ. */
function Spectrum({ index, color }: { index: number; color: string }) {
  const pre = useRef<SVGPathElement>(null);
  const post = useRef<SVGPathElement>(null);
  useEffect(() => {
    const a = new Array<number>(SPEC_BANDS).fill(-100);
    const b = new Array<number>(SPEC_BANDS).fill(-100);
    return onFrame(() => {
      const sp = meterData.spec;
      const fresh = sp && sp.ch === index;
      for (let i = 0; i < SPEC_BANDS; i++) {
        // Sobe na hora, desce devagar: leitura estável.
        const tp = fresh ? sp.pre[i] ?? -100 : -100;
        const tq = fresh ? sp.post[i] ?? -100 : -100;
        a[i] = tp > a[i] ? tp : Math.max(tp, a[i] - 1.2);
        b[i] = tq > b[i] ? tq : Math.max(tq, b[i] - 1.2);
      }
      pre.current?.setAttribute('d', specPath(a));
      post.current?.setAttribute('d', specPath(b));
    });
  }, [index]);
  return (
    <g pointerEvents="none" aria-hidden>
      <path ref={pre} fill="var(--color-muted)" opacity="0.28" />
      <path ref={post} fill={color} opacity="0.22" />
    </g>
  );
}

/** Curva do EQ com pontos arrastáveis (x = frequência, y = ganho, roda = Q). Com `spectrum`, mostra o espectro ao vivo. */
export function EqCurve({ eq, sampleRate, disabled, onBand, spectrum }: { eq: EqConfig; sampleRate: number; disabled?: boolean; onBand: (i: number, change: Partial<EqConfig['bands'][0]>) => void; spectrum?: { index: number; color: string } }) {
  const svg = useRef<SVGSVGElement>(null);
  const dragging = useRef<number | null>(null);
  const pts: string[] = [];
  for (let i = 0; i <= 200; i++) {
    const f = FMIN * Math.pow(FMAX / FMIN, i / 200);
    pts.push(`${x(f).toFixed(1)},${y(Math.max(-DB - 6, Math.min(DB + 6, responseDb(eq, f, sampleRate)))).toFixed(1)}`);
  }
  const toLocal = (e: React.PointerEvent) => {
    const r = svg.current!.getBoundingClientRect();
    return [((e.clientX - r.left) / r.width) * W, ((e.clientY - r.top) / r.height) * H];
  };
  const colors = ['var(--color-cyan)', 'var(--color-accent-light)', 'var(--color-accent-text)', 'var(--color-cyan)'];
  return (
    <svg
      ref={svg}
      viewBox={`0 0 ${W} ${H}`}
      className="h-auto w-full touch-none rounded-[10px] bg-deep"
      role="img"
      aria-label="Curva de resposta do equalizador"
      onPointerMove={(e) => {
        if (dragging.current === null) return;
        const [px, py] = toLocal(e);
        onBand(dragging.current, { freq_hz: Math.round(fx(px)), gain_db: Math.round(Math.max(-DB, Math.min(DB, dy(py))) * 10) / 10 });
      }}
      onPointerUp={() => (dragging.current = null)}
    >
      {spectrum && <Spectrum index={spectrum.index} color={spectrum.color} />}
      {[100, 1000, 10000].map((f) => (
        <g key={f}>
          <line x1={x(f)} x2={x(f)} y1={0} y2={H} style={{ stroke: 'var(--color-surface)' }} />
          <text x={x(f) + 3} y={H - 4} style={{ fill: 'var(--color-muted)' }} fontSize="9" fontFamily="JetBrains Mono">
            {fmtFreq(f)}
          </text>
        </g>
      ))}
      {[-12, -6, 6, 12].map((d) => (
        <line key={d} x1={0} x2={W} y1={y(d)} y2={y(d)} style={{ stroke: 'var(--color-panel-2)' }} />
      ))}
      <line x1={0} x2={W} y1={y(0)} y2={y(0)} style={{ stroke: 'var(--color-line)' }} />
      <polyline points={pts.join(' ')} fill="none" stroke="url(#sn-eq)" strokeWidth="2.2" opacity={eq.enabled ? 1 : 0.35} />
      <defs>
        <linearGradient id="sn-eq" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2={W} y2="0">
          <stop offset="0" style={{ stopColor: 'var(--color-accent)' }} />
          <stop offset="1" style={{ stopColor: 'var(--color-cyan)' }} />
        </linearGradient>
      </defs>
      {eq.bands.map((b, i) => (
        <g
          key={i}
          style={{ cursor: disabled ? 'default' : 'grab' }}
          opacity={b.enabled ? 1 : 0.35}
          onPointerDown={(e) => {
            if (disabled) return;
            (e.currentTarget.ownerSVGElement as SVGSVGElement).setPointerCapture(e.pointerId);
            dragging.current = i;
          }}
          onWheel={(e) => !disabled && onBand(i, { q: Math.round(Math.max(0.1, Math.min(10, b.q * (e.deltaY < 0 ? 1.1 : 0.9))) * 100) / 100 })}
        >
          <circle cx={x(b.freq_hz)} cy={y(b.gain_db)} r={11} fill="transparent" />
          <circle cx={x(b.freq_hz)} cy={y(b.gain_db)} r={6.5} style={{ fill: 'var(--color-bg)', stroke: colors[i] }} strokeWidth="2" />
          <text x={x(b.freq_hz)} y={y(b.gain_db) + 3} textAnchor="middle" style={{ fill: colors[i] }} fontSize="8" fontFamily="JetBrains Mono" pointerEvents="none">
            {i + 1}
          </text>
        </g>
      ))}
    </svg>
  );
}
