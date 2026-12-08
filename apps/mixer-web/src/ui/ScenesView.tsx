import { ArrowDown, ArrowUp, CaretLeft, CaretRight, FloppyDisk, Plus } from '@phosphor-icons/react';
import { useEffect, useState } from 'react';
import { useMixer } from '../lib/store';
import { SCOPE_CATEGORIES, SCOPE_DEFAULT } from '../lib/types';
import { Btn, cx } from './kit';

type Tab = 'scope' | 'safe';

/** Cenas: lista numerada, escopo de cada cena e Recall Safe (vale para todas). */
export function ScenesView() {
  const st = useMixer((s) => s.state)!;
  const send = useMixer((s) => s.send);
  const toast = useMixer((s) => s.toast);
  const songs = useMixer((s) => s.player?.songs ?? []);
  const scenes = st.scenes;
  const [sel, setSel] = useState<string | null>(scenes[0] ?? null);
  const [tab, setTab] = useState<Tab>('scope');
  const [name, setName] = useState('');
  const [current, setCurrent] = useState<string | null>(null);
  useEffect(() => {
    if (sel && !scenes.includes(sel)) setSel(scenes[0] ?? null);
    if (!sel && scenes.length) setSel(scenes[0]);
  }, [scenes, sel]);

  const recall = (n: string) => {
    send({ type: 'scene.recall', name: n });
    setCurrent(n);
    toast('info', `Cena "${n}" chamada.`);
  };
  const idx = current ? scenes.indexOf(current) : -1;
  const next = scenes[idx + 1] ?? null;
  const prev = idx > 0 ? scenes[idx - 1] : null;
  const scopes = sel ? st.scene_scopes?.[sel] : undefined;
  const song = sel ? st.scene_songs?.[sel] ?? '' : '';

  const setScope = (bus: boolean, index: number, bits: number) => sel && send({ type: 'scene.scope', name: sel, bus, index, bits });
  const setSafe = (bus: boolean, index: number, bits: number) => send({ type: 'patch', path: `/${bus ? 'buses' : 'channels'}/${index}/safe`, value: bits });

  return (
    <div className="flex min-h-0 flex-1">
      <aside aria-label="Lista de cenas" className="flex w-72 shrink-0 flex-col gap-2 border-r border-line/70 bg-panel/40 p-3">
        <div className="flex gap-1.5">
          <Btn variant="secondary" aria-label="Chamar a cena anterior" disabled={!prev} onClick={() => prev && recall(prev)}>
            <CaretLeft size={14} weight="bold" />
          </Btn>
          <Btn variant="primary" className="flex-1" disabled={!next && idx >= 0} onClick={() => (next ?? scenes[0]) && recall(next ?? scenes[0])}>
            Chamar próxima <CaretRight size={14} weight="bold" />
          </Btn>
        </div>
        <span className="text-[11.5px] text-muted">
          {current ? <>Atual: <b className="text-subtle">{current}</b>. </> : null}Próxima: <b className="text-subtle">{next ?? (idx < 0 ? scenes[0] : null) ?? '—'}</b>
        </span>
        <ol className="flex min-h-0 flex-1 flex-col gap-1 overflow-auto">
          {scenes.length === 0 && <li className="text-[12.5px] text-muted">Nenhuma cena salva.</li>}
          {scenes.map((n, i) => (
            <li key={n} className="flex items-center gap-1">
              <button
                type="button"
                aria-current={sel === n}
                onClick={() => setSel(n)}
                onDoubleClick={() => recall(n)}
                className={cx('flex h-11 min-w-0 flex-1 items-center gap-2.5 rounded-[10px] border px-2.5 text-left transition', sel === n ? 'border-accent bg-accent/15' : 'border-line bg-panel-2 hover:border-line-hi')}
              >
                <span className="grid h-6 w-6 shrink-0 place-items-center rounded-md bg-deep font-mono text-[11px] text-subtle">{i + 1}</span>
                <span className="min-w-0 flex-1 truncate text-[13px] font-semibold text-hi">{n}</span>
                {current === n && <span className="rounded-full bg-ok/15 px-2 py-0.5 text-[10px] font-bold text-ok-light">ATUAL</span>}
              </button>
              <span className="flex flex-col">
                <button type="button" aria-label={`Subir ${n}`} disabled={i === 0} onClick={() => send({ type: 'scene.move', name: n, delta: -1 })} className="grid h-5 w-5 place-items-center rounded text-subtle hover:text-text disabled:opacity-30">
                  <ArrowUp size={12} weight="bold" />
                </button>
                <button type="button" aria-label={`Descer ${n}`} disabled={i === scenes.length - 1} onClick={() => send({ type: 'scene.move', name: n, delta: 1 })} className="grid h-5 w-5 place-items-center rounded text-subtle hover:text-text disabled:opacity-30">
                  <ArrowDown size={12} weight="bold" />
                </button>
              </span>
            </li>
          ))}
        </ol>
        <form
          className="flex gap-1.5"
          onSubmit={(e) => {
            e.preventDefault();
            const n = name.trim();
            if (!n) return;
            if (scenes.includes(n) && !confirm(`Já existe uma cena "${n}". Atualizar com a mesa?`)) return;
            send({ type: 'scene.save', name: n });
            setSel(n);
            setName('');
            toast('info', `Cena "${n}" salva.`);
          }}
        >
          <input value={name} onChange={(e) => setName(e.target.value)} placeholder="Nova cena" aria-label="Nome da nova cena" className="lm-field h-8 min-w-0 flex-1 px-2.5 text-[12.5px]" />
          <Btn variant="secondary" type="submit" disabled={!name.trim()} aria-label="Criar cena com o mix atual">
            <Plus size={14} weight="bold" />
          </Btn>
        </form>
        <Btn
          variant="secondary"
          disabled={!sel}
          onClick={() => {
            if (!sel) return;
            send({ type: 'scene.save', name: sel });
            toast('info', `Cena "${sel}" atualizada com a mesa (só o que está no escopo).`);
          }}
        >
          <FloppyDisk size={14} weight="bold" /> Atualizar com a mesa
        </Btn>
        <p className="text-[11px] text-muted">“Atualizar” grava o estado atual da mesa na cena selecionada, respeitando o escopo. Duplo clique numa cena chama.</p>
      </aside>

      <main className="min-h-0 min-w-0 flex-1 overflow-auto p-6">
        {!sel ? (
          <p className="text-[13px] text-subtle">Crie a primeira cena com o mix atual no campo “Nova cena”.</p>
        ) : (
          <>
            <div className="flex flex-wrap items-end gap-4">
              <div className="flex-1">
                <span className="text-[11px] font-bold uppercase tracking-[0.08em] text-muted">Cena {scenes.indexOf(sel) + 1}</span>
                <h2 className="text-[20px] font-bold text-hi">{sel}</h2>
              </div>
              <label className="flex items-center gap-2 text-[12px] text-subtle">
                Chamar ao carregar a música
                <select
                  aria-label="Música ligada à cena"
                  value={song}
                  onChange={(e) => send({ type: 'scene.song', name: sel, song: e.target.value || null })}
                  className="lm-field h-8 max-w-60 px-2 text-[12px]"
                >
                  <option value="">— nenhuma —</option>
                  {songs.map((s) => (
                    <option key={s.id} value={s.id}>{s.name}</option>
                  ))}
                </select>
              </label>
              <Btn variant="primary" onClick={() => recall(sel)}>Chamar esta cena</Btn>
            </div>
            <div role="tablist" aria-label="Seções" className="mb-3 mt-4 flex gap-1 border-b border-line/70">
              {(
                [
                  ['scope', 'Escopo desta cena'],
                  ['safe', 'Recall Safe (todas as cenas)'],
                ] as const
              ).map(([id, label]) => (
                <button key={id} type="button" role="tab" aria-selected={tab === id} onClick={() => setTab(id)} className={cx('-mb-px h-9 border-b-2 px-3 text-[12.5px] font-semibold', tab === id ? 'border-accent text-hi' : 'border-transparent text-subtle hover:text-text')}>
                  {label}
                </button>
              ))}
            </div>
            {tab === 'scope' ? (
              <Matrix
                intro={
                  <>
                    Marque o que esta cena <b className="text-text">muda</b> quando for chamada. Clique no título da coluna ou da linha para marcar tudo. O que estiver desmarcado fica como está na mesa.
                  </>
                }
                value={(bus, i) => (bus ? scopes?.buses[i] : scopes?.channels[i]) ?? SCOPE_DEFAULT}
                set={setScope}
                note="Fonte (patch) vem desligada: trocar a entrada de um canal no meio do culto pode tirar o som sem aviso. Ligue só se a cena realmente precisar."
                tone="accent"
              />
            ) : (
              <Matrix
                intro={
                  <>
                    O que está marcado aqui <b className="text-text">nunca muda</b> ao chamar qualquer cena, mesmo que o escopo da cena inclua. Use para o microfone do pastor ou para a transmissão.
                  </>
                }
                value={(bus, i) => (bus ? st.mixer.buses[i]?.safe : st.mixer.channels[i]?.safe) ?? 0}
                set={setSafe}
                tone="live-less"
              />
            )}
          </>
        )}
      </main>
    </div>
  );
}

