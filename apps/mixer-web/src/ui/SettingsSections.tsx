import { Cloud, X } from '@phosphor-icons/react';
import { useEffect, useState } from 'react';
import { driveApi, useDrive } from '../lib/gdrive';
import { playerApi } from '../lib/player';
import { useMixer } from '../lib/store';
import { getUiPrefs, setUiPrefs, ZOOMS } from '../lib/uiPrefs';
import { Btn, Card, cx, Switch } from './kit';

const Title = ({ children }: { children: string }) => <h2 className="mb-4 text-[16px] font-bold text-hi">{children}</h2>;
const seg = (on: boolean) => cx('h-8 flex-1 rounded-md text-[12px] font-bold', on ? 'bg-accent text-white' : 'text-subtle');

/** Pastas da biblioteca e a nuvem. */
export function LibrarySettings() {
  const player = useMixer((s) => s.player);
  const setPlayer = useMixer((s) => s.setPlayer);
  const toast = useMixer((s) => s.toast);
  const [draft, setDraft] = useState('');
  const roots = player?.roots ?? [];
  const save = async (next: string[]) => {
    try {
      await playerApi.setRoots(next);
      setPlayer(await playerApi.action('settings', {}));
    } catch (e) {
      toast('error', (e as Error).message);
    }
  };
  return (
    <div className="flex max-w-2xl flex-col gap-4 p-6">
      <Title>Biblioteca e nuvem</Title>
      <Card title="Pastas deste computador">
        <p className="text-[12px] text-subtle">A biblioteca do Player só enxerga o que está dentro destas pastas.</p>
        {roots.length === 0 && <p className="text-[11.5px] text-muted">Nenhuma pasta ainda.</p>}
        {roots.map((r) => (
          <div key={r} className="flex items-center gap-2 rounded-lg bg-black/30 px-2.5 py-1.5 font-mono text-[12px] text-text">
            <span className="min-w-0 flex-1 truncate">{r}</span>
            <button type="button" aria-label={`Tirar a pasta ${r}`} onClick={() => save(roots.filter((x) => x !== r))} className="text-muted hover:text-text">
              <X size={12} weight="bold" />
            </button>
          </div>
        ))}
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (draft.trim()) {
              void save([...roots, draft.trim()]);
              setDraft('');
            }
          }}
        >
          <input value={draft} onChange={(e) => setDraft(e.target.value)} placeholder="Caminho da pasta (ex.: D:\Cultos)" aria-label="Nova pasta" className="lm-field h-8 flex-1 px-2 text-[12.5px]" />
          <Btn type="submit" disabled={!draft.trim()}>Adicionar</Btn>
        </form>
      </Card>
      <DriveSettings />
    </div>
  );
}

/** Conexão com o Google Drive: credenciais do app (Google Cloud do usuário) e login. */
function DriveSettings() {
  const toast = useMixer((s) => s.toast);
  const [waiting, setWaiting] = useState(false);
  const { status, refresh } = useDrive(waiting);
  const [id, setId] = useState('');
  const [secret, setSecret] = useState('');
  const [edit, setEdit] = useState(false);
  useEffect(() => {
    if (status?.connected) setWaiting(false);
  }, [status?.connected]);
  const run = async (f: () => Promise<unknown>) => {
    try {
      await f();
      await refresh();
    } catch (e) {
      toast('error', (e as Error).message);
    }
  };
  const showForm = edit || (status && !status.configured);
  return (
    <Card title="Google Drive">
      <div className="flex items-center gap-2 text-[12.5px] text-subtle">
        <Cloud size={16} weight={status?.connected ? 'fill' : 'regular'} className={status?.connected ? 'text-ok-light' : undefined} />
        {status?.connected ? 'Conectado (somente leitura)' : status?.configured ? 'Credenciais salvas, falta entrar com a conta Google' : 'Não configurado'}
      </div>
      {showForm ? (
        <form
          className="flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void run(async () => {
              await driveApi.credentials(id, secret);
              setSecret('');
              setEdit(false);
            });
          }}
        >
          <input value={id} onChange={(e) => setId(e.target.value)} placeholder="ID do cliente (termina em .apps.googleusercontent.com)" aria-label="ID do cliente" autoComplete="off" className="lm-field h-8 px-2 font-mono text-[11.5px]" />
          <input value={secret} onChange={(e) => setSecret(e.target.value)} type="password" placeholder="Segredo do cliente" aria-label="Segredo do cliente" autoComplete="off" className="lm-field h-8 px-2 font-mono text-[11.5px]" />
          <div className="flex gap-2">
            <Btn type="submit" variant="primary" disabled={!id.trim() || !secret.trim()}>Salvar</Btn>
            {edit && <Btn onClick={() => setEdit(false)}>Cancelar</Btn>}
          </div>
          <p className="text-[11.5px] leading-snug text-muted">
            No Google Cloud Console: crie um projeto, ative a <i>Google Drive API</i> e crie uma credencial <i>ID do cliente OAuth</i> do tipo <i>App para computador</i>. Cole aqui o ID e o segredo. O Sona pede só a permissão de leitura e guarda isso apenas neste computador.
          </p>
        </form>
      ) : (
        <div className="flex flex-wrap gap-2">
          {!status?.connected && (
            <Btn
              variant="primary"
              onClick={() =>
                void run(async () => {
                  const { url } = await driveApi.start();
                  window.open(url, '_blank', 'noopener');
                  setWaiting(true);
                  setTimeout(() => setWaiting(false), 5 * 60_000);
                })
              }
            >
              {waiting ? 'Aguardando o login no navegador…' : 'Conectar ao Google'}
            </Btn>
          )}
          {status?.connected && <Btn onClick={() => void run(() => driveApi.disconnect())}>Desconectar</Btn>}
          <Btn onClick={() => { setId(status?.client_id ?? ''); setEdit(true); }}>Trocar credenciais</Btn>
        </div>
      )}
      <p className="text-[11.5px] text-muted">O login só funciona abrindo o Sona neste computador (endereço 127.0.0.1). Importar uma pasta baixa os arquivos para o Sona e confere cada um.</p>
    </Card>
  );
}

