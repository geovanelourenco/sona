import { ArrowCounterClockwise, CaretLeft, CaretRight, X } from '@phosphor-icons/react';
import { useEffect, useRef, useState } from 'react';
import { channelColor, COLOR_CHOICES, HEX_COLOR } from '../lib/channelColor';
import { COMP_DEFAULT, EQ_BANDS_DEFAULT, GATE_DEFAULT, INPUT_DEFAULT } from '../lib/defaults';
import { fmtDb, fmtFreq, OFF_DB } from '../lib/level';
import { meterData, onFrame } from '../lib/meters';
import { normalizeTag } from '../lib/tags';
import { useMixer } from '../lib/store';
import { DCA_COUNT, SCOPE_CATEGORIES, type ChannelConfig, type CompConfig, type EqBandKind } from '../lib/types';
import { EqCurve } from './EqCurve';
import { Card, cx, Param, Switch } from './kit';
import { SourceSelect } from './SourceSelect';
import { sourceLabel, withSend } from './Strip';
import { TagChip } from './Tag';

const KIND_LABEL: Record<EqBandKind, string> = { low_shelf: 'Shelf grave', peaking: 'Sino', high_shelf: 'Shelf agudo' };

type TabId = 'eq' | 'dyn' | 'env' | 'in' | 'seg' | 'plug';
const TABS: [TabId, string][] = [
  ['eq', 'Equalizador'],
  ['dyn', 'Dinâmica'],
  ['env', 'Envios'],
  ['in', 'Entrada'],
  ['seg', 'Segurança'],
  ['plug', 'Plug-ins'],
];

/** Largura do painel de detalhes (à direita da mesa). */
export const DETAIL_WIDTH = 400;

/**
 * Detalhes do canal selecionado, num painel fixo à direita: as faixas da mesa
 * continuam todas visíveis ao lado. Abas: Equalizador (com espectro ao vivo),
 * Dinâmica (gate e compressor com redução ao vivo), Envios, Entrada, Segurança e Plug-ins.
 */
