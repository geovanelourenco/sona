/** Preferências deste navegador/app (não vão para o servidor). */
export interface UiPrefs {
  /** Zoom da interface, em %. */
  zoom: number;
  /** Deixa o menu do navegador (botão direito) aparecer em todo lugar. */
  browserMenu: boolean;
}
export const ZOOMS = [90, 100, 110, 125, 150];
const KEY = 'sona.ui';
const DEFAULTS: UiPrefs = { zoom: 100, browserMenu: false };

export function getUiPrefs(): UiPrefs {
  try {
    const j = JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<UiPrefs>;
    return { zoom: ZOOMS.includes(j.zoom ?? 0) ? (j.zoom as number) : DEFAULTS.zoom, browserMenu: j.browserMenu === true };
  } catch {
    return DEFAULTS;
  }
}

export function applyUiPrefs(p: UiPrefs = getUiPrefs()) {
  (document.documentElement.style as CSSStyleDeclaration & { zoom: string }).zoom = p.zoom === 100 ? '' : `${p.zoom}%`;
}

export function setUiPrefs(change: Partial<UiPrefs>): UiPrefs {
  const next = { ...getUiPrefs(), ...change };
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    /* sem armazenamento: vale só até recarregar */
  }
  applyUiPrefs(next);
  return next;
}
