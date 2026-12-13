import { useMixer } from '../lib/store';
import type { ChannelConfig, Port, SourceMap } from '../lib/types';
import { cx } from './kit';

// Faixas fixas da lista de canais do motor (espelho de sona-server/src/audio/mod.rs).
const NET_BASE = 96;
const PLAYER_BASE = 112;

export interface SourceOption {
  key: string;
  label: string;
  value: SourceMap;
  group: string;
}

/** Grupo da fonte na lista: o aparelho (mesa, secundário), rede ou player. */
function groupOf(p: Port): string {
  if (p.index >= PLAYER_BASE) return 'Player multitrack';
  if (p.index >= NET_BASE) return 'Sona Bridge (rede)';
  return p.device || 'Entradas';
}

export function sourceKey(s: SourceMap): string {
  return s.kind === 'none' ? 'none' : s.kind === 'mono' ? `m:${s.input}` : `s:${s.left}:${s.right}`;
}

/** Opções de fonte do patch (mesa, secundários, rede e player), na ordem do Roteamento. */
export function buildSourceOptions(ins: Port[]): SourceOption[] {
  const sourceOptions: SourceOption[] = [{ key: 'none', label: '— sem fonte —', value: { kind: 'none' }, group: '' }];
  const present = ins.filter((p) => p.present);
  // Vaga de rede: mostra o número da vaga junto com o nome do bridge ligado nela.
  const netLabel = (i: number, name: string) => {
    const slot = Math.floor((i - NET_BASE) / 2) + 1;
    const plain = name.replace(/ [LR]$/, '');
    return plain === `Rede ${slot}` ? plain : `Rede ${slot} · ${plain}`;
  };
  const labelOf = (i: number, name: string) => (i >= NET_BASE && i < PLAYER_BASE ? netLabel(i, name) : name.replace(/ [LR]$/, ''));
  // Pares L/R primeiro (fontes estéreo), depois cada canal.
  for (const p of present) {
    const r = ins[p.index + 1];
    if (!r?.present) continue;
    if (p.name.endsWith(' L') && r.name.endsWith(' R'))
      sourceOptions.push({ key: `s:${p.index}:${r.index}`, label: `${labelOf(p.index, p.name)} (estéreo)`, value: { kind: 'stereo', left: p.index, right: r.index }, group: groupOf(p) });
    // Entradas da mesa (USB 1, USB 2…): pares ímpar/par, ex. "USB 33 + USB 34".
    else if (p.index < 64 && p.index % 2 === 0 && p.domain === r.domain)
      sourceOptions.push({ key: `s:${p.index}:${r.index}`, label: `${p.name} + ${r.name} (estéreo)`, value: { kind: 'stereo', left: p.index, right: r.index }, group: groupOf(p) });
  }
  for (const p of present)
    sourceOptions.push({
      key: `m:${p.index}`,
      label: p.index >= NET_BASE && p.index < PLAYER_BASE ? `${netLabel(p.index, p.name)} ${p.name.slice(-1)}` : p.name,
      value: { kind: 'mono', input: p.index },
      group: groupOf(p),
    });
  return sourceOptions;
}

/** Seleção da fonte (patch) de um canal. Usada no Roteamento, na faixa e no detalhe. */
export function SourceSelect({ ch, index, className, label }: { ch: ChannelConfig; index: number; className?: string; label?: string }) {
  const ins = useMixer((s) => s.state)!.io.inputs;
  const patch = useMixer((s) => s.patch);
  const options = buildSourceOptions(ins);
  const groups = [...new Set(options.map((o) => o.group).filter(Boolean))];
  const known = options.some((o) => o.key === sourceKey(ch.source));
  return (
    <select
      aria-label={label ?? `Fonte de ${ch.name}`}
      value={sourceKey(ch.source)}
      onChange={(e) => patch(`/channels/${index}`, { source: options.find((o) => o.key === e.target.value)!.value })}
      className={cx('lm-field h-7 px-1.5 text-[11.5px] disabled:opacity-60', className)}
    >
      {!known && <option value={sourceKey(ch.source)}>(entrada ausente)</option>}
      {options.filter((o) => !o.group).map((o) => (
        <option key={o.key} value={o.key}>
          {o.label}
        </option>
      ))}
      {groups.map((g) => (
        <optgroup key={g} label={g}>
          {options.filter((o) => o.group === g).map((o) => (
            <option key={o.key} value={o.key}>
              {o.label}
            </option>
          ))}
        </optgroup>
      ))}
    </select>
  );
}