function Matrix({ intro, value, set, note, tone }: { intro: React.ReactNode; value: (bus: boolean, i: number) => number; set: (bus: boolean, i: number, bits: number) => void; note?: string; tone: 'accent' | 'live-less' }) {
  const st = useMixer((s) => s.state)!;
  const rows = [
    ...st.mixer.channels.map((c, i) => ({ bus: false, i, name: c.name || `Canal ${i + 1}` })),
    ...st.mixer.buses.map((b, i) => ({ bus: true, i, name: b.name || `Bus ${i + 1}` })),
  ];
  const applies = (bus: boolean, bit: number) => !bus || SCOPE_CATEGORIES.find((c) => c.bit === bit)!.bus;
  const rowMask = (bus: boolean) => SCOPE_CATEGORIES.filter((c) => applies(bus, c.bit)).reduce((a, c) => a | c.bit, 0);
  const toggleRow = (r: (typeof rows)[number]) => {
    const m = rowMask(r.bus);
    const v = value(r.bus, r.i);
    set(r.bus, r.i, (v & m) === m ? v & ~m : v | m);
  };
  const toggleCol = (bit: number) => {
    const rel = rows.filter((r) => applies(r.bus, bit));
    const all = rel.every((r) => value(r.bus, r.i) & bit);
    for (const r of rel) {
      const v = value(r.bus, r.i);
      const nv = all ? v & ~bit : v | bit;
      if (nv !== v) set(r.bus, r.i, nv);
    }
  };
  return (
    <section className="flex flex-col gap-3">
      <p className="max-w-2xl text-[12.5px] text-subtle">{intro}</p>
      <div className="overflow-auto rounded-[12px] border border-line">
        <table className="w-full border-collapse text-[12px]">
          <thead>
            <tr className="bg-panel-2">
              <th className="sticky left-0 bg-panel-2 px-3 py-2 text-left text-[11px] font-bold uppercase tracking-[0.06em] text-muted">Canal</th>
              {SCOPE_CATEGORIES.map((c) => (
                <th key={c.bit} className="px-1 py-1">
                  <button type="button" aria-label={`Marcar ou limpar a coluna ${c.name}`} onClick={() => toggleCol(c.bit)} className="h-7 w-full rounded-md px-1.5 text-[11px] font-semibold text-subtle hover:bg-panel hover:text-text">
                    {c.name}
                  </button>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => {
              const v = value(r.bus, r.i);
              return (
                <tr key={`${r.bus}-${r.i}`} className="border-t border-line/60">
                  <td className="sticky left-0 bg-bg px-1 py-0.5">
                    <button type="button" aria-label={`Marcar ou limpar a linha ${r.name}`} onClick={() => toggleRow(r)} className="flex h-7 w-full max-w-48 items-center gap-2 truncate rounded-md px-2 text-left font-semibold text-text hover:bg-panel-2">
                      {r.bus && <span className="rounded bg-panel px-1 text-[9px] font-bold uppercase text-muted">bus</span>}
                      <span className="truncate">{r.name}</span>
                    </button>
                  </td>
                  {SCOPE_CATEGORIES.map((c) => {
                    const ok = applies(r.bus, c.bit);
                    const on = (v & c.bit) !== 0;
                    return (
                      <td key={c.bit} className="px-1 py-0.5 text-center">
                        {ok ? (
                          <button
                            type="button"
                            aria-pressed={on}
                            aria-label={`${r.name}: ${c.name}`}
                            onClick={() => set(r.bus, r.i, on ? v & ~c.bit : v | c.bit)}
                            className={cx('h-7 w-9 rounded-md border text-[12px] font-bold transition', on ? (tone === 'accent' ? 'border-accent bg-accent/25 text-hi' : 'border-warn/60 bg-warn/20 text-warn-light') : 'border-line bg-panel-2 text-transparent hover:border-line-hi')}
                          >
                            ✓
                          </button>
                        ) : (
                          <span className="text-muted">—</span>
                        )}
                      </td>
                    );
                  })}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {note && <p className="max-w-2xl rounded-lg bg-warn/10 px-3 py-2 text-[11.5px] text-warn-light">{note}</p>}
    </section>
  );
}
