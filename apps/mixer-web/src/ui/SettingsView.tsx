import { useState } from 'react';
import { AudioSetup } from './AudioSetup';
import { ShowBackups } from './ShowBackups';
import { DeskSettings, InterfaceSettings, LibrarySettings, PlayerSettings, ShortcutsSettings } from './SettingsSections';
import { AccessSettings, VersionInfo } from './Settings';
import { cx } from './kit';

type Section = 'audio' | 'mesa' | 'biblioteca' | 'player' | 'show' | 'atalhos' | 'interface' | 'acesso' | 'sobre';
const NAV: [Section, string][] = [
  ['audio', 'Áudio'],
  ['mesa', 'Mesa (Ui24R)'],
  ['biblioteca', 'Biblioteca e nuvem'],
  ['player', 'Player'],
  ['show', 'Show'],
  ['atalhos', 'Atalhos'],
  ['interface', 'Interface'],
  ['acesso', 'Acesso'],
  ['sobre', 'Sobre'],
];

/** Configurações unificadas: áudio, acesso e versão num só lugar. */
export function SettingsView({ onAccessChanged }: { onAccessChanged: () => void }) {
  const [sec, setSec] = useState<Section>('audio');
  return (
    <div className="flex min-h-0 flex-1">
      <nav aria-label="Seções das configurações" className="flex w-56 shrink-0 flex-col gap-0.5 border-r border-line/70 bg-panel/40 p-2.5">
        <h2 className="px-2.5 pb-2 pt-1 text-[11px] font-bold uppercase tracking-[0.08em] text-muted">Configurações</h2>
        {NAV.map(([id, label]) => (
          <button
            key={id}
            type="button"
            aria-current={sec === id ? 'page' : undefined}
            onClick={() => setSec(id)}
            className={cx('h-9 rounded-lg px-2.5 text-left text-[13px] font-semibold transition', sec === id ? 'bg-accent/20 text-hi' : 'text-subtle hover:bg-panel-2 hover:text-text')}
          >
            {label}
          </button>
        ))}
      </nav>
      <div className="min-h-0 min-w-0 flex-1 overflow-auto">
        {sec === 'audio' && <AudioSetup />}
        {sec === 'mesa' && <DeskSettings onOpenAudio={() => setSec('audio')} />}
        {sec === 'biblioteca' && <LibrarySettings />}
        {sec === 'player' && <PlayerSettings />}
        {sec === 'show' && <ShowBackups />}
        {sec === 'atalhos' && <ShortcutsSettings />}
        {sec === 'interface' && <InterfaceSettings />}
        {sec === 'acesso' && (
          <div className="p-6">
            <h2 className="mb-4 text-[16px] font-bold text-hi">Acesso</h2>
            <AccessSettings onChanged={onAccessChanged} />
          </div>
        )}
        {sec === 'sobre' && (
          <div className="p-6">
            <h2 className="mb-4 text-[16px] font-bold text-hi">Sobre</h2>
            <VersionInfo />
          </div>
        )}
      </div>
    </div>
  );
}
