# ADR 0006 — Identidade visual do Lumoverso

- Estado: aceita (pedido do responsável do produto).

## Decisão

O Sona usa os tokens do design system Lumoverso (antes, `lumo/web/src/index.css`) sem
alteração: obsidiana `#0b0d12`, painéis `#11131a`/`#1a1d26`, violeta `#7c5cff`, ciano
`#72d6ff`, Manrope e JetBrains Mono. Copiados em `apps/mixer-web/src/index.css`; mudança
em um exige mudança no outro (o teste `lib/theme.test.ts` confere o que dá para conferir).

**Atualização 2026-12-11 — temas.** Três temas do design system: Violeta (padrão),
Grafite e Carvão, escolhidos em Configurações › Aparência e guardados por navegador
(`localStorage`, chave `sona.ui`). O atributo `data-theme` no `<html>` sobrepõe só fundos,
linhas e acento; as cores de estado (ok, âmbar, vermelho) e o ciano não mudam. Nenhum
componente escreve hex ou rgba de tema: usa o token (`bg-accent/15`, `var(--color-accent)`).
A marca "sona" (arquivo SVG) fica violeta nos três temas. Texto branco sobre acento usa
`accent-strong` (4,5:1 ou mais em cada tema) e sobre vermelho, `live-strong`.

Regras de cor no contexto de áudio:

- Vermelho: só "NO AR" (transmissão ligada) e LED de clip do medidor.
- Âmbar: MUTE e alertas (retorno de PA ligado, entrada desconectada).
- Ciano: PFL e envios (camada de envios nos faders).
- Violeta: seleção, foco, fader do canal, acento principal.
- Medidor: violeta → ciano → âmbar perto de 0 dBFS.

Marca: anel de vidro com barras de nível, no mesmo material (gradiente violeta →
ciano com brilho) do logotipo do Lumo; palavra "sona" em minúsculas, peso leve.
Arquivo: `apps/mixer-web/public/sona-mark.svg`.
