import { Headphones } from '@phosphor-icons/react';
import { useMixer } from '../lib/store';
import { cx } from './kit';

/** Fones: escolhe qual fone é o seu (o solo PFL só toca nele). */
export function MonitorsView() {
  const st = useMixer((s) => s.state);
  const mine = useMixer((s) => s.myMonitor);
  const setMine = useMixer((s) => s.setMyMonitor);
  const monitors = st?.mixer.buses.map((b, i) => ({ b, i })).filter((x) => x.b.kind === 'monitor') ?? [];
  return (
    <div className="min-h-0 flex-1 overflow-auto p-6">
      <h2 className="text-[16px] font-bold text-hi">Fones</h2>
      <p className="mb-4 mt-1 max-w-xl text-[12.5px] text-subtle">Escolha o seu fone. O solo (PFL) de cada canal toca só no fone escolhido aqui, nunca na transmissão nem no PA.</p>
      <ul className="flex max-w-xl flex-col gap-2">
        <li>
          <Row on={mine === null} label="Sem fone" hint="O solo não toca em lugar nenhum para você." onClick={() => setMine(null)} />
        </li>
        {monitors.map(({ b, i }) => (
          <li key={i}>
            <Row on={mine === i} label={b.name} hint={b.enabled ? 'Ligado' : 'Desligado'} onClick={() => setMine(i)} />
          </li>
        ))}
        {monitors.length === 0 && <li className="text-[12.5px] text-muted">Nenhum bus de fone configurado. Crie um em Roteamento.</li>}
      </ul>
    </div>
  );
}

function Row({ on, label, hint, onClick }: { on: boolean; label: string; hint: string; onClick: () => void }) {
  return (
    <button type="button" aria-pressed={on} onClick={onClick} className={cx('flex w-full items-center gap-3 rounded-[12px] border px-3.5 py-3 text-left transition', on ? 'border-accent bg-accent/15' : 'border-line bg-panel-2 hover:border-line-hi')}>
      <Headphones size={18} weight="bold" className={on ? 'text-cyan' : 'text-subtle'} />
      <span className="flex-1 text-[13.5px] font-semibold text-hi">{label}</span>
      <span className="text-[11.5px] text-muted">{hint}</span>
    </button>
  );
}
