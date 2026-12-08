import { applyUiPrefs, getUiPrefs } from './uiPrefs';

/**
 * Desliga o menu do botão direito do navegador (voltar, recarregar, inspecionar),
 * que não faz sentido num app. Fica ligado onde ele ajuda: campos de texto
 * (copiar, colar) e texto selecionado. Em Configurações → Interface dá para
 * deixar o menu do navegador ligado em todo lugar.
 */
export function installNoContextMenu() {
  applyUiPrefs();
  document.addEventListener('contextmenu', (e) => {
    if (getUiPrefs().browserMenu) return;
    const t = e.target as HTMLElement | null;
    if (t?.closest('input, textarea, [contenteditable="true"]')) return;
    if (window.getSelection()?.toString()) return;
    e.preventDefault();
  });
}
