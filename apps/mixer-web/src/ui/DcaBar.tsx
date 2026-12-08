import { ShieldCheck, SpeakerSlash } from '@phosphor-icons/react';
import { useState } from 'react';
import { fmtDb, OFF_DB } from '../lib/level';
import { useMixer } from '../lib/store';
import { DCA_COUNT, type DcaConfig } from '../lib/types';
import { cx, Toggle } from './kit';

const blank = (i: number): DcaConfig => ({ name: `DCA ${i + 1}`, fader_db: 0, mute: false });

/** Grupos de controle (DCA) e "mutar todos" do filtro atual da mesa. */
export function DcaBar({ tag }: { tag: string | null }) {
  const st = useMixer((s) => s.state)!;
  const patch = useMixer((s) => s.patch);
  const toast = useMixer((s) => s.toast);
  const [open, setOpen] = useState(false);
  const dcas = Array.from({ length: DCA_COUNT }, (_, i) => st.mixer.dcas?.[i] ?? blank(i));
  const members = (i: number) => st.mixer.channels.filter((c) => ((c.dca ?? 0) & (1 << i)) !== 0).length;
  const anyActive = dcas.some((d, i) => members(i) > 0 || d.mute || d.fader_db !== 0);

  // Mutar todos: os canais do filtro (tag) ou todos, menos os com Mute Safe.
  const scope = st.mixer.channels.map((c, i) => ({ c, i })).filter(({ c }) => !tag || (c.tags ?? []).includes(tag));
  const targets = scope.filter(({ c }) => !c.mute_safe);
  const safeCount = scope.length - targets.length;
  const allMuted = targets.length > 0 && targets.every(({ c }) => c.mute);
  const muteAll = () => {
    const next = !allMuted;
    for (const { i } of targets) patch(`/channels/${i}`, { mute: next });
    toast('info', `${next ? 'Mutados' : 'Liberados'} ${targets.length} canais${tag ? ` da tag ${tag}` : ''}${safeCount ? ` (${safeCount} com Mute Safe ficaram como estavam)` : ''}.`);
  };

  return (
    <div className="flex shrink-0 items-center gap-2 overflow-x-auto px-4 pb-2" aria-label="Grupos DCA e mutar todos">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="mr-1 text-[11px] font-bold uppercase tracking-[0.08em] text-muted hover:text-text"
        title="Mostrar ou esconder os grupos DCA"
      >
        Grupos {anyActive && !open ? '•' : ''}
      </button>
      <button
        type="button"
        onClick={muteAll}
        disabled={targets.length === 0}
        title={tag ? `Mutar ou liberar os canais com a tag ${tag}` : 'Mutar ou liberar todos os canais'}
        className={cx('inline-flex h-7 shrink-0 items-center gap-1.5 rounded-full border px-3 text-[11.5px] font-semibold disabled:opacity-40', allMuted ? 'border-warn bg-warn/20 text-warn-light' : 'border-line text-subtle hover:text-text')}
      >
        <SpeakerSlash size={13} weight="bold" /> {allMuted ? 'Liberar' : 'Mutar'} {tag ? tag : 'todos'}
        {safeCount > 0 && (
          <span className="inline-flex items-center gap-0.5 text-muted" title={`${safeCount} com Mute Safe não entram`}>
            <ShieldCheck size={12} /> {safeCount}
          </span>
        )}
      </button>
      {open &&
        dcas.map((d, i) => (
          <div key={i} className="flex shrink-0 items-center gap-1.5 rounded-lg border border-line bg-panel-2 px-2 py-1" title={`${members(i)} canais neste grupo`}>
            <input
              key={`${i}:${d.name}`}
              defaultValue={d.name}
              aria-label={`Nome do DCA ${i + 1}`}
              maxLength={16}
              onBlur={(e) => {
                const v = e.target.value.trim().slice(0, 16);
                if (v && v !== d.name) patch(`/dcas/${i}`, { name: v });
                else e.target.value = d.name;
              }}
              onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()}
              className="lm-field h-6 w-20 px-1.5 text-[11.5px] font-semibold"
            />
            <input
              type="range"
              aria-label={`Fader do ${d.name}`}
              min={-60}
              max={10}
              step={0.5}
              value={d.fader_db <= OFF_DB ? -60 : d.fader_db}
              onChange={(e) => patch(`/dcas/${i}`, { fader_db: Number(e.target.value) <= -60 ? OFF_DB : Number(e.target.value) })}
              onDoubleClick={() => patch(`/dcas/${i}`, { fader_db: 0 })}
              className="w-24 accent-accent"
            />
            <span className="w-12 text-right font-mono text-[10.5px] text-subtle">{d.fader_db <= OFF_DB ? '−∞' : fmtDb(d.fader_db)}</span>
            <Toggle on={d.mute} tone="warn" className="h-6 px-1.5" onClick={() => patch(`/dcas/${i}`, { mute: !d.mute })}>
              M
            </Toggle>
            <span className="font-mono text-[10px] text-muted">{members(i)}</span>
          </div>
        ))}
    </div>
  );
}
