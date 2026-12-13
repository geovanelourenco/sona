import {
  ArrowDown,
  ArrowUp,
  Headphones,
  Pause,
  PencilSimple,
  Play,
  Plus,
  SkipBack,
  SkipForward,
  Stop,
  Trash,
  UploadSimple,
  X,
} from '@phosphor-icons/react';
import { useEffect, useRef, useState } from 'react';
import { fmtDb, fmtTime, isAudioFile, playerApi, shiftKey, transposes, type PlayerSong, type PlayerState, type PlayerTrack } from '../lib/player';
import { useMixer } from '../lib/store';
import { Library } from './Library';
import { Btn, Card, Switch, Toggle, cx } from './kit';

interface Upload {
  label: string;
  done: number;
  total: number;
  sent: number;
  bytes: number;
}

/** Pasta comum dos arquivos arrastados/escolhidos (vira o nome da música). */
function folderName(files: File[]): string | null {
  const p = (files[0] as File & { webkitRelativePath?: string }).webkitRelativePath;
  return p && p.includes('/') ? p.split('/')[0] : null;
}

/** Arquivos de uma pasta arrastada (DataTransfer com diretórios). */
async function filesFromDrop(dt: DataTransfer): Promise<{ files: File[]; folder: string | null }> {
  const items = Array.from(dt.items ?? []);
  const entries = items.map((i) => (i as DataTransferItem & { webkitGetAsEntry?: () => FileSystemEntry | null }).webkitGetAsEntry?.()).filter(Boolean) as FileSystemEntry[];
  if (!entries.length) return { files: Array.from(dt.files), folder: null };
  const out: File[] = [];
  let folder: string | null = null;
  const walk = async (e: FileSystemEntry): Promise<void> => {
    if (e.isFile) {
      out.push(await new Promise<File>((res, rej) => (e as FileSystemFileEntry).file(res, rej)));
    } else if (e.isDirectory) {
      const reader = (e as FileSystemDirectoryEntry).createReader();
      for (;;) {
        const batch = await new Promise<FileSystemEntry[]>((res, rej) => reader.readEntries(res, rej));
        if (!batch.length) break;
        for (const c of batch) await walk(c);
      }
    }
  };
  if (entries.length === 1 && entries[0].isDirectory) folder = entries[0].name;
  for (const e of entries) await walk(e);
  return { files: out, folder };
}

export function Player() {
  const player = useMixer((s) => s.player);
  const setPlayer = useMixer((s) => s.setPlayer);
  const toast = useMixer((s) => s.toast);
  const [upload, setUpload] = useState<Upload | null>(null);

  if (!player) return <div className="grid flex-1 place-items-center text-subtle">Carregando o player…</div>;

  const run = async (p: Promise<unknown>) => {
    try {
      const r = await p;
      if (r && typeof r === 'object' && 'songs' in r) setPlayer(r as PlayerState);
    } catch (e) {
      toast('error', (e as Error).message);
    }
  };

  const sendFiles = async (songId: string, list: File[], label: string) => {
    const files = list.filter((f) => isAudioFile(f.name));
    const skipped = list.length - files.length;
    if (!files.length) return toast('error', 'Nenhum arquivo de áudio (WAV, AIFF, FLAC ou MP3).');
    const bytes = files.reduce((a, f) => a + f.size, 0);
    let base = 0;
    setUpload({ label, done: 0, total: files.length, sent: 0, bytes });
    const errors: string[] = [];
    for (const [i, f] of files.entries()) {
      try {
        await playerApi.upload(songId, f, (s) => setUpload({ label, done: i, total: files.length, sent: base + s, bytes }));
      } catch (e) {
        errors.push((e as Error).message);
      }
      base += f.size;
      setUpload({ label, done: i + 1, total: files.length, sent: base, bytes });
    }
    setUpload(null);
    if (errors.length) toast('error', errors[0] + (errors.length > 1 ? ` (+${errors.length - 1})` : ''));
    else toast('info', `${files.length} faixa(s) em “${label}”.${skipped ? ` ${skipped} arquivo(s) ignorado(s).` : ''}`);
  };

  const newSong = async (files: File[], folder: string | null) => {
    const suggested = folder ?? folderName(files) ?? 'Nova música';
    const name = prompt('Nome da música', suggested);
    if (!name) return;
    try {
      const { id } = await playerApi.create(name);
      await sendFiles(id, files, name);
    } catch (e) {
      toast('error', (e as Error).message);
    }
  };

  const song = player.songs.find((s) => s.id === player.current) ?? null;
  usePlayerShortcuts(player, song, run);

  return (
    <div className="flex min-h-0 flex-1 flex-wrap content-start items-start gap-4 overflow-auto p-4">
      <aside className="flex w-full flex-col gap-3 lg:w-[280px]">
        <Setlist player={player} run={run} />
        <Library player={player} run={run} />
        <DropZone onFiles={newSong} upload={upload} />
      </aside>
      <main className="flex min-w-0 flex-[999_1_560px] flex-col gap-4">
        {song ? (
          <>
            <Transport player={player} song={song} run={run} onAdd={(files) => sendFiles(song.id, files, song.name)} />
            <Sections song={song} run={run} />
            <Tracks player={player} song={song} run={run} />
          </>
        ) : (
          <Card title="Player multitrack">
            <p className="text-[13px] leading-relaxed text-subtle">
              Carregue as faixas separadas de uma música (WAV, AIFF, FLAC ou MP3). Elas ficam guardadas neste computador e tocam pela mesa do Sona: somadas num canal “Player” ou cada uma no seu canal. Click e guia vão só para o fone.
            </p>
          </Card>
        )}
      </main>
      <aside className="flex w-full flex-col gap-3 lg:w-[300px]">
        <DeskSummary player={player} song={song} />
        <Card title="Volume geral do player">
          <GainSlider label="Volume geral do player" value={player.master_db} onCommit={(v) => run(playerApi.action('settings', { master_db: v }))} />
        </Card>
        {player.errors.length > 0 && (
          <Card title="Faixas com problema">
            {player.errors.map((e) => (
              <p key={e} className="text-[12px] text-warn-light">{e}</p>
            ))}
          </Card>
        )}
      </aside>
    </div>
  );
}