function WordEditor({ title, hint, words, onChange }: { title: string; hint: string; words: string[]; onChange: (w: string[]) => void }) {
  const [text, setText] = useState('');
  const add = () => {
    const w = text.trim().toLowerCase();
    if (w && !words.includes(w)) onChange([...words, w]);
    setText('');
  };
  return (
    <Card title={title}>
      <p className="text-[11.5px] text-muted">{hint}</p>
      <div className="flex flex-wrap gap-1.5">
        {words.map((w) => (
          <span key={w} className="inline-flex items-center gap-1 rounded-full border border-line bg-panel-2 px-2.5 py-0.5 text-[12px] text-text">
            {w}
            <button type="button" aria-label={`Tirar ${w}`} onClick={() => onChange(words.filter((x) => x !== w))} className="text-muted hover:text-text">
              <X size={10} weight="bold" />
            </button>
          </span>
        ))}
      </div>
      <form
        className="flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          add();
        }}
      >
        <input value={text} onChange={(e) => setText(e.target.value)} placeholder="Nova palavra" aria-label={`Nova palavra: ${title}`} className="lm-field h-8 flex-1 px-2 text-[12.5px]" />
        <Btn type="submit" disabled={!text.trim()}>Adicionar</Btn>
      </form>
    </Card>
  );
}

/** Player: saída padrão e reconhecimento de faixas pelo nome. */
export function PlayerSettings() {
  const player = useMixer((s) => s.player);
  const setPlayer = useMixer((s) => s.setPlayer);
  const toast = useMixer((s) => s.toast);
  if (!player) return <div className="p-6 text-subtle">Carregando…</div>;
  const set = async (patch: Record<string, unknown>) => {
    try {
      setPlayer(await playerApi.action('settings', patch));
    } catch (e) {
      toast('error', (e as Error).message);
    }
  };
  const split = player.mode === 'split';
  return (
    <div className="flex max-w-2xl flex-col gap-4 p-6">
      <Title>Player</Title>
      <Card title="Saída padrão das faixas">
        <div role="group" aria-label="Saída padrão" className="flex gap-1 rounded-lg bg-black/40 p-1">
          <button type="button" aria-pressed={!split} className={seg(!split)} onClick={() => set({ mode: 'simple' })}>Canal único (Player)</button>
          <button type="button" aria-pressed={split} className={seg(split)} onClick={() => set({ mode: 'split' })}>Um canal por faixa</button>
        </div>
        <p className="text-[11.5px] text-muted">Vale para as faixas em "Automático". Click e guia vão para os fones. Cada faixa pode escolher outro destino na tela do Player.</p>
      </Card>
      <Card title="Ao terminar a música">
        <div className="flex items-center justify-between">
          <span className="text-[12.5px] font-semibold text-subtle">Parar no fim de cada música</span>
          <Switch label="Parar no fim" on={player.stop_at_end ?? true} onChange={(v) => set({ stop_at_end: v })} />
        </div>
      </Card>
      <WordEditor
        title="Reconhecer click e guia pelo nome"
        hint="Arquivos com estas palavras no nome vão para os fones, não para a soma. Vale para arquivos novos; as músicas que já estão na biblioteca continuam como estão."
        words={player.cue_words ?? []}
        onChange={(w) => set({ cue_words: w })}
      />
      <WordEditor
        title="Faixas que não acompanham o tom"
        hint="Faixas com estas palavras no nome começam desligadas na troca de tom (dá para ligar uma a uma)."
        words={player.no_pitch_words ?? []}
        onChange={(w) => set({ no_pitch_words: w })}
      />
    </div>
  );
}