export function Detail({ index, onClose, onNav }: { index: number; onClose: () => void; onNav: (delta: number) => void }) {
  const [tab, setTab] = useState<TabId>('eq');
  const st = useMixer((s) => s.state)!;
  const engine = useMixer((s) => s.engine);
  const patch = useMixer((s) => s.patch);
  const send = useMixer((s) => s.send);
  const ch = st.mixer.channels[index];
  const watching = tab === 'eq' && !!ch;

  // Pede ao servidor o espectro só enquanto a aba do EQ está aberta.
  useEffect(() => {
    if (!watching) return;
    send({ type: 'watch', channel: index });
    const again = setInterval(() => send({ type: 'watch', channel: index }), 5000); // reconexão: reafirma
    return () => {
      clearInterval(again);
      send({ type: 'watch', channel: null });
    };
  }, [watching, index, send]);

  if (!ch) return null;
  const dis = false;
  const allTags = [...new Set(st.mixer.channels.flatMap((c) => c.tags ?? []))].sort((a, b) => a.localeCompare(b));
  const p = (v: Partial<ChannelConfig>) => patch(`/channels/${index}`, v);
  const sr = engine?.sample_rate || 48000;
  const color = channelColor(ch);
  const src = sourceLabel(ch, st);
  // Restaurar: volta o módulo ao padrão. Fader, mute, envios, nome e fonte ficam.
  const resetInput = () => p({ trim_db: INPUT_DEFAULT.trim_db, polarity_invert: INPUT_DEFAULT.polarity_invert, eq: { ...ch.eq, high_pass_enabled: INPUT_DEFAULT.high_pass_enabled, high_pass_hz: INPUT_DEFAULT.high_pass_hz } });
  const resetGate = () => p({ gate: { ...GATE_DEFAULT } });
  const resetEq = () => p({ eq: { ...ch.eq, enabled: true, bands: EQ_BANDS_DEFAULT.map((b) => ({ ...b })) } });
  const resetComp = () => p({ comp: { ...COMP_DEFAULT } });
  const resetAll = () => {
    if (!confirm(`Restaurar todo o processamento de "${ch.name}" (ganho, polaridade, passa-altas, gate, EQ e compressor)? Fader, mute, pan, envios, nome e fonte ficam como estão.`)) return;
    p({
      trim_db: INPUT_DEFAULT.trim_db,
      polarity_invert: INPUT_DEFAULT.polarity_invert,
      gate: { ...GATE_DEFAULT },
      eq: { enabled: true, high_pass_enabled: INPUT_DEFAULT.high_pass_enabled, high_pass_hz: INPUT_DEFAULT.high_pass_hz, bands: EQ_BANDS_DEFAULT.map((b) => ({ ...b })) },
      comp: { ...COMP_DEFAULT },
    });
  };
  const reset = (onClick: () => void, what: string) => (
    <button type="button" disabled={dis} onClick={onClick} title={`Restaurar ${what}`} aria-label={`Restaurar ${what}`} className="grid h-6 w-6 place-items-center rounded-md text-muted transition hover:bg-panel hover:text-text disabled:opacity-40">
      <ArrowCounterClockwise size={13} weight="bold" />
    </button>
  );
  const head = (sw: React.ReactNode, onReset: () => void, what: string) => (
    <span className="flex items-center gap-1.5">
      {reset(onReset, what)}
      {sw}
    </span>
  );
  const iconBtn = 'grid h-[30px] w-[30px] place-items-center rounded-[9px] text-subtle transition hover:bg-surface hover:text-hi';

  return (
    <aside className="flex min-h-0 shrink-0 flex-col border-l border-line bg-panel" style={{ width: DETAIL_WIDTH }} aria-label={`Detalhes de ${ch.name}`}>
      <div className="flex items-center gap-2 px-3.5 pb-2 pt-3">
        <span className="h-7 w-2.5 shrink-0 rounded-[3px]" style={{ background: color }} aria-hidden />
        <div className="min-w-0 flex-1">
          <b className="block truncate text-[17px] font-extrabold tracking-[-0.01em] text-hi">{ch.name}</b>
          <span className="block truncate text-[11.5px] text-muted">
            Canal {index + 1} · {src.text} · {ch.mute ? 'mudo' : `${fmtDb(ch.fader_db)} dB`}
          </span>
        </div>
        <button type="button" className={iconBtn} aria-label="Canal anterior" title="Canal anterior (←)" onClick={() => onNav(-1)}>
          <CaretLeft size={14} weight="bold" />
        </button>
        <button type="button" className={iconBtn} aria-label="Próximo canal" title="Próximo canal (→)" onClick={() => onNav(1)}>
          <CaretRight size={14} weight="bold" />
        </button>
        <button type="button" className={iconBtn} aria-label="Fechar detalhes" title="Fechar (Esc)" onClick={onClose}>
          <X size={14} weight="bold" />
        </button>
      </div>
      <div role="tablist" aria-label="Seções do canal" className="flex gap-3 overflow-x-auto border-b border-line px-3.5">
        {TABS.map(([id, label]) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={tab === id}
            onClick={() => setTab(id)}
            className={cx('-mb-px shrink-0 border-b-2 py-2 text-[12px] font-semibold transition', tab === id ? 'border-accent text-hi' : 'border-transparent text-muted hover:text-text')}
          >
            {label}
          </button>
        ))}
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-3.5" role="tabpanel" aria-label={TABS.find((t) => t[0] === tab)![1]}>
        {tab === 'eq' && (
          <>
            <Card title="Equalizador" right={head(<Switch label="EQ ligado" on={ch.eq.enabled} disabled={dis} onChange={(v) => p({ eq: { ...ch.eq, enabled: v } })} />, resetEq, 'o equalizador')}>
              <EqCurve
                eq={ch.eq}
                sampleRate={sr}
                disabled={dis}
                spectrum={{ index, color }}
                onBand={(i, change) => p({ eq: { ...ch.eq, bands: ch.eq.bands.map((b, k) => (k === i ? { ...b, ...change } : b)) } })}
              />
              <p className="text-[11px] text-muted">Espectro ao vivo: cinza é a entrada do canal, colorido é depois do EQ. Arraste os pontos; a roda muda o Q.</p>
            </Card>
            <Card title="Bandas">
              <div className="grid grid-cols-2 gap-2">
                {ch.eq.bands.map((b, i) => (
                  <div key={i} className="flex flex-col gap-1 rounded-lg bg-bg/60 p-2">
                    <span className="flex items-center justify-between text-[10.5px] font-bold text-muted">
                      {i + 1} · {KIND_LABEL[b.kind]}
                      <input
                        type="checkbox"
                        aria-label={`Banda ${i + 1} ligada`}
                        checked={b.enabled}
                        disabled={dis}
                        onChange={(e) => p({ eq: { ...ch.eq, bands: ch.eq.bands.map((x, k) => (k === i ? { ...x, enabled: e.target.checked } : x)) } })}
                        className="accent-accent"
                      />
                    </span>
                    <span className="font-mono text-[11px] text-hi">{fmtFreq(b.freq_hz)} Hz</span>
                    <span className={cx('font-mono text-[11px]', b.gain_db === 0 ? 'text-muted' : 'text-accent-text')}>{fmtDb(b.gain_db)} dB</span>
                    <span className="font-mono text-[10px] text-muted">Q {b.q.toFixed(2)}</span>
                  </div>
                ))}
              </div>
            </Card>
            <Card title="Passa-altas">
              <div className="flex items-center justify-between">
                <span className="text-[11.5px] font-semibold text-subtle">Passa-altas ligado</span>
                <Switch label="Passa-altas" on={ch.eq.high_pass_enabled} disabled={dis} onChange={(v) => p({ eq: { ...ch.eq, high_pass_enabled: v } })} />
              </div>
              <Param label="Corte" value={ch.eq.high_pass_hz} min={20} max={400} unit="Hz" log disabled={dis || !ch.eq.high_pass_enabled} onChange={(v) => p({ eq: { ...ch.eq, high_pass_hz: v } })} />
            </Card>
          </>
        )}

        {tab === 'dyn' && (
          <>
            <Card title="Gate" right={head(<Switch label="Gate ligado" on={ch.gate.enabled} disabled={dis} onChange={(v) => p({ gate: { ...ch.gate, enabled: v } })} />, resetGate, 'o gate')}>
              <GateState index={index} enabled={ch.gate.enabled} />
              <Param label="Limiar" value={ch.gate.threshold_db} min={-80} max={0} step={0.5} unit="dB" disabled={dis || !ch.gate.enabled} onChange={(v) => p({ gate: { ...ch.gate, threshold_db: v } })} />
              <Param label="Atenuação" value={ch.gate.range_db} min={0} max={80} step={1} unit="dB" disabled={dis || !ch.gate.enabled} onChange={(v) => p({ gate: { ...ch.gate, range_db: v } })} />
              <Param label="Hold" value={ch.gate.hold_ms} min={0} max={500} step={1} unit="ms" disabled={dis || !ch.gate.enabled} onChange={(v) => p({ gate: { ...ch.gate, hold_ms: v } })} />
              <Param label="Release" value={ch.gate.release_ms} min={5} max={2000} unit="ms" log disabled={dis || !ch.gate.enabled} onChange={(v) => p({ gate: { ...ch.gate, release_ms: v } })} />
            </Card>
            <Card title="Compressor" right={head(<Switch label="Compressor ligado" on={ch.comp.enabled} disabled={dis} onChange={(v) => p({ comp: { ...ch.comp, enabled: v } })} />, resetComp, 'o compressor')}>
              <GainReduction index={index} enabled={ch.comp.enabled} />
              <CompCurve comp={ch.comp} />
              <Param label="Limiar" value={ch.comp.threshold_db} min={-60} max={0} step={0.5} unit="dB" disabled={dis || !ch.comp.enabled} onChange={(v) => p({ comp: { ...ch.comp, threshold_db: v } })} />
              <Param label="Razão" value={ch.comp.ratio} min={1} max={20} step={0.1} unit=":1" disabled={dis || !ch.comp.enabled} onChange={(v) => p({ comp: { ...ch.comp, ratio: v } })} />
              <Param label="Ataque" value={ch.comp.attack_ms} min={0.1} max={200} step={0.1} unit="ms" disabled={dis || !ch.comp.enabled} onChange={(v) => p({ comp: { ...ch.comp, attack_ms: v } })} />
              <Param label="Release" value={ch.comp.release_ms} min={10} max={2000} unit="ms" log disabled={dis || !ch.comp.enabled} onChange={(v) => p({ comp: { ...ch.comp, release_ms: v } })} />
              <Param label="Ganho de compensação" value={ch.comp.makeup_db} min={0} max={24} step={0.5} unit="dB" disabled={dis || !ch.comp.enabled} onChange={(v) => p({ comp: { ...ch.comp, makeup_db: v } })} />
            </Card>
          </>
        )}

        {tab === 'env' && (
          <Card title="Envios">
            {st.mixer.buses.map((bus, b) => {
              const s = ch.sends.find((x) => x.bus === b);
              return (
                <div key={b} className="grid grid-cols-[1fr_auto_auto] items-center gap-2">
                  <Param
                    label={bus.name}
                    value={s?.level_db ?? OFF_DB}
                    min={-60}
                    max={10}
                    step={0.5}
                    unit="dB"
                    format={(v) => ((s?.level_db ?? OFF_DB) <= OFF_DB ? '−∞' : fmtDb(v))}
                    disabled={dis || !s?.enabled}
                    onChange={(v) => p({ sends: withSend(ch, b, { level_db: v <= -60 ? OFF_DB : v }) })}
                  />
                  <button
                    type="button"
                    disabled={dis}
                    onClick={() => p({ sends: withSend(ch, b, { pre_fader: !s?.pre_fader }) })}
                    className={cx('h-6 rounded-md border px-1.5 font-mono text-[10px]', s?.pre_fader ? 'border-accent text-accent-text' : 'border-line text-muted')}
                  >
                    {s?.pre_fader ? 'PRÉ' : 'PÓS'}
                  </button>
                  <Switch label={`Envio para ${bus.name}`} on={!!s?.enabled} disabled={dis} onChange={(v) => p({ sends: withSend(ch, b, { enabled: v }) })} />
                </div>
              );
            })}
          </Card>
        )}

        {tab === 'in' && (
          <>
            <Card title="Canal" right={reset(resetAll, 'todo o processamento')}>
              <label className="grid grid-cols-[72px_1fr] items-center gap-2 text-[12px] text-subtle">
                Nome
                <input
                  key={`${index}:${ch.name}`}
                  defaultValue={ch.name}
                  aria-label="Nome do canal"
                  disabled={dis}
                  maxLength={32}
                  onBlur={(e) => {
                    const v = e.target.value.trim();
                    if (v && v !== ch.name) p({ name: v.slice(0, 32) });
                    else e.target.value = ch.name;
                  }}
                  onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()}
                  className="lm-field h-8 px-2 text-[13px] font-bold text-hi"
                />
              </label>
              <label className="grid grid-cols-[72px_1fr] items-center gap-2 text-[12px] text-subtle">
                Fonte
                <SourceSelect ch={ch} index={index} label="Fonte do canal" className="h-8 w-full" />
              </label>
              <div className="grid grid-cols-[72px_1fr] items-start gap-2 text-[12px] text-subtle">
                <span className="pt-1">Tags</span>
                <TagEditor tags={ch.tags ?? []} all={allTags} disabled={dis} onChange={(tags) => p({ tags })} />
              </div>
              <div className="grid grid-cols-[72px_1fr] items-start gap-2 text-[12px] text-subtle">
                <span className="pt-1">Cor</span>
                <ColorPicker value={ch.color ?? ''} inherited={channelColor({ tags: ch.tags })} onChange={(c) => p({ color: c })} />
              </div>
            </Card>
            <Card title="Entrada" right={reset(resetInput, 'a entrada')}>
              <Param label="Ganho (trim)" value={ch.trim_db} min={-24} max={24} unit="dB" disabled={dis} onChange={(v) => p({ trim_db: v })} format={fmtDb} />
              <div className="flex items-center justify-between">
                <span className="text-[11.5px] font-semibold text-subtle">Inverter polaridade</span>
                <Switch label="Inverter polaridade" on={ch.polarity_invert} disabled={dis} onChange={(v) => p({ polarity_invert: v })} />
              </div>
            </Card>
          </>
        )}

        {tab === 'seg' && <SafetyTab ch={ch} p={p} />}
        {tab === 'plug' && <PluginsTab ch={ch} p={p} />}
      </div>
    </aside>
  );
}

