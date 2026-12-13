/** Temas do Lumoverso (mesmos ids e nomes do design system). */
export const THEMES = [
  { id: 'violeta', name: 'Violeta', hint: 'O padrão do Lumoverso.' },
  { id: 'grafite', name: 'Grafite', hint: 'Acento azul.' },
  { id: 'carvao', name: 'Carvão', hint: 'Monocromático.' },
] as const;
export type ThemeId = (typeof THEMES)[number]['id'];
export const isTheme = (v: unknown): v is ThemeId => THEMES.some((t) => t.id === v);

/** Preferências deste navegador/app (não vão para o servidor). */
export interface UiPrefs {
  /** Tema de cores (só fundos, linhas e acento; as cores de estado não mudam). */
  theme: ThemeId;
  /** Zoom da interface, em %. */
  zoom: number;
  /** Deixa o menu do navegador (botão direito) aparecer em todo lugar. */
  browserMenu: boolean;
}
export const ZOOMS = [90, 100, 110, 125, 150];
const KEY = 'sona.ui';
const DEFAULTS: UiPrefs = { theme: 'violeta', zoom: 100, browserMenu: false };

export function getUiPrefs(): UiPrefs {
  try {
    const j = JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<UiPrefs>;
    return { theme: isTheme(j.theme) ? j.theme : DEFAULTS.theme, zoom: ZOOMS.includes(j.zoom ?? 0) ? (j.zoom as number) : DEFAULTS.zoom, browserMenu: j.browserMenu === true };
  } catch {
    return DEFAULTS;
  }
}

export function applyUiPrefs(p: UiPrefs = getUiPrefs()) {
  document.documentElement.dataset.theme = p.theme;
  // A barra do navegador no celular acompanha o fundo do tema.
  const bg = getComputedStyle(document.documentElement).getPropertyValue('--color-bg').trim();
  if (bg) document.querySelector('meta[name="theme-color"]')?.setAttribute('content', bg);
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