function Setlist({ player, run }: { player: PlayerState; run: (p: Promise<unknown>) => void }) {
  const ids = player.songs.map((s) => s.id);
  const move = (i: number, d: number) => {
    const next = [...ids];
    const [x] = next.splice(i, 1);
    next.splice(i + d, 0, x);
    run(playerApi.action('reorder', { ids: next }));
  };
  return (
    <Card title="Repertório" right={<span className="font-mono text-[11px] text-muted">{player.songs.length} músicas</span>}>
      {player.songs.length === 0 && <p className="text-[12px] text-muted">Nenhuma música ainda.</p>}
      <ol className="flex flex-col gap-1.5">
        {player.songs.map((s, i) => {
          const cur = s.id === player.current;
          return (
            <li key={s.id} className={cx('group flex items-center gap-1 rounded-[10px] border', cur ? 'border-accent bg-accent/15' : 'border-line bg-panel-2')}>
              <button type="button" onClick={() => run(playerApi.action('load', { id: s.id }))} aria-current={cur} className="flex min-h-12 min-w-0 flex-1 items-center gap-2.5 px-2.5 py-1.5 text-left">
                <span className="w-4 font-mono text-[11px] text-muted">{i + 1}</span>
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate text-[13px] font-bold text-text">{s.name}</span>
                  <span className="text-[11px] text-muted">
                    {[s.bpm ? `${s.bpm} BPM` : null, s.key || null, `${s.tracks.length} ${s.tracks.length === 1 ? 'faixa' : 'faixas'}`].filter(Boolean).join(' · ')}
                  </span>
                </span>
                <span className="font-mono text-[11px] text-subtle">{fmtTime(s.seconds)}</span>
              </button>
              <span className="flex flex-col pr-1 opacity-60 group-hover:opacity-100">
                <button type="button" aria-label={`Subir ${s.name}`} disabled={i === 0} onClick={() => move(i, -1)} className="grid h-5 w-6 place-items-center text-subtle hover:text-text disabled:opacity-30">
                  <ArrowUp size={12} weight="bold" />
                </button>
                <button type="button" aria-label={`Descer ${s.name}`} disabled={i === ids.length - 1} onClick={() => move(i, 1)} className="grid h-5 w-6 place-items-center text-subtle hover:text-text disabled:opacity-30">
                  <ArrowDown size={12} weight="bold" />
                </button>
              </span>
            </li>
          );
        })}
      </ol>
      <label className="flex items-center gap-2 pt-1 text-[12px] text-subtle">
        <Switch label="Parar no fim de cada música" on={player.stop_at_end} onChange={(v) => run(playerApi.action('settings', { stop_at_end: v }))} />
        Parar no fim de cada música
      </label>
    </Card>
  );
}