/** Estado do gate ao vivo (fora do React: lê os medidores a cada quadro). */
function GateState({ index, enabled }: { index: number; enabled: boolean }) {
  const el = useRef<HTMLSpanElement>(null);
  useEffect(
    () =>
      onFrame(() => {
        if (!el.current) return;
        const g = meterData.gate[index] ?? 1;
        el.current.textContent = !enabled ? 'desligado' : g < 0.5 ? 'fechado' : 'aberto, o som passa';
        el.current.dataset.closed = String(enabled && g < 0.5);
      }),
    [index, enabled],
  );
  return (
    <div className="flex items-center justify-between text-[11.5px] text-subtle">
      Agora
      <span ref={el} className="font-mono text-hi data-[closed=true]:text-warn-light" />
    </div>
  );
}

/** Redução do compressor ao vivo. O servidor manda a redução em dB (positiva). */
function GainReduction({ index, enabled }: { index: number; enabled: boolean }) {
  const bar = useRef<HTMLDivElement>(null);
  const txt = useRef<HTMLSpanElement>(null);
  useEffect(
    () =>
      onFrame(() => {
        const gr = enabled ? Math.min(18, Math.abs(meterData.gr[index] ?? 0)) : 0;
        if (bar.current) bar.current.style.width = `${(gr / 18) * 100}%`;
        if (txt.current) txt.current.textContent = gr < 0.05 ? '0,0 dB' : `−${gr.toFixed(1).replace('.', ',')} dB`;
      }),
    [index, enabled],
  );
  return (
    <div className="flex items-center gap-2 text-[11.5px] text-subtle" role="img" aria-label="Redução de ganho do compressor">
      Redução
      <div className="flex h-1.5 flex-1 justify-end overflow-hidden rounded-[3px] bg-line" style={{ direction: 'rtl' }}>
        <div ref={bar} className="h-full rounded-[3px] bg-warn" style={{ width: 0 }} />
      </div>
      <span ref={txt} className="w-16 text-right font-mono text-hi" />
    </div>
  );
}

