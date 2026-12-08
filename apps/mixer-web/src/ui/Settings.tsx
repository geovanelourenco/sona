import { Globe, LockSimple } from '@phosphor-icons/react';
import { useEffect, useState } from 'react';
import { getAccess, updateAccess, type Access } from '../lib/access';
import { useMixer } from '../lib/store';
import { NewPassword } from './PasswordField';
import { Btn, cx } from './kit';

type Editing = 'remote' | 'app' | null;

/** Configurações de acesso: acesso remoto e senha do app. */
export function AccessSettings({ onChanged }: { onChanged?: () => void }) {
  const toast = useMixer((s) => s.toast);
  const [acc, setAcc] = useState<Access | null>(null);
  const [editing, setEditing] = useState<Editing>(null);
  const [pw, setPw] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = () => getAccess().then(setAcc).catch(() => {});
  useEffect(() => {
    reload();
  }, []);

  const save = async (change: Parameters<typeof updateAccess>[0], msg: string) => {
    setBusy(true);
    try {
      await updateAccess(change);
      toast('info', msg);
      setEditing(null);
      setPw(null);
      await reload();
      onChanged?.();
    } catch (e) {
      toast('error', (e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const editor = (which: Exclude<Editing, null>) =>
    editing === which && (
      <form
        className="flex flex-col gap-2 rounded-lg bg-bg/60 p-3"
        onSubmit={(e) => {
          e.preventDefault();
          if (!pw) return;
          if (which === 'remote') save({ remote_password: pw }, acc?.remote_enabled ? 'Senha remota trocada. Quem entrou com a antiga precisa entrar de novo.' : 'Acesso remoto ligado.');
          else save({ app_password: pw }, 'Senha do app salva.');
        }}
      >
        <NewPassword label={which === 'remote' ? 'Nova senha de acesso remoto' : 'Nova senha do app'} onChange={setPw} autoFocus />
        <div className="flex justify-end gap-2">
          <Btn variant="ghost" onClick={() => setEditing(null)}>Cancelar</Btn>
          <Btn variant="primary" type="submit" disabled={!pw || busy}>Salvar</Btn>
        </div>
      </form>
    );

  return (
    <div className="flex max-w-xl flex-col gap-4">
        <section className="flex flex-col gap-3 rounded-[14px] border border-line bg-panel-2/60 p-4">
          <div className="flex items-center gap-3">
            <Globe size={20} weight="bold" className="shrink-0 text-cyan" />
            <h3 className="flex-1 text-[13.5px] font-bold text-hi">Acesso de outros computadores</h3>
            <span className={cx('rounded-full px-2 py-0.5 text-[11px] font-bold', acc?.remote_enabled ? 'bg-ok/15 text-ok-light' : 'bg-panel text-muted')}>{acc?.remote_enabled ? 'LIGADO' : 'DESLIGADO'}</span>
          </div>
          {acc?.remote_enabled ? (
            <>
              <p className="text-[12px] text-subtle">Na rede da igreja, abra um destes endereços e entre com a senha de acesso remoto:</p>
              {acc.lan_urls.length ? (
                acc.lan_urls.map((u) => <input key={u} readOnly value={u} aria-label="Endereço na rede" onFocus={(e) => e.target.select()} className="lm-field h-9 px-3 font-mono text-[12.5px] text-hi" />)
              ) : (
                <p className="text-[12px] text-warn-light">Este computador não está numa rede agora.</p>
              )}
            </>
          ) : (
            <p className="text-[12px] text-subtle">Só este computador acessa o console. Crie uma senha para liberar notebooks e tablets da rede.</p>
          )}
          {acc?.local === false && <p className="text-[11.5px] text-muted">Você está num acesso remoto. Se desligar o acesso remoto, esta tela também sai.</p>}
          {editor('remote')}
          {editing !== 'remote' && (
            <div className="flex justify-end gap-2">
              {acc?.remote_enabled && (
                <Btn variant="ghost" disabled={busy} onClick={() => confirm('Desligar o acesso remoto? Todos os computadores da rede saem do console. O áudio continua.') && save({ remote_password: null }, 'Acesso remoto desligado.')}>
                  Desligar
                </Btn>
              )}
              <Btn variant={acc?.remote_enabled ? 'secondary' : 'primary'} onClick={() => setEditing('remote')}>
                {acc?.remote_enabled ? 'Trocar senha' : 'Ligar com senha'}
              </Btn>
            </div>
          )}
        </section>

        <section className="flex flex-col gap-3 rounded-[14px] border border-line bg-panel-2/60 p-4">
          <div className="flex items-center gap-3">
            <LockSimple size={20} weight="bold" className="shrink-0 text-accent-text" />
            <h3 className="flex-1 text-[13.5px] font-bold text-hi">Senha neste computador</h3>
            <span className={cx('rounded-full px-2 py-0.5 text-[11px] font-bold', acc?.app_password ? 'bg-ok/15 text-ok-light' : 'bg-panel text-muted')}>{acc?.app_password ? 'COM SENHA' : 'SEM SENHA'}</span>
          </div>
          <p className="text-[12px] text-subtle">{acc?.app_password ? 'O console pede a senha do app para abrir no computador do servidor.' : 'O console abre direto no computador do servidor.'}</p>
          {editor('app')}
          {editing !== 'app' && (
            <div className="flex justify-end gap-2">
              {acc?.app_password && (
                <Btn variant="ghost" disabled={busy} onClick={() => confirm('Tirar a senha deste computador?') && save({ app_password: null }, 'Senha do app removida.')}>
                  Remover
                </Btn>
              )}
              <Btn variant={acc?.app_password ? 'secondary' : 'primary'} onClick={() => setEditing('app')}>
                {acc?.app_password ? 'Trocar senha' : 'Criar senha'}
              </Btn>
            </div>
          )}
        </section>

        <p className="text-[11px] leading-relaxed text-muted">
          Esqueceu uma senha? No computador do servidor: <code className="font-mono text-subtle">sona-server password --app --clear</code> ou <code className="font-mono text-subtle">--remote --clear</code>.
        </p>
    </div>
  );
}

const short = (b: string) => (b === 'dev' ? 'dev' : b.slice(0, 7));

/** Versão do servidor e da tela; avisa se forem builds diferentes. */
export function VersionInfo() {
  const server = useMixer((s) => s.server);
  const same = !server || server.build === __SONA_BUILD__;
  return (
    <p className="font-mono text-[11px] text-muted">
      Sona {server?.version ?? '?'} · servidor {short(server?.build ?? '?')} · tela {short(__SONA_BUILD__)}
      {!same && <span className="block font-sans text-warn-light">A tela é de outra versão. Recarregue com Ctrl + Shift + R.</span>}
    </p>
  );
}
