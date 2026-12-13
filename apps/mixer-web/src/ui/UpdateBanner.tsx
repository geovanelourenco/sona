import { useEffect, useState } from 'react';
import { getUpdate, installUpdate, type UpdateStatus } from '../lib/update';
import { useMixer } from '../lib/store';

/** Há transmissão no ar? (bus de transmissão ligado, sem mute e com saída). */
export function useOnAir(): boolean {
  const buses = useMixer((s) => s.state?.mixer.buses);
  return !!buses?.some((b) => b.kind === 'broadcast' && b.enabled && !b.mute && b.outputs.length > 0);
}

/** Pede confirmação (com aviso de transmissão no ar) e reinicia para instalar. */
export async function restartToUpdate(onAir: boolean, toast: (kind: 'error' | 'info', text: string) => void) {
  const msg = onAir
    ? 'Há uma transmissão no ar. Reiniciar para atualizar interrompe o áudio por alguns segundos. Reiniciar mesmo assim?'
    : 'O Sona vai fechar, instalar a atualização e abrir de novo. Reiniciar agora?';
  if (!confirm(msg)) return;
  const err = await installUpdate();
  if (err) toast('error', err);
  else toast('info', 'Atualizando o Sona…');
}

/** Aviso de atualização pronta. Nunca reinicia sozinho: o operador escolhe a hora. */
export function UpdateBanner() {
  const [st, setSt] = useState<UpdateStatus | null>(null);
  const [hidden, setHidden] = useState<string | null>(null);
  const toast = useMixer((s) => s.toast);
  const onAir = useOnAir();
  useEffect(() => {
    let alive = true;
    const load = () => void getUpdate().then((s) => alive && setSt(s));
    load();
    const t = setInterval(load, 60_000);
    return () => {
      alive = false;
      clearInterval(t);
    };
  }, []);
  if (!st?.ready || hidden === st.ready.build) return null;
  return (
    <div role="status" className="flex shrink-0 flex-wrap items-center gap-2 border-b border-accent/30 bg-accent/10 px-4 py-1.5 text-[12px] font-semibold text-accent-text">
      <span>
        Nova versão do Sona pronta ({st.ready.version}).{' '}
        {st.can_install ? 'Ela também é instalada quando você fechar o app.' : 'Ela é instalada no computador do servidor, quando o app for fechado.'}
      </span>
      {st.can_install && (
        <button type="button" onClick={() => void restartToUpdate(onAir, toast)} className="lm-primary h-6 rounded-md px-2.5 text-[11.5px] font-bold">
          Reiniciar e atualizar
        </button>
      )}
      <button type="button" onClick={() => setHidden(st.ready!.build)} className="h-6 rounded-md border border-accent/40 px-2 hover:bg-accent/15">
        Depois
      </button>
    </div>
  );
}
