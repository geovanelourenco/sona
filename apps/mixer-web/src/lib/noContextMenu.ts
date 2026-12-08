/**
 * Desliga o menu do botão direito do navegador (voltar, recarregar, inspecionar),
 * que não faz sentido num app. Fica ligado onde ele ajuda: campos de texto
 * (copiar, colar) e texto selecionado.
 */
export function installNoContextMenu() {
  document.addEventListener('contextmenu', (e) => {
    const t = e.target as HTMLElement | null;
    if (t?.closest('input, textarea, [contenteditable="true"]')) return;
    if (window.getSelection()?.toString()) return;
    e.preventDefault();
  });
}