/** Curva de transferência do compressor (entrada × saída), com joelho. */
function CompCurve({ comp }: { comp: CompConfig }) {
  const W = 160;
  const lo = -60;
  const out = (inDb: number) => {
    const t = comp.threshold_db;
    const k = comp.knee_db;
    const over = inDb - t;
    let y: number;
    if (k > 0 && Math.abs(over) <= k / 2) y = inDb + ((1 / comp.ratio - 1) * (over + k / 2) ** 2) / (2 * k);
    else if (over > k / 2) y = t + over / comp.ratio;
    else y = inDb;
    return y + comp.makeup_db;
  };
  const px = (v: number) => ((v - lo) / -lo) * W;
  const pts = Array.from({ length: 61 }, (_, i) => lo + i).map((v) => `${px(v).toFixed(1)},${(W - Math.max(0, Math.min(W, px(out(v))))).toFixed(1)}`);
  return (
    <svg viewBox={`0 0 ${W} ${W}`} className="mx-auto h-28 w-28 rounded-[10px] bg-deep" role="img" aria-label="Curva do compressor: entrada contra saída">
      <line x1={0} y1={W} x2={W} y2={0} style={{ stroke: 'var(--color-line)' }} strokeDasharray="3 3" />
      <line x1={px(comp.threshold_db)} x2={px(comp.threshold_db)} y1={0} y2={W} style={{ stroke: 'var(--color-surface)' }} />
      <polyline points={pts.join(' ')} fill="none" strokeWidth="2" opacity={comp.enabled ? 1 : 0.35} style={{ stroke: 'var(--color-accent-light)' }} />
    </svg>
  );
}