const SHORTCUTS: [string, string, string][] = [
  ['Espaço', 'Player', 'Tocar ou pausar'],
  ['← →', 'Player', 'Parte anterior ou próxima'],
  ['↑ ↓', 'Player', 'Música anterior ou próxima'],
  ['M', 'Player', 'Mute geral do Player'],
  ['[ ]', 'Player', 'Tom um semitom abaixo ou acima'],
  ['Enter', 'Campos de nome', 'Confirmar o nome'],
];

/** Atalhos de teclado (só leitura). */
export function ShortcutsSettings() {
  return (
    <div className="flex max-w-2xl flex-col gap-4 p-6">
      <Title>Atalhos</Title>
      <Card title="Teclado">
        <table className="w-full text-left text-[12.5px]">
          <tbody>
            {SHORTCUTS.map(([k, where, what]) => (
              <tr key={k + what} className="border-t border-line/50 first:border-0">
                <td className="w-28 py-1.5"><kbd className="rounded border border-line bg-panel-2 px-1.5 py-0.5 font-mono text-[11.5px] text-hi">{k}</kbd></td>
                <td className="w-36 py-1.5 text-muted">{where}</td>
                <td className="py-1.5 text-text">{what}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <p className="text-[11.5px] text-muted">Os atalhos do Player não valem enquanto você digita num campo.</p>
      </Card>
    </div>
  );
}

/** Interface: zoom e menu do botão direito. */
export function InterfaceSettings() {
  const [prefs, setPrefs] = useState(getUiPrefs());
  const change = (c: Parameters<typeof setUiPrefs>[0]) => setPrefs(setUiPrefs(c));
  return (
    <div className="flex max-w-2xl flex-col gap-4 p-6">
      <Title>Interface</Title>
      <Card title="Tamanho da interface">
        <div role="group" aria-label="Zoom" className="flex gap-1 rounded-lg bg-black/40 p-1">
          {ZOOMS.map((z) => (
            <button key={z} type="button" aria-pressed={prefs.zoom === z} className={seg(prefs.zoom === z)} onClick={() => change({ zoom: z })}>
              {z}%
            </button>
          ))}
        </div>
        <p className="text-[11.5px] text-muted">Vale só neste computador ou navegador.</p>
      </Card>
      <Card title="Botão direito">
        <div className="flex items-center justify-between gap-3">
          <div className="min-w-0">
            <div className="text-[12.5px] font-semibold text-text">Mostrar o menu do navegador</div>
            <div className="text-[11.5px] text-muted">Desligado: o app não mostra o menu de voltar, recarregar e inspecionar. Nos campos de texto e com texto selecionado, copiar e colar continuam funcionando.</div>
          </div>
          <Switch label="Menu do navegador" on={prefs.browserMenu} onChange={(v) => change({ browserMenu: v })} />
        </div>
      </Card>
    </div>
  );
}

/** Mesa (Ui24R): estado do aparelho principal. */
export function DeskSettings({ onOpenAudio }: { onOpenAudio: () => void }) {
  const engine = useMixer((s) => s.engine);
  const st = useMixer((s) => s.state);
  const primary = engine?.devices?.find((d) => d.role === 'principal');
  const inputs = st?.io.inputs.filter((p) => p.present && p.device !== 'Sona Bridge' && p.index < 64).length ?? 0;
  return (
    <div className="flex max-w-2xl flex-col gap-4 p-6">
      <Title>Mesa (Ui24R)</Title>
      <Card title="Aparelho principal">
        <div className="text-[13px] font-semibold text-text">{primary?.label || primary?.name || engine?.device || '–'}</div>
        <div className="text-[12px] text-subtle">
          {primary ? (primary.connected ? 'Conectado' : primary.error ?? 'Fora do ar') : 'Sem informação do aparelho'} · {inputs} entradas ativas
        </div>
        <p className="text-[11.5px] text-muted">
          Os canais seguem a numeração da mesa (mapa USB do manual da Ui24R). Ainda não foi conferido com a mesa real: veja o checklist. A escolha do dispositivo, a taxa e o bloco ficam em Áudio.
        </p>
        <div>
          <Btn onClick={onOpenAudio}>Abrir Áudio</Btn>
        </div>
      </Card>
    </div>
  );
}