function DropZone({ onFiles, upload }: { onFiles: (files: File[], folder: string | null) => void; upload: Upload | null }) {
  const [over, setOver] = useState(false);
  const filesRef = useRef<HTMLInputElement>(null);
  const dirRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    dirRef.current?.setAttribute('webkitdirectory', '');
  }, []);
  const pick = (e: React.ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(e.target.files ?? []);
    e.target.value = '';
    if (files.length) onFiles(files, null);
  };
  if (upload) {
    const pct = upload.bytes ? Math.round((upload.sent / upload.bytes) * 100) : 0;
    return (
      <div className="flex flex-col gap-2 rounded-[14px] border border-accent/60 bg-accent/10 p-4" role="status">
        <span className="text-[13px] font-bold text-text">Enviando “{upload.label}”</span>
        <div className="h-2 overflow-hidden rounded-full bg-deep">
          <div className="h-full bg-accent transition-[width]" style={{ width: `${pct}%` }} />
        </div>
        <span className="font-mono text-[11.5px] text-subtle">
          {upload.done}/{upload.total} faixas · {pct}% · {(upload.bytes / 1e6).toFixed(0)} MB
        </span>
      </div>
    );
  }
  return (
    <div
      onDragOver={(e) => {
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={() => setOver(false)}
      onDrop={async (e) => {
        e.preventDefault();
        setOver(false);
        const { files, folder } = await filesFromDrop(e.dataTransfer);
        if (files.length) onFiles(files, folder);
      }}
      className={cx('flex flex-col items-center gap-2 rounded-[14px] border-[1.5px] border-dashed p-4 text-center transition', over ? 'border-accent bg-accent/10' : 'border-line-hi')}
    >
      <UploadSimple size={26} weight="bold" className="text-accent-light" />
      <span className="text-[13px] font-bold text-text">Nova música</span>
      <span className="text-[12px] leading-snug text-subtle">Arraste a pasta da música ou os arquivos das faixas. Eles vão para o computador do Sona e ficam guardados.</span>
      <div className="mt-1 flex flex-wrap justify-center gap-2">
        <Btn onClick={() => dirRef.current?.click()}>Escolher pasta</Btn>
        <Btn onClick={() => filesRef.current?.click()}>Escolher arquivos</Btn>
      </div>
      <input ref={filesRef} type="file" multiple accept=".wav,.wave,.aif,.aiff,.flac,.mp3,audio/*" className="hidden" onChange={pick} />
      <input ref={dirRef} type="file" multiple className="hidden" onChange={pick} />
    </div>
  );
}

function Transport({ player, song, run, onAdd }: { player: PlayerState; song: PlayerSong; run: (p: Promise<unknown>) => void; onAdd: (f: File[]) => void }) {
  const tick = useMixer((s) => s.playerTick);
  const playing = tick?.playing ?? player.playing;
  const pos = tick && (tick.playing || !player.playing) ? tick.position : player.position;
  const dur = song.seconds || 1;
  const addRef = useRef<HTMLInputElement>(null);
  const edit = () => {
    const name = prompt('Nome da música', song.name);
    if (name === null) return;
    const bpm = prompt('BPM (deixe vazio se não souber)', song.bpm ? String(song.bpm) : '');
    if (bpm === null) return;
    const key = prompt('Tom (ex.: Sol, Ré#m)', song.key);
    if (key === null) return;
    run(playerApi.update(song.id, { name, bpm: bpm.trim() ? Number(bpm.replace(',', '.')) : null, key }));
  };
  const del = () => {
    if (confirm(`Apagar “${song.name}” e os arquivos dela deste computador?`)) run(playerApi.remove(song.id));
  };
  const iconBtn = 'grid h-11 w-11 place-items-center rounded-xl border border-line bg-panel-2 text-text hover:border-line-hi disabled:opacity-40';
  return (
    <Card title="Tocando agora" right={
      <span className="flex gap-1">
        <Btn variant="ghost" onClick={() => addRef.current?.click()}><Plus size={14} weight="bold" /> Faixas</Btn>
        <Btn variant="ghost" onClick={edit}><PencilSimple size={14} weight="bold" /> Editar</Btn>
        <Btn variant="ghost" onClick={del} aria-label="Apagar música"><Trash size={14} weight="bold" /></Btn>
        <input ref={addRef} type="file" multiple accept=".wav,.wave,.aif,.aiff,.flac,.mp3,audio/*" className="hidden" onChange={(e) => {
          const f = Array.from(e.target.files ?? []);
          e.target.value = '';
          if (f.length) onAdd(f);
        }} />
      </span>
    }>
      <div className="flex flex-wrap items-end gap-4">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <h1 className="truncate text-[24px] font-extrabold tracking-tight text-hi">{song.name}</h1>
          <span className="text-[12.5px] text-subtle">
            {[song.bpm ? `${song.bpm} BPM` : null, song.key || null, `${song.tracks.length} ${song.tracks.length === 1 ? 'faixa' : 'faixas'}`].filter(Boolean).join(' · ')}
          </span>
        </div>
        <div className="flex items-center gap-2">
          <button type="button" aria-label="Música anterior" className={iconBtn} onClick={() => run(playerApi.action('prev'))}>
            <SkipBack size={18} weight="fill" />
          </button>
          <button
            type="button"
            aria-label={playing ? 'Pausar' : 'Tocar'}
            disabled={!song.tracks.length}
            onClick={() => run(playerApi.action(playing ? 'pause' : 'play'))}
            className="grid h-14 w-14 place-items-center rounded-2xl bg-accent-strong text-white shadow-[var(--shadow-primary)] hover:brightness-110 disabled:opacity-40"
          >
            {playing ? <Pause size={24} weight="fill" /> : <Play size={24} weight="fill" />}
          </button>
          <button type="button" aria-label="Parar e voltar ao início" className={iconBtn} onClick={() => run(playerApi.action('stop'))}>
            <Stop size={16} weight="fill" />
          </button>
          <button type="button" aria-label="Próxima música" className={iconBtn} onClick={() => run(playerApi.action('next'))}>
            <SkipForward size={18} weight="fill" />
          </button>
        </div>
      </div>
      <button
        type="button"
        aria-label={`Posição ${fmtTime(pos)} de ${fmtTime(dur)}. Clique para pular.`}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          run(playerApi.action('seek', { seconds: ((e.clientX - r.left) / r.width) * dur }));
        }}
        className="relative mt-1 h-12 w-full overflow-hidden rounded-[10px] border border-line bg-deep"
      >
        <span className="absolute inset-y-0 left-0 bg-accent/20" style={{ width: `${Math.min(100, (pos / dur) * 100)}%` }} />
        <span className="absolute inset-y-0 w-0.5 bg-cyan" style={{ left: `${Math.min(100, (pos / dur) * 100)}%` }} />
      </button>
      <div className="flex justify-between font-mono text-[12px] text-subtle">
        <span className="text-text">{fmtTime(pos)}</span>
        <span>Clique na barra para pular</span>
        <span>{fmtTime(dur)}</span>
      </div>
      <KeyAndMute player={player} song={song} run={run} />
    </Card>
  );
}