/** Cor do canal: paleta, cor livre (#rrggbb) e "da tag". */
function ColorPicker({ value, inherited, onChange }: { value: string; inherited: string; onChange: (c: string) => void }) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex flex-wrap gap-1.5" role="group" aria-label="Cor do canal">
        <button
          type="button"
          aria-pressed={!value}
          onClick={() => onChange('')}
          title="Usar a cor da primeira tag"
          className={cx('h-6 rounded-md border px-2 text-[11px] font-semibold', !value ? 'border-accent text-hi' : 'border-line text-muted hover:text-text')}
        >
          Da tag
        </button>
        {COLOR_CHOICES.map((c) => (
          <button key={c} type="button" aria-label={`Cor ${c}`} aria-pressed={value.toLowerCase() === c} onClick={() => onChange(c)} className={cx('h-6 w-6 rounded-md border-2', value.toLowerCase() === c ? 'border-hi' : 'border-transparent')} style={{ background: c }} />
        ))}
      </div>
      <div className="flex items-center gap-2">
        <span className="h-6 w-6 shrink-0 rounded-md border border-line" style={{ background: value || inherited }} aria-hidden />
        <input
          value={text}
          onChange={(e) => setText(e.target.value)}
          onBlur={() => {
            const t = text.trim();
            if (t === '' || HEX_COLOR.test(t)) onChange(t.toLowerCase());
            else setText(value);
          }}
          onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()}
          placeholder="#rrggbb"
          aria-label="Cor em hexadecimal"
          maxLength={7}
          className="lm-field h-7 w-24 px-2 font-mono text-[12px]"
        />
      </div>
    </div>
  );
}

