import { GearSix, Headphones, SlidersHorizontal, Stack } from '@phosphor-icons/react';
import type { Icon } from '@phosphor-icons/react';
import type { View } from './Header';
import { cx } from './kit';

const ITEMS: { view: View; label: string; Icon: Icon }[] = [
  { view: 'mesa', label: 'Canais', Icon: SlidersHorizontal },
  { view: 'cenas', label: 'Cenas', Icon: Stack },
  { view: 'fones', label: 'Fones', Icon: Headphones },
];

/** Barra lateral universal: Canais, Cenas, Fones e, embaixo, Configurações. */
export function Sidebar({ view, setView }: { view: View; setView: (v: View) => void }) {
  const btn = (v: View, label: string, Icon: Icon, shown = label) => (
    <button
      key={v}
      type="button"
      aria-label={label}
      aria-current={view === v ? 'page' : undefined}
      title={label}
      onClick={() => setView(v)}
      className={cx('flex h-[52px] w-12 flex-col items-center justify-center gap-0.5 rounded-[11px] text-[10px] font-semibold transition', view === v ? 'bg-accent/20 text-hi' : 'text-subtle hover:bg-panel-2 hover:text-text')}
    >
      <Icon size={20} weight={view === v ? 'fill' : 'bold'} />
      {shown}
    </button>
  );
  return (
    <nav aria-label="Barra lateral" className="flex w-16 shrink-0 flex-col items-center gap-1 border-r border-line/70 bg-deep py-2.5">
      {ITEMS.map((i) => btn(i.view, i.label, i.Icon))}
      <span className="flex-1" />
      {btn('config', 'Configurações', GearSix, 'Ajustes')}
    </nav>
  );
}
