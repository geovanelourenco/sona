import { CaretLeft, CaretRight } from '@phosphor-icons/react';
import { useEffect, useRef } from 'react';
import { meterData, onFrame } from '../lib/meters';
import { useMixer } from '../lib/store';
import { BusStrip } from './BusStrip';
import { cx } from './kit';

export const OUT_DRAWER_KEY = 'sona.outDrawer';
export const readOutDrawer = () => {
  try {
    return localStorage.getItem(OUT_DRAWER_KEY) === '1';
  } catch {
    return false;
  }
};
export const saveOutDrawer = (v: boolean) => {
  try {
    localStorage.setItem(OUT_DRAWER_KEY, v ? '1' : '0');
  } catch {
    /* sem armazenamento: vale até recarregar */
  }
};

/** Medidores finos dos buses para a faixa recolhida. Vermelho só no clip. */
function PeekMeters({ count }: { count: number }) {
  const bars = useRef<(HTMLElement | null)[]>([]);
  useEffect(
    () =>
      onFrame(() => {
        for (let i = 0; i < count; i++) {
          const el = bars.current[i];
          if (!el) continue;
          const [l, r] = meterData.bus[i] ?? [0, 0];
          const v = Math.min(1, Math.max(l, r, 0));
          el.style.height = `${(v * 100).toFixed(0)}%`;
          el.dataset.clip = v >= 0.97 ? '1' : '0';
        }
      }),
    [count],
  );
  return (
    <div className="flex h-24 w-[22px] items-end gap-[3px]" aria-hidden="true">
      {Array.from({ length: count }, (_, i) => (
        <i key={i} ref={(el) => void (bars.current[i] = el)} className="w-[3px] flex-1 rounded-[1px] bg-gradient-to-t from-ok to-warn data-[clip='1']:from-live data-[clip='1']:to-live" style={{ height: 0 }} />
      ))}
    </div>
  );
}

/** Saídas da mesa numa gaveta à direita: aberta mostra os buses; fechada, só "no ar" e medidores. */
export function OutputsDrawer({ layer, setLayer, open, onToggle: toggle }: { layer: number | null; setLayer: (l: number | null) => void; open: boolean; onToggle: (v: boolean) => void }) {
  const st = useMixer((s) => s.state)!;
  const buses = st.mixer.buses;
  const live = buses.some((b) => b.kind === 'broadcast' && b.enabled && !b.mute && b.outputs.length > 0);

  if (!open) {
    return (
      <button
        type="button"
        onClick={() => toggle(true)}
        aria-expanded={false}
        aria-label={`Abrir saídas${live ? ' (no ar)' : ''}`}
        title="Abrir saídas"
        className="flex min-h-0 w-11 shrink-0 flex-col items-center gap-2 rounded-xl border border-line/60 bg-panel/80 py-2.5 transition hover:border-line-hi"
      >
        <CaretLeft size={12} weight="bold" className="text-muted" />
        <span className={cx('h-2 w-2 rounded-full', live ? 'bg-live shadow-[0_0_8px_#ef4444]' : 'bg-line-hi')} />
        <PeekMeters count={Math.min(buses.length, 4)} />
        <span className="mt-auto font-mono text-[8.5px] font-bold tracking-[0.12em] text-muted [writing-mode:vertical-rl]">{live ? 'NO AR' : 'SAÍDAS'}</span>
      </button>
    );
  }
  return (
    <div className="flex min-h-0 shrink-0 gap-1.5 border-l border-line/70 pl-3" role="region" aria-label="Saídas">
      <div className="flex min-h-0 flex-col gap-1.5">
        <button type="button" onClick={() => toggle(false)} aria-expanded={true} className="inline-flex h-6 items-center gap-1 self-start rounded-md px-1.5 text-[10.5px] font-bold uppercase tracking-[0.08em] text-muted hover:bg-panel-2 hover:text-text">
          Saídas <CaretRight size={11} weight="bold" />
        </button>
        <div className="flex min-h-0 flex-1 gap-1.5">
          {buses.map((b, i) => (
            <BusStrip key={i} index={i} bus={b} active={layer === i} onLayer={() => setLayer(layer === i ? null : i)} />
          ))}
        </div>
      </div>
    </div>
  );
}