type Patcher = (v: Partial<ChannelConfig>) => void;

/** Segurança do canal: Mute Safe, Recall Safe e grupos DCA. */
function SafetyTab({ ch, p }: { ch: ChannelConfig; p: Patcher }) {
  const safe = ch.safe ?? 0;
  const dca = ch.dca ?? 0;
  const dcas = useMixer((s) => s.state)!.mixer.dcas;
  return (
    <>
      <Card title="Mute Safe">
        <div className="flex items-center justify-between">
          <span className="text-[11.5px] font-semibold text-subtle">Proteger do mute</span>
          <Switch label="Mute Safe" on={!!ch.mute_safe} onChange={(v) => p({ mute_safe: v })} />
        </div>
        <p className="text-[11.5px] text-muted">Com isto ligado, o mute dos grupos DCA e o botão "Mutar todos" não calam este canal. O botão M do próprio canal continua valendo.</p>
      </Card>
      <Card title="Recall Safe">
        <p className="text-[11.5px] text-muted">Marque o que as cenas não podem mudar neste canal.</p>
        <div className="grid grid-cols-2 gap-x-3 gap-y-1">
          {SCOPE_CATEGORIES.map((c) => (
            <label key={c.bit} className="flex items-center gap-2 text-[12px] text-subtle">
              <input type="checkbox" className="accent-accent" checked={(safe & c.bit) !== 0} onChange={(e) => p({ safe: e.target.checked ? safe | c.bit : safe & ~c.bit })} />
              {c.name}
            </label>
          ))}
        </div>
      </Card>
      <Card title="Grupos DCA">
        <p className="text-[11.5px] text-muted">O fader e o mute do grupo movem este canal sem mexer no fader dele.</p>
        <div className="flex flex-wrap gap-1.5">
          {Array.from({ length: DCA_COUNT }, (_, i) => (
            <button
              key={i}
              type="button"
              aria-pressed={(dca & (1 << i)) !== 0}
              onClick={() => p({ dca: dca ^ (1 << i) })}
              title={dcas?.[i]?.name ?? `DCA ${i + 1}`}
              className={cx('h-7 min-w-9 rounded-md border px-2 font-mono text-[11px]', (dca & (1 << i)) !== 0 ? 'border-accent bg-accent/25 text-hi' : 'border-line text-muted hover:text-text')}
            >
              {i + 1}
            </button>
          ))}
        </div>
      </Card>
    </>
  );
}

