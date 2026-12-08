import { useCallback, useEffect, useState } from 'react';
import { tokenStore, useMixer } from '../lib/store';
import { Btn, Card } from './kit';

interface Backup {
  file: string;
  secs: number;
  bytes: number;
}
const auth = () => ({ Authorization: `Bearer ${tokenStore.get()}`, 'Content-Type': 'application/json' });

const when = (secs: number) => new Date(secs * 1000).toLocaleString('pt-BR', { dateStyle: 'short', timeStyle: 'short' });
const labelOf = (file: string) => file.replace(/^show-\d{12}-?/, '').replace(/\.json$/, '').replace(/-\d+$/, '') || 'sem nome';

/** Show: cópias do mix, das cenas e da ordem das cenas. */
export function ShowBackups() {
  const toast = useMixer((s) => s.toast);
  const [list, setList] = useState<Backup[] | null>(null);
  const [label, setLabel] = useState('');
  const [busy, setBusy] = useState(false);

  const call = useCallback(
    async (path: string, body?: unknown) => {
      setBusy(true);
      try {
        const r = await fetch(path, { method: body ? 'POST' : 'GET', headers: auth(), body: body ? JSON.stringify(body) : undefined });
        const j = await r.json().catch(() => ({}));
        if (!r.ok) {
          toast('error', j.error ?? 'Não consegui.');
          return false;
        }
        setList(j.backups ?? []);
        return true;
      } finally {
        setBusy(false);
      }
    },
    [toast],
  );
  useEffect(() => {
    void call('/api/show/backups');
  }, [call]);

  return (
    <div className="flex max-w-2xl flex-col gap-4 p-6">
      <h2 className="text-[16px] font-bold text-hi">Show</h2>
      <Card title="Guardar uma cópia">
        <p className="text-[12px] text-subtle">Guarda o mix, as cenas, a ordem delas e as músicas ligadas. As 30 cópias mais novas ficam no servidor.</p>
        <div className="flex gap-2">
          <input
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            maxLength={24}
            placeholder="Nome (opcional)"
            aria-label="Nome da cópia"
            className="lm-field h-8 flex-1 px-2 text-[12.5px]"
          />
          <Btn
            variant="primary"
            disabled={busy}
            onClick={async () => {
              if (await call('/api/show/backups', { label })) {
                setLabel('');
                toast('info', 'Cópia guardada.');
              }
            }}
          >
            Guardar cópia
          </Btn>
        </div>
      </Card>
      <Card title="Cópias guardadas">
        {list?.length === 0 && <p className="text-[12px] text-muted">Nenhuma cópia ainda.</p>}
        <ul className="flex flex-col divide-y divide-line/60">
          {list?.map((b) => (
            <li key={b.file} className="flex items-center gap-3 py-2">
              <div className="min-w-0 flex-1">
                <div className="truncate text-[13px] font-semibold text-text">{labelOf(b.file)}</div>
                <div className="text-[11.5px] text-muted">{when(b.secs)}</div>
              </div>
              <Btn
                disabled={busy}
                onClick={async () => {
                  if (!confirm('Voltar o mix e as cenas para esta cópia? O estado de agora é guardado antes, para você poder desfazer.')) return;
                  if (await call('/api/show/restore', { file: b.file })) toast('info', 'Show restaurado.');
                }}
              >
                Restaurar
              </Btn>
            </li>
          ))}
        </ul>
      </Card>
    </div>
  );
}
