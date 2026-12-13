import { SidebarSimple } from '@phosphor-icons/react';
import { useEffect, useRef, useState } from 'react';
import { EQ_BANDS_DEFAULT } from '../lib/defaults';
import { listOpen, setMesaPrefs, STRIP_WIDTHS, useMesaPrefs } from '../lib/mesaPrefs';
import { useMixer } from '../lib/store';
import { BUS_KIND_LABEL } from '../lib/types';
import { ChannelList } from './ChannelList';
import { DcaBar } from './DcaBar';
import { Detail } from './Detail';
import { cx } from './kit';
import { OutputsDrawer, readOutDrawer, saveOutDrawer } from './OutputsDrawer';
import { Strip } from './Strip';
import { TagChip } from './Tag';

/** A mesa: lista de canais, faders, detalhes do canal à direita e saídas. */
export function Console() {
  const st = useMixer((s) => s.state)!;
  const patch = useMixer((s) => s.patch);
  const prefs = useMesaPrefs();
  const [layer, setLayer] = useState<number | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [multi, setMulti] = useState<Set<number>>(new Set());
  const [tag, setTag] = useState<string | null>(null);
  // Gaveta de saídas: o que o usuário escolheu fica salvo; abrir o detalhe a recolhe só enquanto ele está aberto.
  const [drawerPref, setDrawerPref] = useState(readOutDrawer);
  const drawerOpen = drawerPref && selected === null;
  const anchor = useRef<number | null>(null);
  const strips = useRef<HTMLDivElement>(null);
  const layerBus = layer === null ? null : st.mixer.buses[layer];
  const channels = st.mixer.channels;
  const allTags = [...new Set(channels.flatMap((c) => c.tags ?? []))].sort((a, b) => a.localeCompare(b));
  const activeTag = tag && allTags.includes(tag) ? tag : null;
  const hidden = prefs.hidden;
  const showList = listOpen(prefs);

  const reveal = (i: number) => {
    // Um canal escondido que o usuário escolhe na lista volta para a mesa.
    if (hidden.includes(i)) setMesaPrefs({ hidden: hidden.filter((h) => h !== i) });
    requestAnimationFrame(() => strips.current?.querySelector(`[data-strip="${i}"]`)?.scrollIntoView({ inline: 'nearest', block: 'nearest' }));
  };
  const pick = (i: number, e: { ctrl: boolean; shift: boolean }) => {
    if (e.shift && anchor.current !== null) {
      const [a, b] = [Math.min(anchor.current, i), Math.max(anchor.current, i)];
      setMulti(new Set(Array.from({ length: b - a + 1 }, (_, k) => a + k)));
      return;
    }
    if (e.ctrl) {
      const next = new Set(multi);
      if (next.size === 0 && selected !== null) next.add(selected);
      if (next.has(i)) next.delete(i);
      else next.add(i);
      anchor.current = i;
      setMulti(next);
      return;
    }
    setMulti(new Set());
    anchor.current = i;
    setSelected(selected === i ? null : i);
    if (selected !== i) reveal(i);
  };
  const nav = (d: number) => {
    if (selected === null || !channels.length) return;
    const visible = channels.map((_, i) => i).filter((i) => !hidden.includes(i) && (!activeTag || (channels[i].tags ?? []).includes(activeTag)));
    if (!visible.length) return;
    const at = visible.indexOf(selected);
    const next = visible[(((at < 0 ? 0 : at) + d) % visible.length + visible.length) % visible.length];
    anchor.current = next;
    setSelected(next);
    reveal(next);
  };

  // Teclado: ← → trocam de canal e Esc fecha o detalhe (fora de campos de texto).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (/INPUT|SELECT|TEXTAREA/.test(t.tagName) || t.isContentEditable || e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key === 'Escape') {
        if (multi.size) setMulti(new Set());
        else setSelected(null);
      } else if (selected !== null && e.key === 'ArrowRight') nav(1);
      else if (selected !== null && e.key === 'ArrowLeft') nav(-1);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const batch = (f: (i: number) => Record<string, unknown>) => multi.forEach((i) => patch(`/channels/${i}`, f(i)));
  const visibleChannels = channels.map((ch, i) => ({ ch, i })).filter(({ ch, i }) => !hidden.includes(i) && (!activeTag || (ch.tags ?? []).includes(activeTag)));

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-2 overflow-x-auto px-4 py-2" role="tablist" aria-label="Camada dos faders">
        <button
          type="button"
          aria-pressed={showList}
          aria-label={showList ? 'Recolher a lista de canais' : 'Abrir a lista de canais'}
          title={showList ? 'Recolher a lista de canais' : 'Abrir a lista de canais'}
          onClick={() => setMesaPrefs({ list: !showList })}
          className={cx('grid h-8 w-8 shrink-0 place-items-center rounded-lg border transition', showList ? 'border-accent/50 bg-accent/15 text-accent-text' : 'border-line text-subtle hover:text-text')}
        >
          <SidebarSimple size={16} />
        </button>
        <span className="mr-1 text-[11px] font-bold uppercase tracking-[0.08em] text-muted">Faders</span>
        <LayerChip active={layer === null} onClick={() => setLayer(null)} label="Canais" hint="Fader do canal" />
        {st.mixer.buses.map((b, i) => (
          <LayerChip key={i} active={layer === i} onClick={() => setLayer(i)} label={b.name} hint={`Envios → ${BUS_KIND_LABEL[b.kind]}`} dim={!b.enabled} />
        ))}
        {layerBus && <span className="ml-2 shrink-0 rounded-full bg-cyan/10 px-2.5 py-1 text-[11.5px] font-semibold text-cyan">Os faders agora mexem nos envios para {layerBus.name}</span>}
        <span className="flex-1" />
        <div className="inline-flex shrink-0 gap-0.5 rounded-[9px] border border-line bg-bg p-0.5" role="group" aria-label="Largura das faixas">
          {STRIP_WIDTHS.map((w) => (
            <button key={w.id} type="button" aria-pressed={prefs.width === w.id} onClick={() => setMesaPrefs({ width: w.id })} className={cx('rounded-[7px] px-2.5 py-0.5 text-[11.5px] font-semibold', prefs.width === w.id ? 'bg-surface text-hi' : 'text-muted hover:text-text')}>
              {w.name}
            </button>
          ))}
        </div>
      </div>
      {allTags.length > 0 && (
        <div className="-mt-1 flex shrink-0 items-center gap-1.5 overflow-x-auto px-4 pb-2" aria-label="Filtrar canais por tag">
          <span className="mr-1 text-[11px] font-bold uppercase tracking-[0.08em] text-muted">Tags</span>
          <button type="button" aria-pressed={!activeTag} onClick={() => setTag(null)} className={cx('h-6 rounded-full border px-2.5 text-[11.5px] font-semibold', !activeTag ? 'lm-outline' : 'border-line text-subtle hover:text-text')}>
            Todos
          </button>
          {allTags.map((t) => (
            <TagChip key={t} tag={t} active={activeTag === t} onClick={() => setTag(activeTag === t ? null : t)} />
          ))}
        </div>
      )}
      {multi.size > 0 && (
        <div className="mx-4 mb-2 flex shrink-0 flex-wrap items-center gap-2 rounded-xl border border-cyan/40 bg-cyan/10 px-3 py-1.5" role="toolbar" aria-label="Ações nos canais selecionados">
          <span className="text-[12px] font-bold text-cyan">{multi.size} canais selecionados</span>
          <BarBtn onClick={() => batch(() => ({ mute: true }))}>Mutar</BarBtn>
          <BarBtn onClick={() => batch(() => ({ mute: false }))}>Tirar mute</BarBtn>
          <BarBtn
            onClick={() => {
              if (confirm(`Restaurar o EQ de ${multi.size} canais? Fader, mute, envios, nome e fonte ficam como estão.`)) batch((i) => ({ eq: { ...channels[i].eq, enabled: true, bands: EQ_BANDS_DEFAULT.map((b) => ({ ...b })) } }));
            }}
          >
            Restaurar EQ
          </BarBtn>
          <span className="flex-1" />
          <BarBtn onClick={() => setMulti(new Set())}>Limpar seleção</BarBtn>
        </div>
      )}
      <DcaBar tag={activeTag} />
      <div className="flex min-h-0 flex-1">
        {showList && <ChannelList channels={channels} hidden={hidden} selected={selected} multi={multi} onPick={pick} />}
        <div className="flex min-h-0 min-w-0 flex-1 gap-3 px-4 pb-3 pt-1">
          <div ref={strips} className="flex min-h-0 min-w-0 flex-1 gap-1.5 overflow-x-auto overflow-y-hidden pb-1">
            {visibleChannels.map(({ ch, i }) => (
              <Strip key={i} index={i} ch={ch} layer={layer} selected={selected === i} multi={multi.has(i)} width={prefs.width} onSelect={(e) => pick(i, e)} />
            ))}
            {visibleChannels.length === 0 && <p className="m-auto text-[13px] text-muted">Nenhum canal na mesa. Abra a lista de canais para mostrar.</p>}
          </div>
          <OutputsDrawer
            layer={layer}
            setLayer={setLayer}
            open={drawerOpen}
            onToggle={(v) => {
              // Abrir a gaveta com o detalhe aberto fecha o detalhe: os dois não cabem juntos em 1366 px.
              setDrawerPref(v);
              saveOutDrawer(v);
              if (v) setSelected(null);
            }}
          />
        </div>
        {selected !== null && <Detail index={selected} onClose={() => setSelected(null)} onNav={nav} />}
      </div>
    </div>
  );
}

function BarBtn({ onClick, children }: { onClick: () => void; children: React.ReactNode }) {
  return (
    <button type="button" onClick={onClick} className="h-6 rounded-md border border-line bg-panel-2 px-2.5 text-[11.5px] font-semibold text-text hover:border-line-hi">
      {children}
    </button>
  );
}

function LayerChip({ active, onClick, label, hint, dim }: { active: boolean; onClick: () => void; label: string; hint: string; dim?: boolean }) {
  return (
    <button
      type="button"
      role="tab"
      aria-selected={active}
      onClick={onClick}
      title={hint}
      className={cx('h-8 shrink-0 rounded-full border px-3.5 text-[12.5px] font-semibold transition', active ? 'lm-outline' : 'border-line bg-panel-2 text-subtle hover:border-line-hi hover:text-text', dim && !active && 'opacity-60')}
    >
      {label}
    </button>
  );
}