/** Cadeia de processamento do canal, na ordem do sinal, com liga/desliga de cada módulo. */
function PluginsTab({ ch, p }: { ch: ChannelConfig; p: Patcher }) {
  const rows: { name: string; note: string; on: boolean | null; set?: (v: boolean) => void }[] = [
    { name: 'Entrada', note: `Ganho ${fmtDb(ch.trim_db)} dB${ch.polarity_invert ? ' · polaridade invertida' : ''}`, on: null },
    { name: 'Passa-altas', note: `${Math.round(ch.eq.high_pass_hz)} Hz`, on: ch.eq.high_pass_enabled, set: (v) => p({ eq: { ...ch.eq, high_pass_enabled: v } }) },
    { name: 'Gate', note: `Limiar ${fmtDb(ch.gate.threshold_db)} dB`, on: ch.gate.enabled, set: (v) => p({ gate: { ...ch.gate, enabled: v } }) },
    { name: 'Equalizador', note: `${ch.eq.bands.filter((b) => b.enabled).length} de ${ch.eq.bands.length} bandas ligadas`, on: ch.eq.enabled, set: (v) => p({ eq: { ...ch.eq, enabled: v } }) },
    { name: 'Compressor', note: `Razão ${ch.comp.ratio.toFixed(1)}:1 · limiar ${fmtDb(ch.comp.threshold_db)} dB`, on: ch.comp.enabled, set: (v) => p({ comp: { ...ch.comp, enabled: v } }) },
    { name: 'Fader, mute e pan', note: 'Sempre ativos', on: null },
  ];
  return (
    <>
      <Card title="Cadeia do canal">
        <ol className="flex flex-col divide-y divide-line/60">
          {rows.map((r, i) => (
            <li key={r.name} className="flex items-center gap-3 py-2">
              <span className="w-5 font-mono text-[11px] text-muted">{i + 1}</span>
              <span className="w-40 text-[13px] font-semibold text-text">{r.name}</span>
              <span className="min-w-0 flex-1 truncate text-[12px] text-muted">{r.note}</span>
              {r.set ? <Switch label={`${r.name} ligado`} on={!!r.on} onChange={r.set} /> : <span className="text-[11px] text-muted">fixo</span>}
            </li>
          ))}
        </ol>
        <p className="text-[11.5px] text-muted">Estes são os módulos do próprio Sona, processados no motor de tempo real. Plug-ins externos (VST, CLAP) não são carregados: rodar código de terceiros no caminho do áudio ao vivo pode travar o som.</p>
      </Card>
    </>
  );
}

/** Tags do canal: chips com × e campo para adicionar (sugere as já usadas). */
function TagEditor({ tags, all, onChange, disabled }: { tags: string[]; all: string[]; onChange: (t: string[]) => void; disabled?: boolean }) {
  const [text, setText] = useState('');
  const add = (raw: string) => {
    const t = normalizeTag(raw);
    if (!t || tags.some((x) => x.toLowerCase() === t.toLowerCase())) return setText('');
    onChange([...tags, t].slice(0, 6));
    setText('');
  };
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-1.5">
      {tags.map((t) => (
        <TagChip key={t} tag={t} onRemove={disabled ? undefined : () => onChange(tags.filter((x) => x !== t))} />
      ))}
      {!disabled && tags.length < 6 && (
        <>
          <input
            list="sona-tags"
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' || e.key === ',') {
                e.preventDefault();
                add(text);
              }
            }}
            onBlur={() => text && add(text)}
            placeholder="+ tag"
            aria-label="Adicionar tag"
            className="lm-field h-7 w-24 px-2 text-[12px]"
          />
          <datalist id="sona-tags">
            {all.filter((a) => !tags.includes(a)).map((a) => (
              <option key={a} value={a} />
            ))}
          </datalist>
        </>
      )}
    </div>
  );
}
