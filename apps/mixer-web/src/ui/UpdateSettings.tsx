import { useEffect, useState } from 'react';
import { checkUpdate, getUpdate, type UpdateStatus } from '../lib/update';
import { useMixer } from '../lib/store';
import { Btn, Card } from './kit';
import { restartToUpdate, useOnAir } from './UpdateBanner';

/** Configurações → Sobre: estado da atualização automática e "Verificar agora". */
export function UpdateSettings() {
  const [st, setSt] = useState<UpdateStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const toast = useMixer((s) => s.toast);
  const onAir = useOnAir();
  useEffect(() => {
    let alive = true;
    void getUpdate().then((s) => alive && setSt(s));
    return () => {
      alive = false;
    };
  }, []);
  if (!st) return null;
  const line = !st.enabled
    ? 'Desligada neste servidor (versão de desenvolvimento ou sem endereço de publicação).'
    : st.ready
      ? `Versão ${st.ready.version} baixada e conferida, pronta para instalar.`
      : st.error
        ? `Não consegui conferir agora: ${st.error}`
        : 'Você está na versão mais recente.';
  return (
    <Card title="Atualização automática">
      <p className="text-[12px] text-subtle">{line}</p>
      <p className="text-[11.5px] text-muted">
        O app confere ao abrir e a cada 6 horas, baixa em segundo plano e confere a integridade (sha256). Nunca reinicia sozinho: a atualização é instalada quando você escolher ou quando fechar o app.
      </p>
      <div className="flex flex-wrap gap-2">
        {st.enabled && (
          <Btn
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void checkUpdate().then((s) => {
                if (s) setSt(s);
                setBusy(false);
              });
            }}
          >
            {busy ? 'Conferindo…' : 'Verificar agora'}
          </Btn>
        )}
        {st.ready && st.can_install && (
          <Btn variant="primary" onClick={() => void restartToUpdate(onAir, toast)}>
            Reiniciar e atualizar
          </Btn>
        )}
      </div>
    </Card>
  );
}