/** Tom da música (−/+), preparo em andamento e mute geral do player. */
function KeyAndMute({ player, song, run }: { player: PlayerState; song: PlayerSong; run: (p: Promise<unknown>) => void }) {
  const shift = song.key_shift;
  const prep = player.prep.song === song.id && player.prep.shift === shift ? player.prep : null;
  const working = !!prep?.working;
  const set = (v: number) => run(playerApi.update(song.id, { key_shift: Math.max(-6, Math.min(6, v)) }));
  const label = shift === 0 ? 'Original' : `${shift > 0 ? '+' : '−'}${Math.abs(shift)} ${Math.abs(shift) === 1 ? 'semitom' : 'semitons'}`;
  const newKey = song.key ? shiftKey(song.key, shift) : '';
  const stepBtn = 'grid h-9 w-9 place-items-center rounded-lg border border-line bg-panel-2 text-[16px] font-bold text-text hover:border-line-hi disabled:opacity-40';
  return (
    <div className="mt-1 flex flex-wrap items-center gap-x-5 gap-y-2 border-t border-line/70 pt-3">
      <span role="group" aria-label="Tom da música" className="flex items-center gap-2">
        <span className="text-[11px] font-bold uppercase tracking-[0.08em] text-muted">Tom</span>
        <button type="button" aria-label="Descer meio tom" title="Descer um semitom ( [ )" className={stepBtn} disabled={shift <= -6} onClick={() => set(shift - 1)}>−</button>
        <span className="min-w-28 text-center">
          <span className={cx('block text-[13px] font-bold', shift === 0 ? 'text-subtle' : 'text-accent-text')}>{label}</span>
          {song.key && shift !== 0 && <span className="block text-[11px] text-muted">{song.key} → {newKey}</span>}
        </span>
        <button type="button" aria-label="Subir meio tom" title="Subir um semitom ( ] )" className={stepBtn} disabled={shift >= 6} onClick={() => set(shift + 1)}>+</button>
      </span>
      <button
        type="button"
        aria-pressed={player.master_mute}
        title="Mute geral do player (M)"
        onClick={() => run(playerApi.action('settings', { master_mute: !player.master_mute }))}
        className={cx('h-9 rounded-lg border px-3 text-[12.5px] font-bold', player.master_mute ? 'border-warn bg-warn text-deep' : 'border-line bg-panel-2 text-subtle hover:text-text')}
      >
        M · Mute geral
      </button>
      {working && (
        <span role="status" className="flex min-w-48 flex-1 items-center gap-2 text-[12px] text-accent-text">
          Preparando o tom… {Math.round((prep?.percent ?? 0) * 100)}%
          <span className="h-1.5 flex-1 overflow-hidden rounded-full bg-deep"><span className="block h-full bg-accent transition-[width]" style={{ width: `${Math.round((prep?.percent ?? 0) * 100)}%` }} /></span>
        </span>
      )}
      {!working && shift !== 0 && prep?.error && <span role="alert" className="text-[12px] text-warn-light">Não foi possível preparar o tom: {prep.error}</span>}
      {!working && shift !== 0 && !prep?.error && (
        <span className="flex items-center gap-2 text-[12px] text-muted">
          Pronto. Click, guia e faixas desmarcadas em T ficam no tom original.
          <button type="button" onClick={() => set(0)} className="font-semibold text-accent-text underline-offset-2 hover:underline">Voltar ao original</button>
        </span>
      )}
    </div>
  );
}

