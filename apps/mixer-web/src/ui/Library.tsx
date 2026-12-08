import { ArrowLeft, Cloud, CloudCheck, CloudWarning, Folder, FolderOpen, MusicNotes, PencilSimple, X } from '@phosphor-icons/react';
import { useCallback, useEffect, useState } from 'react';
import { playerApi, type Browse, type BrowseEntry, type PlayerState } from '../lib/player';
import { useMixer } from '../lib/store';
import { DriveLibrary } from './DriveLibrary';
import { Btn, Card, cx } from './kit';

/** Biblioteca: navega nas pastas do computador, acha pastas multitrack e importa para o Sona. */
export function Library({ player, run }: { player: PlayerState; run: (p: Promise<unknown>) => void }) {
  const toast = useMixer((s) => s.toast);
  const roots = player.roots ?? [];
  const [path, setPath] = useState('');
  const [data, setData] = useState<Browse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [failed, setFailed] = useState<Record<string, string>>({});
  const [source, setSource] = useState<'local' | 'gdrive'>('local');
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState('');
  const imported = new Set(player.songs.map((s) => s.source).filter(Boolean));

  const load = useCallback(
    async (p: string) => {
      try {
        setData(await playerApi.browse(p));
        setError(null);
      } catch (e) {
        setError((e as Error).message);
      }
    },
    [],
  );
  useEffect(() => {
    load(path);
  }, [path, load, roots.join('|')]);

  const doImport = async (e: BrowseEntry) => {
    setBusy(e.path);
    setFailed(({ [e.path]: _, ...rest }) => rest);
    try {
      const r = await playerApi.importFolder(e.path);
      if (r.failed.length) toast('error', `${r.tracks} faixa(s) importada(s). Não entrou: ${r.failed.map((f) => `${f.file} (${f.error})`).join('; ')}`);
      else toast('info', `“${e.name}” importada: ${r.tracks} faixas conferidas.`);
    } catch (err) {
      setFailed((f) => ({ ...f, [e.path]: (err as Error).message }));
    } finally {
      setBusy(null);
    }
  };

  const saveRoots = (next: string[]) => run(playerApi.setRoots(next));

  return (
    <Card
      title="Biblioteca"
      right={
        source === 'local' ? (
          <Btn variant="ghost" aria-label="Editar pastas da biblioteca" onClick={() => setEditing(!editing)}>
            <PencilSimple size={13} weight="bold" /> Pastas
          </Btn>
        ) : undefined
      }
    >
      <div role="group" aria-label="Fonte" className="flex gap-1 rounded-lg bg-deep p-0.5 text-[11.5px] font-bold">
        {([['local', 'Este computador'], ['gdrive', 'Google Drive']] as const).map(([k, label]) => (
          <button key={k} type="button" aria-pressed={source === k} onClick={() => { setSource(k); setEditing(false); }} className={cx('flex-1 rounded-md px-2 py-1 text-center', source === k ? 'bg-surface text-hi' : 'text-muted hover:text-text')}>
            {label}
          </button>
        ))}
      </div>
      {source === 'gdrive' && <DriveLibrary player={player} />}
      {source === 'local' && editing && (
        <div className="flex flex-col gap-1.5 rounded-lg bg-bg/60 p-2">
          {roots.length === 0 && <p className="text-[11.5px] text-muted">Nenhuma pasta ainda. Digite o caminho de uma pasta com suas músicas (ex.: D:\Cultos).</p>}
          {roots.map((r) => (
            <div key={r} className="flex items-center gap-1.5 text-[11.5px] text-subtle">
              <span className="min-w-0 flex-1 truncate font-mono" title={r}>{r}</span>
              <button type="button" aria-label={`Tirar a pasta ${r}`} onClick={() => saveRoots(roots.filter((x) => x !== r))} className="text-muted hover:text-text"><X size={12} weight="bold" /></button>
            </div>
          ))}
          <form
            className="flex gap-1.5"
            onSubmit={(e) => {
              e.preventDefault();
              if (draft.trim()) {
                saveRoots([...roots, draft.trim()]);
                setDraft('');
              }
            }}
          >
            <input value={draft} onChange={(e) => setDraft(e.target.value)} placeholder="Caminho da pasta" aria-label="Caminho da pasta" className="lm-field h-8 min-w-0 flex-1 px-2 font-mono text-[11.5px]" />
            <Btn variant="secondary" type="submit" disabled={!draft.trim()}>Adicionar</Btn>
          </form>
        </div>
      )}
      {source !== 'local' ? null : !editing && roots.length === 0 ? (
        <p className="text-[12px] leading-snug text-muted">Escolha as pastas do computador onde estão as músicas (botão “Pastas”). O Sona só enxerga o que estiver nelas.</p>
      ) : !editing ? (
        <>
          <div className="flex items-center gap-1.5 text-[11.5px] text-subtle">
            <button type="button" aria-label="Voltar uma pasta" disabled={!data || data.path === ''} onClick={() => setPath(data?.parent ?? '')} className="grid h-6 w-6 shrink-0 place-items-center rounded-md hover:bg-panel-2 disabled:opacity-30">
              <ArrowLeft size={13} weight="bold" />
            </button>
            <span className="min-w-0 flex-1 truncate font-mono" title={data?.path || 'Pastas da biblioteca'}>{data?.path ? data.path : 'Pastas da biblioteca'}</span>
          </div>
          {error && <p role="alert" className="text-[11.5px] text-warn-light">{error}</p>}
          <ul className="flex max-h-72 flex-col overflow-auto">
            {data?.entries.length === 0 && <li className="px-1 py-2 text-[12px] text-muted">Pasta vazia.</li>}
            {data?.entries.map((e) => {
              const isIn = imported.has(e.path);
              const fail = failed[e.path];
              return (
                <li key={e.path} className="flex h-8 items-center gap-1.5 rounded-md px-1 hover:bg-panel-2">
                  {e.kind === 'dir' ? (
                    <button type="button" onClick={() => setPath(e.path)} className="flex min-w-0 flex-1 items-center gap-1.5 text-left text-[12.5px] font-semibold text-text">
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
                      {fail ? (
                        <button type="button" aria-label={`Tentar de novo: ${e.name}`} title={`${fail}. Clique para tentar de novo.`} onClick={() => doImport(e)} className="text-live-light">
                          <CloudWarning size={16} weight="fill" />
                        </button>
                      ) : isIn ? (
                        <span title="Já está no Sona" className="text-ok-light"><CloudCheck size={16} weight="fill" /></span>
                      ) : (
                        <span title={busy === e.path ? 'Importando e conferindo os arquivos…' : 'Ainda não está no Sona'} className={cx('text-muted', busy === e.path && 'animate-pulse text-accent-light')}><Cloud size={16} weight="regular" /></span>
                      )}
                      {!isIn && !fail && (
                        <Btn variant="secondary" className="h-6 px-2 text-[11px]" disabled={busy !== null} onClick={() => doImport(e)}>
                          {busy === e.path ? 'Importando…' : 'Importar'}
                        </Btn>
                      )}
                    </>
                  )}
                </li>
              );
            })}
          </ul>
        </>
      ) : null}
    </Card>
  );
}
