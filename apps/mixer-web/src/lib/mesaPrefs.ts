import { useSyncExternalStore } from 'react';

/** Preferências da mesa neste navegador: largura das faixas, lista de canais e canais escondidos. */
export type StripWidth = 'estreita' | 'padrao' | 'larga';
export const STRIP_WIDTHS: { id: StripWidth; name: string; px: number }[] = [
  { id: 'estreita', name: 'Estreita', px: 58 },
  { id: 'padrao', name: 'Padrão', px: 78 },
  { id: 'larga', name: 'Larga', px: 104 },
];

export interface MesaPrefs {
  width: StripWidth;
  /** Lista lateral de canais aberta (null: ainda não escolheu; abre se a janela for larga). */
  list: boolean | null;
  /** Índices de canais escondidos da mesa (continuam soando). */
  hidden: number[];
}

const KEY = 'sona.mesa';
const DEFAULTS: MesaPrefs = { width: 'padrao', list: null, hidden: [] };

function read(): MesaPrefs {
  try {
    const j = JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<MesaPrefs>;
    return {
      width: STRIP_WIDTHS.some((w) => w.id === j.width) ? (j.width as StripWidth) : DEFAULTS.width,
      list: typeof j.list === 'boolean' ? j.list : null,
      hidden: Array.isArray(j.hidden) ? j.hidden.filter((n) => Number.isInteger(n) && n >= 0) : [],
    };
  } catch {
    return DEFAULTS;
  }
}

let cache = read();
const subs = new Set<() => void>();

export function setMesaPrefs(change: Partial<MesaPrefs>) {
  cache = { ...cache, ...change };
  try {
    localStorage.setItem(KEY, JSON.stringify(cache));
  } catch {
    /* sem armazenamento: vale até recarregar */
  }
  subs.forEach((f) => f());
}

export function useMesaPrefs(): MesaPrefs {
  return useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => subs.delete(f);
    },
    () => cache,
  );
}

/** Lista de canais: aberta se o usuário abriu, ou, sem escolha, se a janela tem pelo menos 1500 px. */
export const listOpen = (p: MesaPrefs): boolean => p.list ?? (typeof window !== 'undefined' && window.innerWidth >= 1500);