/** Partes da música: marcar, renomear e pular. */
function Sections({ song, run }: { song: PlayerSong; run: (p: Promise<unknown>) => void }) {
  const tick = useMixer((s) => s.playerTick);
  const pos = tick?.position ?? 0;
  const save = (list: { name: string; at: number }[]) => run(playerApi.update(song.id, { sections: list }));
  const add = () => {
    const name = prompt('Nome da parte (ex.: Refrão)', '');
    if (name?.trim()) save([...song.sections, { name: name.trim(), at: Math.round(pos * 10) / 10 }]);
  };
  const current = [...song.sections].reverse().find((x) => x.at <= pos + 0.05);
  return (
    <Card title="Partes" right={<Btn variant="ghost" onClick={add}><Plus size={14} weight="bold" /> Marcar aqui</Btn>}>
      {song.sections.length === 0 ? (
        <p className="text-[12px] text-muted">Sem partes. Toque até o ponto e use “Marcar aqui” (Intro, Verso, Refrão…). Com partes: ← volta ao começo da parte, → vai para a próxima.</p>
      ) : (
        <ul className="flex flex-wrap gap-1.5">
          {song.sections.map((x, i) => (
            <li key={`${x.at}-${i}`} className={cx('flex items-center rounded-lg border text-[12px]', current === x ? 'border-accent bg-accent/15' : 'border-line bg-panel-2')}>
              <button type="button" title={`Ir para ${x.name}`} onClick={() => run(playerApi.action('seek', { seconds: x.at }))} className="flex items-center gap-2 px-2.5 py-1.5 font-semibold text-text">
                {x.name}
                <span className="font-mono text-[11px] text-muted">{fmtTime(x.at)}</span>
              </button>
              <button type="button" aria-label={`Renomear ${x.name}`} onClick={() => { const n = prompt('Nome da parte', x.name); if (n?.trim()) save(song.sections.map((y, k) => (k === i ? { ...y, name: n.trim() } : y))); }} className="px-1.5 text-muted hover:text-text"><PencilSimple size={12} weight="bold" /></button>
              <button type="button" aria-label={`Apagar ${x.name}`} onClick={() => save(song.sections.filter((_, k) => k !== i))} className="pr-2 pl-0.5 text-muted hover:text-text"><X size={12} weight="bold" /></button>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

/** Atalhos do player: Espaço toca/pausa, ← → partes, ↑ ↓ músicas, M mute geral, [ ] tom. Nunca dentro de campos. */
function usePlayerShortcuts(player: PlayerState | null, song: PlayerSong | null, run: (p: Promise<unknown>) => void) {
  const ref = useRef({ player, song, run });
  ref.current = { player, song, run };
  useEffect(() => {
    const on = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (e.ctrlKey || e.metaKey || e.altKey || t?.closest('input, textarea, select, [contenteditable="true"], [role="listbox"]')) return;
      const { player: p, song: sg, run: r } = ref.current;
      if (!p || !sg) return;
      const pos = useMixer.getState().playerTick?.position ?? p.position;
      const playing = useMixer.getState().playerTick?.playing ?? p.playing;
      const act = (fn: () => void) => {
        e.preventDefault();
        fn();
      };
      switch (e.key) {
        case ' ':
          if (t?.closest('button')) return;
          return act(() => r(playerApi.action(playing ? 'pause' : 'play')));
        case 'ArrowLeft':
        case 'ArrowRight': {
          if (!sg.sections.length) return;
          const idx = sg.sections.map((x) => x.at).filter((a) => a <= pos + 0.05).length - 1;
          if (e.key === 'ArrowRight') {
            const next = sg.sections[idx + 1];
            return next && act(() => r(playerApi.action('seek', { seconds: next.at })));
          }
          // Voltar à parte: mais de 2 s depois do começo, volta ao começo dela; senão, à anterior.
          const cur = sg.sections[Math.max(idx, 0)];
          const target = idx >= 0 && pos - cur.at > 2 ? cur : sg.sections[Math.max(idx - 1, 0)];
          return act(() => r(playerApi.action('seek', { seconds: idx < 0 ? 0 : target.at })));
        }
        case 'ArrowUp':
          return act(() => r(playerApi.action('prev')));
        case 'ArrowDown':
          return act(() => r(playerApi.action('next')));
        case 'm':
        case 'M':
          return act(() => r(playerApi.action('settings', { master_mute: !p.master_mute })));
        case '[':
          return act(() => r(playerApi.update(sg.id, { key_shift: Math.max(-6, sg.key_shift - 1) })));
        case ']':
          return act(() => r(playerApi.update(sg.id, { key_shift: Math.min(6, sg.key_shift + 1) })));
      }
    };
    window.addEventListener('keydown', on);
    return () => window.removeEventListener('keydown', on);
  }, []);
}

/** Fader horizontal que manda o valor só ao soltar (e mostra enquanto arrasta). */
function GainSlider({ label, value, onCommit }: { label: string; value: number; onCommit: (v: number) => void }) {
  const [v, setV] = useState(value);
  const dragging = useRef(false);
  useEffect(() => {
    if (!dragging.current) setV(value);
  }, [value]);
  const commit = () => {
    dragging.current = false;
    if (v !== value) onCommit(v);
  };
  return (
    <span className="flex min-w-0 flex-1 items-center gap-2.5">
      <input
        type="range"
        aria-label={label}
        min={-60}
        max={10}
        step={0.5}
        value={v}
        onPointerDown={() => (dragging.current = true)}
        onChange={(e) => setV(Number(e.target.value))}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
        onDoubleClick={() => onCommit(0)}
        className="h-1.5 min-w-0 flex-1 cursor-pointer accent-accent"
      />
      <span className="w-14 text-right font-mono text-[11.5px] text-subtle">{fmtDb(v)}</span>
    </span>
  );
}

function TrackMeter({ k }: { k: number }) {
  const peak = useMixer((s) => s.playerTick?.peaks[k] ?? 0);
  const w = peak > 0 ? Math.max(4, Math.min(100, 100 + (20 * Math.log10(peak) * 100) / 60)) : 0;
  return (
    <span className="block h-2 w-16 overflow-hidden rounded-full bg-deep" aria-hidden="true">
      <span className={cx('block h-full rounded-full', peak >= 1 ? 'bg-live' : 'bg-ok')} style={{ width: `${w}%` }} />
    </span>
  );
}

function Tracks({ player, song, run }: { player: PlayerState; song: PlayerSong; run: (p: Promise<unknown>) => void }) {
  const split = player.mode === 'split';
  const set = (t: PlayerTrack, patch: Partial<PlayerTrack>) => run(playerApi.update(song.id, { tracks: [{ file: t.file, ...patch }] }));
  const rename = (t: PlayerTrack) => {
    const n = prompt('Nome da faixa', t.name);
    if (n) set(t, { name: n });
  };
  const seg = (on: boolean) => cx('h-8 rounded-lg px-3 text-[12.5px] font-bold transition', on ? 'bg-accent-strong text-white' : 'text-subtle hover:text-text');
  return (
    <Card
      title="Faixas"
      right={
        <span className="flex items-center gap-2">
          <span className="text-[12px] text-subtle">Saída padrão</span>
          <span role="group" aria-label="Saída padrão" className="flex rounded-[10px] border border-line bg-deep p-0.5">
            <button type="button" aria-pressed={!split} className={seg(!split)} onClick={() => run(playerApi.action('settings', { mode: 'simple' }))}>Canal único</button>
            <button type="button" aria-pressed={split} className={seg(split)} onClick={() => run(playerApi.action('settings', { mode: 'split' }))}>Faixa por canal</button>
          </span>
        </span>
      }
    >
      <p className="text-[12.5px] leading-relaxed text-subtle">
        {split ? (
          <>Cada faixa vira <b className="text-text">um canal da mesa do Sona</b> (“MT …”, tag multitrack), com EQ, compressor e envios próprios.</>
        ) : (
          <>As faixas são somadas aqui e entram na mesa do Sona como <b className="text-text">um canal estéreo, “Player”</b>.</>
        )}{' '}
        Automático: click, guia e contagem vão para os fones (“Click + guia”, que nunca toca na transmissão); as demais faixas vão para a saída padrão. Trocar a saída de uma faixa vale só para ela.
      </p>
      {song.tracks.length === 0 ? (
        <p className="py-4 text-center text-[13px] text-muted">Sem faixas. Use “+ Faixas” acima.</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full min-w-[640px] border-collapse text-left">
            <thead>
              <tr className="border-b border-line text-[11px] font-bold uppercase tracking-[0.06em] text-muted">
                <th className="py-2 pr-2 font-bold">Faixa</th>
                <th className="py-2 pr-2 font-bold">Sinal</th>
                <th className="py-2 pr-2 font-bold">Volume</th>
                <th className="py-2 pr-2 font-bold">M · S</th>
                <th className="py-2 pr-2 font-bold" title="Acompanha a troca de tom">T</th>
                <th className="py-2 pr-2 font-bold">Saída</th>
                <th className="py-2" />
              </tr>
            </thead>
            <tbody>
              {song.tracks.map((t, k) => (
                <tr key={t.file} className="border-b border-panel-2">
                  <td className="max-w-[180px] py-1.5 pr-2">
                    <button type="button" onClick={() => rename(t)} title={`${t.file} · ${t.channels > 1 ? 'estéreo' : 'mono'} · ${(t.sample_rate / 1000).toFixed(1).replace('.', ',')} kHz. Clique para renomear.`} className="flex max-w-full items-center gap-2 text-left">
                      <span className={cx('h-2 w-2 shrink-0 rounded-full', t.cue ? 'bg-cyan' : 'bg-accent-light')} />
                      <span className="truncate text-[13px] font-bold text-text">{t.name}</span>
                    </button>
                  </td>
                  <td className="py-1.5 pr-2"><TrackMeter k={k} /></td>
                  <td className="w-[38%] py-1.5 pr-2">
                    <GainSlider label={`Volume de ${t.name}`} value={t.gain_db} onCommit={(v) => set(t, { gain_db: v })} />
                  </td>
                  <td className="py-1.5 pr-2">
                    <span className="flex gap-1">
                      <Toggle tone="warn" on={t.mute} aria-label={`Silenciar ${t.name}`} onClick={() => set(t, { mute: !t.mute })} className="w-8">M</Toggle>
                      <Toggle tone="cyan" on={t.solo} aria-label={`Solo de ${t.name}`} onClick={() => set(t, { solo: !t.solo })} className="w-8">S</Toggle>
                    </span>
                  </td>
                  <td className="py-1.5 pr-2">
                    <button
                      type="button"
                      aria-pressed={transposes(t, player.no_pitch_words)}
                      disabled={t.cue || t.out === 'fones'}
                      title={t.cue || t.out === 'fones' ? `${t.name}: nunca é transposta` : `${transposes(t, player.no_pitch_words) ? 'Transpõe' : 'Não transpõe'} ${t.name} com o tom`}
                      onClick={() => set(t, { transpose: !transposes(t, player.no_pitch_words) })}
                      className={cx('h-7 w-7 rounded-md text-[13px] font-extrabold', t.cue || t.out === 'fones' ? 'cursor-not-allowed text-line-hi' : transposes(t, player.no_pitch_words) ? 'bg-accent-light text-deep' : 'border border-line bg-panel-2 text-muted hover:text-text')}
                    >
                      T
                    </button>
                  </td>
                  <td className="py-1.5 pr-2">
                    <OutputPicker track={t} mode={player.mode} onPick={(out) => set(t, { out })} />
                  </td>
                  <td className="py-1.5">
                    <button type="button" aria-label={`Tirar a faixa ${t.name}`} onClick={() => confirm(`Tirar “${t.name}” desta música?`) && run(playerApi.removeTrack(song.id, t.file))} className="grid h-7 w-7 place-items-center rounded-md text-muted hover:bg-panel-2 hover:text-text">
                      <X size={13} weight="bold" />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  );
}

const OUT_OPTIONS: { id: string; group: string; label: string }[] = [
  { id: '', group: '', label: 'Automático (por tipo da faixa)' },
  { id: 'fones', group: 'Fones', label: 'Click + guia (fones)' },
  { id: 'player', group: 'Player', label: 'Player (soma estéreo)' },
  { id: 'own', group: 'Player', label: 'Canal próprio para esta faixa' },
];

/** Saída da faixa: lista pesquisável. Em automático mostra para onde a faixa vai de fato. */
function OutputPicker({ track, mode, onPick }: { track: PlayerTrack; mode: 'simple' | 'split'; onPick: (out: string) => void }) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState('');
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: PointerEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    const scrolled = () => setOpen(false);
    window.addEventListener('pointerdown', close);
    window.addEventListener('scroll', scrolled, true);
    return () => {
      window.removeEventListener('pointerdown', close);
      window.removeEventListener('scroll', scrolled, true);
    };
  }, [open]);
  const effective = track.out || (track.cue ? 'fones' : mode === 'split' ? 'own' : 'player');
  const label = OUT_OPTIONS.find((o) => o.id === effective)?.label ?? effective;
  const list = OUT_OPTIONS.filter((o) => !q.trim() || o.label.toLowerCase().includes(q.trim().toLowerCase()));
  return (
    <div ref={box} className="relative">
      <button
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={`Saída de ${track.name}: ${label}`}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          // Posição fixa: a tabela rola e cortaria a lista. Abre para cima se faltar espaço embaixo.
          setPos({ top: r.bottom + 288 > window.innerHeight ? Math.max(8, r.top - 292) : r.bottom + 4, left: Math.max(8, Math.min(r.right - 256, window.innerWidth - 264)) });
          setQ('');
          setOpen(!open);
        }}
        className={cx('flex h-8 w-44 items-center gap-1.5 rounded-lg border px-2.5 text-left text-[12px] font-semibold', effective === 'fones' ? 'border-cyan/30 bg-cyan/10 text-cyan' : 'border-line bg-panel-2 text-text hover:border-line-hi')}
      >
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {!track.out && <span className="rounded bg-deep px-1 text-[9px] font-bold uppercase text-muted">auto</span>}
      </button>
      {open && pos && (
        <div role="listbox" aria-label="Saídas" style={{ position: 'fixed', top: pos.top, left: pos.left }} className="z-50 w-64 overflow-hidden rounded-[12px] border border-line bg-panel shadow-[var(--shadow-modal)]">
          <input autoFocus value={q} onChange={(e) => setQ(e.target.value)} placeholder="Buscar saída" aria-label="Buscar saída" className="h-9 w-full border-0 border-b border-line bg-transparent px-3 text-[12.5px] text-text outline-none" />
          <div className="max-h-56 overflow-auto p-1">
            {list.length === 0 && <p className="px-2 py-2 text-[12px] text-muted">Nenhuma saída com esse nome.</p>}
            {list.map((o, i) => (
              <div key={o.id}>
                {o.group && list[i - 1]?.group !== o.group && <div className="px-2 pb-0.5 pt-1.5 text-[10px] font-bold uppercase tracking-[0.08em] text-muted">{o.group}</div>}
                <button type="button" role="option" aria-selected={track.out === o.id} onClick={() => { onPick(o.id); setOpen(false); }} className={cx('block h-8 w-full rounded-md px-2.5 text-left text-[12.5px]', track.out === o.id ? 'bg-accent/20 font-bold text-hi' : 'font-semibold text-text hover:bg-panel-2')}>
                  {o.label}
                </button>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

function DeskSummary({ player, song }: { player: PlayerState; song: PlayerSong | null }) {
  const st = useMixer((s) => s.state);
  const chans = (st?.mixer.channels ?? []).filter((c) => c.tags?.includes('multitrack'));
  return (
    <Card title="Na mesa do Sona">
      {chans.length === 0 ? (
        <p className="text-[12px] text-muted">Os canais aparecem quando houver uma música.</p>
      ) : (
        <ul className="flex flex-col gap-1.5">
          {chans.map((c) => {
            const cue = c.name === 'Click + guia';
            return (
              <li key={c.name} className="flex items-center gap-2.5 rounded-[10px] border border-line bg-panel-2 px-2.5 py-2">
                <span className={cx('grid h-8 w-8 place-items-center rounded-lg text-[10.5px] font-extrabold', cue ? 'bg-cyan/15 text-cyan' : 'bg-accent/20 text-accent-text')}>
                  {cue ? <Headphones size={15} weight="bold" /> : c.source.kind === 'stereo' ? 'L R' : 'M'}
                </span>
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate text-[13px] font-bold">{c.name}</span>
                  <span className="text-[11px] text-muted">{cue ? 'Só fones · nunca na transmissão' : c.source.kind === 'stereo' ? 'Estéreo' : 'Mono'}</span>
                </span>
                <span className="font-mono text-[11.5px] text-subtle">{fmtDb(c.fader_db)}</span>
              </li>
            );
          })}
        </ul>
      )}
      {player.mode === 'split' && song && (
        <p className="text-[11.5px] leading-snug text-muted">Ao trocar de música, cada canal “MT” passa a ser a faixa na mesma posição da música nova (ajustes ficam no canal).</p>
      )}
    </Card>
  );
}
