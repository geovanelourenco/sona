import { Eye, EyeSlash, MagnifyingGlass } from '@phosphor-icons/react';
import { useState } from 'react';
import { channelColor } from '../lib/channelColor';
import { setMesaPrefs } from '../lib/mesaPrefs';
import type { ChannelConfig } from '../lib/types';
import { cx } from './kit';

export const LIST_WIDTH = 240;

/** Lista lateral de canais: acha qualquer canal sem rolar a mesa e escolhe quais aparecem nas faixas. */
export function ChannelList({ channels, hidden, selected, multi, onPick }: {
  channels: ChannelConfig[];
  hidden: number[];
  selected: number | null;
  multi: Set<number>;
  onPick: (i: number, e: { ctrl: boolean; shift: boolean }) => void;
}) {
  const [q, setQ] = useState('');
  const norm = (t: string) => t.toLowerCase();
  const rows = channels.map((c, i) => ({ c, i })).filter(({ c, i }) => !q || norm(c.name).includes(norm(q)) || String(i + 1) === q || (c.tags ?? []).some((t) => norm(t).includes(norm(q))));
  const toggle = (i: number) => setMesaPrefs({ hidden: hidden.includes(i) ? hidden.filter((h) => h !== i) : [...hidden, i] });
  const shown = channels.length - hidden.filter((h) => h < channels.length).length;
  return (
    <aside className="flex min-h-0 shrink-0 flex-col border-r border-line/70 bg-deep" style={{ width: LIST_WIDTH }} aria-label="Lista de canais">
      <div className="flex flex-col gap-2 px-2.5 pb-2 pt-3">
        <div className="flex items-center justify-between">
          <h2 className="text-[11px] font-bold uppercase tracking-[0.1em] text-muted">Canais</h2>
          <span className="font-mono text-[10.5px] text-muted">
            {shown}/{channels.length}
          </span>
        </div>
        <label className="relative block">
          <MagnifyingGlass size={13} className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 text-muted" />
          <input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Buscar canal" aria-label="Buscar canal" className="lm-field h-8 w-full pl-7 pr-2 text-[12.5px]" />
        </label>
        <div className="flex gap-1.5">
          <button type="button" onClick={() => setMesaPrefs({ hidden: [] })} disabled={!hidden.length} className="h-6 rounded-md border border-line px-2 text-[11px] font-semibold text-subtle hover:text-text disabled:opacity-40">
            Mostrar todos
          </button>
          <button type="button" onClick={() => setMesaPrefs({ hidden: channels.map((_, i) => i).filter((i) => i !== selected) })} className="h-6 rounded-md border border-line px-2 text-[11px] font-semibold text-subtle hover:text-text" title="Deixa na mesa só o canal selecionado">
            Só o selecionado
          </button>
        </div>
      </div>
      <ul className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-1.5 pb-2" role="listbox" aria-label="Canais" aria-multiselectable>
        {rows.map(({ c, i }) => {
          const off = hidden.includes(i);
          const sel = selected === i;
          return (
            <li key={i} role="option" aria-selected={sel || multi.has(i)} className={cx('flex items-center gap-1 rounded-lg pr-1', sel ? 'bg-accent/20' : multi.has(i) ? 'bg-cyan/15' : 'hover:bg-panel-2')}>
              <button
                type="button"
                onClick={(e) => onPick(i, { ctrl: e.ctrlKey || e.metaKey, shift: e.shiftKey })}
                className={cx('flex min-w-0 flex-1 items-center gap-2 py-1.5 pl-2 text-left', off && 'opacity-45')}
                title="Clique abre os detalhes. Ctrl ou Shift seleciona vários."
              >
                <span className="h-4 w-1 shrink-0 rounded-sm" style={{ background: channelColor(c) }} aria-hidden />
                <span className="w-5 shrink-0 text-right font-mono text-[10px] text-muted">{i + 1}</span>
                <span className={cx('min-w-0 flex-1 truncate text-[12.5px] font-semibold', sel ? 'text-hi' : 'text-text')}>{c.name}</span>
                {c.mute && <span className="rounded border border-warn/50 px-1 font-mono text-[8.5px] font-bold text-warn-light">M</span>}
              </button>
              <button
                type="button"
                aria-pressed={!off}
                aria-label={off ? `Mostrar ${c.name} na mesa` : `Esconder ${c.name} da mesa`}
                title={off ? 'Mostrar na mesa' : 'Esconder da mesa (continua soando)'}
                onClick={() => toggle(i)}
                className="grid h-7 w-7 shrink-0 place-items-center rounded-md text-muted hover:bg-surface hover:text-text"
              >
                {off ? <EyeSlash size={14} /> : <Eye size={14} />}
              </button>
            </li>
          );
        })}
        {rows.length === 0 && <li className="px-2 py-6 text-center text-[12px] text-muted">Nenhum canal com "{q}".</li>}
      </ul>
    </aside>
  );
}
