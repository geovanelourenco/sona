import { ArrowLeft, Cloud, CloudCheck, CloudWarning, Folder, FolderOpen, MusicNotes } from '@phosphor-icons/react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { driveApi, useDrive, type DriveBrowse, type DriveJob } from '../lib/gdrive';
import type { BrowseEntry, PlayerState } from '../lib/player';
import { useMixer } from '../lib/store';
import { Btn, cx } from './kit';

/** Navega no Google Drive e importa pastas multitrack (baixa e confere em segundo plano). */
export function DriveLibrary({ player }: { player: PlayerState }) {
  const toast = useMixer((s) => s.toast);
  const [waiting, setWaiting] = useState(false);
  const { status, refresh } = useDrive(waiting);
  const [stack, setStack] = useState<{ id: string; name: string }[]>([]);
  const [data, setData] = useState<DriveBrowse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const here = stack.length ? stack[stack.length - 1].id : 'root';
  const imported = new Set(player.songs.map((s) => s.source).filter(Boolean));
  const seen = useRef(new Set<number>());

  const load = useCallback(async (id: string) => {
    setLoading(true);
    try {
      setData(await driveApi.browse(id));
      setError(null);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (status?.connected) {
      setWaiting(false);
      void load(here);
    }
  }, [status?.connected, here, load]);

  // Avisa uma vez quando um download termina.
  useEffect(() => {
    for (const j of status?.jobs ?? []) {
      if ((j.state === 'pronto' || j.state === 'erro') && !seen.current.has(j.id)) {
        seen.current.add(j.id);
        if (j.state === 'pronto') toast('info', j.failed.length ? `“${j.name}” importada, mas não entrou: ${j.failed.map((f) => `${f.file} (${f.error})`).join('; ')}` : `“${j.name}” importada do Drive: ${j.total} faixas conferidas.`);
      }
    }
  }, [status?.jobs, toast]);

  const connect = async () => {
    try {
      const { url } = await driveApi.start();
      window.open(url, '_blank', 'noopener');
      setWaiting(true);
      setTimeout(() => setWaiting(false), 5 * 60_000);
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const doImport = async (folder: string, name: string) => {
    try {
      await driveApi.importFolder(folder, name);
      await refresh();
    } catch (e) {
      setError((e as Error).message);
    }
  };

  if (!status) return <p className="text-[12px] text-muted">Consultando o Google Drive…</p>;
  if (!status.configured)
    return (
      <p className="text-[12px] leading-snug text-muted">
        Para usar o Google Drive, cadastre o ID do cliente e o segredo em <b className="text-subtle">Configurações → Biblioteca e nuvem</b>.
      </p>
    );
  if (!status.connected)
    return (
      <div className="flex flex-col gap-2">
        <p className="text-[12px] leading-snug text-muted">O Sona só lê o Drive (nunca altera nem apaga). O login abre no navegador deste computador.</p>
        {error && <p role="alert" className="text-[11.5px] text-warn-light">{error}</p>}
        <Btn variant="primary" onClick={connect}>{waiting ? 'Aguardando o login no navegador…' : 'Conectar ao Google'}</Btn>
      </div>
    );

  const jobOf = (id: string): DriveJob | undefined => [...status.jobs].reverse().find((j) => j.folder === id);
  const row = (e: BrowseEntry) => {
    const job = jobOf(e.path);
    const running = job && (job.state === 'baixando' || job.state === 'conferindo');
    const isIn = imported.has(`gdrive:${e.path}`);
    return (
      <li key={e.path} className="flex h-8 items-center gap-1.5 rounded-md px-1 hover:bg-panel-2">
        {e.kind === 'dir' ? (
          <button type="button" onClick={() => setStack([...stack, { id: e.path, name: e.name }])} className="flex min-w-0 flex-1 items-center gap-1.5 text-left text-[12.5px] font-semibold text-text">
            {e.multitrack ? <FolderOpen size={14} weight="fill" className="shrink-0 text-accent-light" /> : <Folder size={14} weight="bold" className="shrink-0 text-subtle" />}
            <span className="truncate">{e.name}</span>
            {e.multitrack && <span className="shrink-0 font-mono text-[10.5px] text-muted">{e.audio} faixas</span>}
          </button>
        ) : (
          <span className="flex min-w-0 flex-1 items-center gap-1.5 text-[12px] text-muted">
            <MusicNotes size={13} weight="bold" className="shrink-0" />
            <span className="truncate">{e.name}</span>
          </span>
        )}
        {e.kind === 'dir' && e.multitrack && (
          <>
            {running ? (
              <span title={job.state === 'baixando' ? `Baixando ${job.done} de ${job.total}…` : 'Conferindo os arquivos…'} className="animate-pulse font-mono text-[10.5px] text-accent-light">
                {job.state === 'baixando' ? `${job.done}/${job.total}` : 'conferindo'}
              </span>
            ) : job?.state === 'erro' && !isIn ? (
              <button type="button" aria-label={`Tentar de novo: ${e.name}`} title={`${job.error}. Clique para tentar de novo.`} onClick={() => doImport(e.path, e.name)} className="text-live-light">
                <CloudWarning size={16} weight="fill" />
              </button>
            ) : isIn ? (
              <span title="Já está no Sona" className="text-ok-light"><CloudCheck size={16} weight="fill" /></span>
            ) : (
              <>
                <span title="Ainda não está no Sona" className="text-muted"><Cloud size={16} weight="regular" /></span>
                <Btn variant="secondary" className="h-6 px-2 text-[11px]" onClick={() => doImport(e.path, e.name)}>Importar</Btn>
              </>
            )}
          </>
        )}
      </li>
    );
  };

  return (
    <>
      <div className="flex items-center gap-1.5 text-[11.5px] text-subtle">
        <button type="button" aria-label="Voltar uma pasta" disabled={stack.length === 0} onClick={() => setStack(stack.slice(0, -1))} className="grid h-6 w-6 shrink-0 place-items-center rounded-md hover:bg-panel-2 disabled:opacity-30">
          <ArrowLeft size={13} weight="bold" />
        </button>
        <span className="min-w-0 flex-1 truncate font-mono" title={['Meu Drive', ...stack.map((s) => s.name)].join(' / ')}>{['Meu Drive', ...stack.map((s) => s.name)].join(' / ')}</span>
        {data?.multitrack && stack.length > 0 && !imported.has(`gdrive:${here}`) && !jobOf(here)?.state.match(/baixando|conferindo/) && (
          <Btn variant="secondary" className="h-6 px-2 text-[11px]" onClick={() => doImport(here, stack[stack.length - 1].name)}>Importar esta pasta</Btn>
        )}
      </div>
      {error && <p role="alert" className="text-[11.5px] text-warn-light">{error}</p>}
      <ul className={cx('flex max-h-72 flex-col overflow-auto', loading && 'opacity-60')}>
        {data?.entries.length === 0 && <li className="px-1 py-2 text-[12px] text-muted">Pasta vazia.</li>}
        {data?.entries.map(row)}
      </ul>
    </>
  );
}
