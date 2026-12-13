# Auditoria do layout do Sona contra o design system Lumoverso

Data: 2026-12-11. Escopo: `apps/mixer-web` na `main` (commit `30a416a`). Referência: artefato
"Lumoverso" (tokens, README, `layout.md`, `padroes.md`, `responsivo.md`, `componentes.md` e
os READMEs de 42 componentes). Capturas em `docs/evidence/screenshots/auditoria-ds/`.

## Como foi medido (e o que não foi)

- Leitura do código (`index.css`, `kit.tsx`, `ui/*.tsx`) com `grep` contado à mão.
- Capturas no Chromium (Playwright) deste ambiente Linux, contra `sona-server --device sim`
  (mesa simulada), 1440×900, 1024×768 e 390×844. Nada foi visto no WebView2 do Windows.
- Contraste calculado pela fórmula WCAG a partir dos hex dos tokens.
- Temas: não há implementação. O teste foi injetar os valores de Grafite e Carvão do design
  system sobre `:root` e ver o que acompanha. É prova de vazamento, não de tema pronto.
- Não vi o código do Lumo nem do Púlpito; só o que o design system descreve.

## 1. O que já está alinhado

- Os 22 tokens de cor do tema Violeta têm valor idêntico ao design system (conferido por script):
  zero deriva, nenhum token faltando, nenhum a mais.
- Nomes: `--color-bg` etc. no Tailwind, como o README do design system manda.
- Fontes (Manrope e JetBrains Mono), corpo de 13,5px, anel de foco de 2px em `accent`,
  `prefers-reduced-motion`, Phosphor como biblioteca de ícones, texto em PT-BR com inicial
  maiúscula só no começo, estado dito em palavra (CONECTADO, NO AR, Sem conexão).
- Vermelho só para NO AR e clip; âmbar para aviso; verde sempre com palavra.
- Modelo de dois níveis de superfície (`panel`/`panel-2`) e bordas de 1px em vez de sombra.

## 2. Temas (o ponto que você quer levar a todos os apps)

### Estado atual: zero

Não existe `data-theme`, seletor de tema nem persistência. O `index.html` já traz
`data-density="standard"`, mas nenhum CSS reage a ele (fica só como marcador).

### O que acontece se só trocar os tokens (capturas `t-carvao-mesa.png`, `t-grafite-player.png`)

Os fundos, painéis, linhas e o interruptor mudam. Ficam violeta, de propósito ou não:

| Onde | Local | Efeito |
|---|---|---|
| Brilho de fundo do app | `index.css:53` `rgba(124,92,255,.16)` | halo violeta no topo em qualquer tema |
| Botão primário | `index.css:89` `linear-gradient(#7455f5,#5b3be0)` | continua violeta; o design system manda cor chapada `accent` |
| `.lm-outline`, `.lm-selected`, `.lm-field:focus` | `index.css:97-115` | borda e fundo violeta (chips ativos "Canais", camada selecionada) |
| Capa do fader e medidor | `index.css:136-140` | brilho e início do gradiente violeta |
| Marca "sona" | `Brand.tsx:3`, `public/sona-mark.svg` | sombra violeta (marca pode ficar fixa; decidir) |
| `Toggle tone="accent"` | `kit.tsx:28` | sombra violeta |
| Curva do EQ | `EqCurve.tsx:29,46-76` | 9 hex fixos, inclusive grade, texto e gradiente |
| Paleta das tags | `lib/tags.ts:2` | 8 cores fixas; duas colidem com estado (ver 3.4) |
| Tela de erro do app desktop | `apps/desktop/sona/src/main.rs:39` | `#0b0d12` e outros hex no HTML |
| `meta theme-color` | `index.html:6` | `#0b0d12` fixo |

Total: 11 literais em `index.css`, mais de 15 em 8 arquivos `.tsx`/`.ts` (`BusStrip`, `EqCurve`,
`Header`, `Meter`, `OutputsDrawer`, `Player`, `kit`, `tags`), 1 em Rust e 1 em HTML. Nenhum
precisa de redesenho; são trocas de valor literal por token.

### Plano recomendado

1. Em `index.css`, manter o `@theme` (os nomes que o Tailwind gera) e acrescentar
   `[data-theme="grafite"] { … }` e `[data-theme="carvao"] { … }` com os valores do
   `tokens.css` do design system (só fundos, linhas e `accent*`; estado não muda).
2. Trocar todo `rgba(124,92,255,x)` por `color-mix(in srgb, var(--color-accent) x%, transparent)`
   ou pela forma do Tailwind (`bg-accent/15`, `border-accent`). `.lm-outline`/`.lm-selected`
   viram utilitários normais e somem do CSS.
3. Brilho do fundo: trocar por `accent` a 16% (acompanha o tema) ou remover (o design system
   diz "fundo `bg`"). Recomendo remover do fundo e manter o brilho só na marca.
4. SVG do EQ: `stroke="var(--color-line)"` etc. Medidor: `--color-accent` como início do gradiente.
5. Persistência: `localStorage` (`sona.ui`, junto de `zoom`), aplicada num script inline no
   `<head>` do `index.html` antes do primeiro quadro, para não piscar violeta antes do tema.
   Tema é preferência de quem opera, não da mesa: por navegador, não no servidor.
6. Seletor em Configurações › Interface (o design system diz "Aparência"), com a mesma
   lista de três temas e mesmos nomes (Violeta, Grafite, Carvão).
7. Teste: um teste de Vitest que lê `index.css` e `tokens.json` do design system e falha se
   um token divergir, no lugar da regra manual "mude lá e aqui juntos" do ADR 0006.

Esforço estimado: pequeno (algumas horas), por ser troca de valor, não de estrutura.

### Contraste por tema (calculado, texto branco sobre `accent`)

| Tema | `accent` | Branco sobre accent | Situação |
|---|---|---|---|
| Violeta | `#7c5cff` | 4,35:1 | abaixo de 4,5:1 em texto pequeno |
| Grafite | `#5b8def` | 3,23:1 | falha em texto normal |
| Carvão | `#6b7280` | 4,83:1 | passa |

O botão do Sona hoje usa o gradiente `#7455f5→#5b3be0`, que dá 4,82:1 a 6,67:1. Ou seja,
adotar o "accent chapado" do design system **piora** o contraste no Violeta. Para o design
system: criar `accent-strong` (fundo de controle preenchido) por tema, ex. Violeta `#6d4aff`
(5,15:1), Grafite `#3b6bd6` (4,93:1). Outros pares do design system que ficam abaixo de 4,5:1:
branco sobre `live` `#ef4444` (3,76:1; selo NO AR sólido), `muted` sobre `surface` (4,46:1) e
bordas `line-hi` sobre `bg` (2,59:1; a regra do próprio sistema pede 3:1 em controle).

## 3. Divergências por área

### 3.1 Tipografia

- 17 tamanhos arbitrários (`text-[Npx]`), cerca de 260 usos. O design system tem 7 estilos.
  Os mais usados: 12px (69), 11,5px (57), 11px (40), 12,5px (30), 13px (19).
- 12px e 11px não existem na escala (12 só em `section-label`; 11 em nada). 13px e 13,5px também não.
- 20 usos com 10px ou menos (10px ×8, 9,5px ×6, 9px ×5, 8,5px ×1): abaixo do menor estilo do
  sistema (`dock`, 10,5px). Em tela de operador no escuro, é o ponto de maior risco de leitura.
- Título de página das Configurações: 16px/700. O design system: `page-title` 22px/800.
- `Card` usa 11,5px/700/0,08em para o título; `section-label` é 12px/700/0,1em.
- Não há `tabular-nums` em lugar nenhum, embora o design system peça nos dígitos alinhados
  (CPU, latência, tempos). A fonte `mono` ameniza, mas o texto sans com números (tabelas de
  rede, "Faltas de dados: 0") desalinha.

Recomendação: expor os 7 estilos como utilitários (`text-list`, `text-label`, `text-section`,
`text-mono` etc., via `@theme` de Tailwind) e migrar por busca e troca: 12→12,5 ou 11,5;
11→11,5; 13→12,5 (rótulo) ou 13,5 (corpo); ≤10→10,5. Perda de densidade: pequena.

### 3.2 Raio, altura e espaçamento

- O nome do raio quer dizer outra coisa nos dois lados: no design system `radius-md` é 9px e
  `radius-lg` é 12px; no Tailwind do Sona `rounded-md` é 6px e `rounded-lg` é 8px. O mesmo
  nome produz tamanhos diferentes e é fonte de erro quando alguém copia um componente do
  design system. Dos ~120 usos de raio, só ~46 coincidem com um valor do sistema
  (`rounded-full`, `[14px]`, `xl`, `[12px]`, `2xl`). Valores sem par: 4, 6, 8, 10 (`.lm-field`),
  11 (barra lateral) e 18px.
- Alturas: o `Btn` padrão tem 32px (`h-8`); o design system usa 34px (`control-h`) e tamanhos
  xs 28 / sm 32 / md 34 / lg 40. O Sona usa 24px em 10 lugares (`h-6`), abaixo do menor tamanho.
- Cartões soltos no fundo usam `panel-2/60`; o design system pede `panel` para cartão
  de primeiro nível e `panel-2` só dentro de painel.

Recomendação: definir `--radius-sm/md/lg` no `@theme` com os valores do sistema (sobrepõe o
padrão do Tailwind) e `--spacing`/alturas `control-h`. Depois `rounded-md` passa a ser 9px
em todos os apps.

### 3.3 Estrutura da aplicação

- O design system manda **cabeçalho único, sem dock lateral**. O Sona tem dois níveis:
  cabeçalho (Mesa, Player, Roteamento) e barra lateral de 64px (Canais, Cenas, Fones, Ajustes).
  "Mesa" no cabeçalho e "Canais" na lateral apontam para a mesma coisa; é duplicidade.
  Em Configurações há uma terceira coluna (menu de 224px) ao lado da barra de 64px:
  dois menus verticais lado a lado (`06-config-audio.png`).
- Falta do cabeçalho: busca global `Ctrl K`, estado da saída ("No ar"/"Fora do ar"),
  Configurações e avatar. No Sona o "No ar" mora na gaveta de saídas, a engrenagem na
  barra lateral e a identidade ("Este computador") é uma pílula sem função.
- O cabeçalho tem 56px; o design system, 48px.
- Não existe rodapé de status de 28px. O `EngineBadge` (dispositivo, taxa, CPU, atrasos, clientes)
  está no cabeçalho e some abaixo de `md`. É exatamente o conteúdo do `StatusFooter`
  ("estado à esquerda, teclas úteis à direita").
- Menu de Configurações: 224px (design system: 250px), e os grupos não são os do sistema
  (Geral, Saídas e palco, Aparência, Bíblia e conteúdo, Equipe e conta, Integrações, Backup).
  Para o Sona fariam sentido: Áudio, Mesa, Biblioteca e nuvem, Player, Show, Aparência, Acesso, Sobre.
  Trocar "Interface" por "Aparência" e mover os temas para lá.

### 3.4 Cor e semântica

- Gradientes de marca: o botão primário (`lm-primary`) e a capa do fader. O design system
  diz "não crie degradês de marca". O medidor e o fader são ferramentas, mas o botão não.
- Paleta das tags (`lib/tags.ts`): inclui `#fcd34d` (`warn-light`) e `#4ade80` (`ok-light`).
  Uma tag verde ou amarela passa a parecer estado (OK/aviso). O design system diz que
  "cores de estado têm dono". Trocar por uma paleta sem verde, âmbar e vermelho.
- Âmbar como MUTE e ciano como PFL/envios (ADR 0006): o design system define `warn` como
  "aviso" e `cyan` como "realce raro". São papéis de domínio de áudio que o sistema não
  prevê. Não é erro do Sona, é lacuna do sistema (ver seção 5).
- Toast de erro usa borda e texto de `warn`; o README do design system fala em "tom de erro".

### 3.5 Componentes: do Sona para o sistema

| Peça no Sona | Componente do sistema | Divergência |
|---|---|---|
| `Btn` (`kit.tsx`) | Button | sem `danger`; 32px; raio 8px; primário em gradiente |
| botões de ícone soltos (`grid h-8 w-8`) | IconButton | 34px, `aria-label` e `Tooltip` com tecla; hoje cada um é ad hoc |
| 7 controles segmentados separados (Header, AudioSetup ×2, Library, Player, SettingsSections ×2) | Segmented | cada um com estilo diferente: ativo em `surface` num, em `accent` cheio noutro; sem realce deslizante |
| `LayerChip`, `TagChip`, filtros | Chip | ativo em `lm-outline` (violeta fixo) em vez de `accent` a 15% + `accent-text` |
| `Switch` (36×20) | Switch (30×18) | só falta alinhar o tamanho; sem caixa de seleção |
| `Param` (faixa + valor mono) | Controle deslizante | já segue a ideia: valor em mono à direita; falta `Shift` ×10 (não verificado) |
| 8 `<select>` nativos (AudioSetup ×4, Routing ×2, ScenesView, Setup) | Select / Segmented | o sistema proíbe o `<select>` do navegador; as 2–6 opções (taxa, bloco) deveriam ser Segmented |
| `title=` em 83 pontos | Tooltip | dica nativa não mostra atalho nem aparece no foco por teclado |
| `confirm()` ×4 e `prompt()` ×6 | Dialog | o sistema proíbe os dois; hoje não há nenhum diálogo no app |
| banners (`StaleBanner`, conexão, veredito da rede) | Notice | cada um estilizado à mão; o botão da correção deveria ficar à direita |
| `Toast` em `App.tsx` | Toast | centro inferior (sistema: canto inferior esquerdo), sem ícone |
| tabelas de latência e backups | DataTable | ad hoc |
| `<kbd>` em Atalhos | Kbd | uma só ocorrência; não há atalho nas dicas |
| ponto + palavra (EngineBadge, CONECTADO) | StatusBadge | alinhado, mas com brilho (`shadow-[0_0_8px_#22c55e]`); o sistema não prevê brilho |
| selo "NO AR" (`BusStrip`) | LiveBadge | forma contornada igual à do sistema; texto de 9px |
| estados vazios do Player e da Biblioteca | EmptyState | falta a segunda linha com a ação |
| barra lateral (`Sidebar`) | SideNav / ToolRail | padrão próprio de ícone 20px + rótulo de 10px |

Dez diálogos nativos são o item mais concreto: `confirm()` e `prompt()` abrem a janela do
sistema, fora do tema e sem como estilizar, e bloqueiam a interface enquanto abertos. Não
verifiquei como cada um aparece no WebView2 do Windows.

### 3.6 Conteúdo e iconografia

- Emoji: `👤` no cabeçalho (`Header.tsx:25`). O sistema proíbe emoji.
- Glifos de texto no lugar de ícone: `✕`, `✓`, `⚠`, `→`, `←`, `↑`, `↓`, `●` em 11 arquivos.
  Setas em textos são aceitáveis como tipografia; `✕`, `✓`, `⚠` e `●` deveriam ser Phosphor.
- Botões: "Aplicar", "Importar", "Escolher pasta", "Mutar todos", "Procurar aparelhos" estão
  corretos (verbo). Não há "OK"/"Sim". Rótulos de uma palavra só como "Pastas" (Biblioteca) são substantivos; o sistema pede verbo
  quando o botão age ("Editar pastas").
- Alterações salvam na hora no Sona, mas o rodapé que o sistema pede ("alterações salvas na
  hora") não existe. Exceção legítima: Áudio usa Aplicar/Desfazer porque reabrir os aparelhos
  corta o som por cerca de 1s; isso deveria virar um padrão documentado do sistema, não
  uma exceção silenciosa.

### 3.7 Responsivo e toque

- Não há ponto de quebra: o layout é o mesmo a 1440, 1024 e 390px. Sem rolagem horizontal da
  página nas três larguras (sw = cw), o que está certo; a mesa rola dentro do próprio contêiner.
- Em 1024px e em 390px, 123 de 128 controles da mesa têm menos de 40px em alguma dimensão
  (o design system pede 40px em tablet). Em 390px o logotipo é cortado pelo controle de abas
  (`r-celular-mesa.png`) e o `EngineBadge`, o nome e o botão Sair somem sem alternativa.
- O sistema define "Mais" para o que não cabe; o Sona esconde em silêncio.
- A mesa é uma ferramenta de desktop/tablet; para celular o razoável é um "painel do músico"
  (só o próprio fone) em vez de encolher a mesa. É uma decisão de produto, não de estilo.

## 4. Pontos fortes do Sona que podem subir para o sistema

- `Param`: faixa com rótulo, valor em mono e unidade, escala logarítmica opcional. Melhor
  que o "Controle deslizante" descrito hoje.
- `Meter` e `Fader`: não têm equivalente; outros apps (Lumo com áudio de vídeo, Púlpito
  com gravação) podem querer.
- `Toggle` (MUTE, PFL, ON) com estado aceso por tom: padrão de botão de estado que o sistema
  não tem.
- Veredito de rede (`netVerdict`): `Notice` com nível ok/atenção/ruim derivado de contadores;
  é o melhor exemplo do padrão "aviso diz o que fazer".
- Cabeçalho "gaveta de saídas" com faixa de NO AR quando fechada: padrão de painel retrátil
  que o Lumo (blend, saídas) pode reutilizar.

## 5. Lacunas do design system que o Sona expõe

1. Papéis de cor para áudio ao vivo: MUTE (âmbar), PFL/envio (ciano), clip (vermelho). Hoje
   o sistema diz que vermelho é "só NO AR e erro de saída" e âmbar é "aviso".
2. `accent-strong` por tema para texto branco (seção 2, contraste).
3. Densidade: o sistema fala em três densidades (`data-density`), mas só define as variáveis
   `--lm-*` em prosa. O Sona precisa de uma densidade "compacta" de verdade (faders, tabelas).
4. `tokens.css` usa `--bg`; o código de Tailwind usa `--color-bg`. Entregar as duas formas
   (ou `@theme` pronto) evita que cada app escreva o mapeamento.
5. Componentes sem equivalente: Fader, Meter, Toggle de estado, Slider com unidade,
   tabela com cabeçalho fixo e números tabulares.
6. Larguras: o sistema fixa 250px no menu de Configurações e 84px no trilho; o Sona usa
   224px e 64px. Vale decidir uma vez e registrar.

## 6. Plano priorizado

| Prioridade | Item | Esforço |
|---|---|---|
| P0 | Temas: `data-theme`, trocar literais por token, seletor em Aparência, persistência sem flash | pequeno |
| P0 | `Dialog` e `Confirm` próprios; trocar os 10 `confirm()`/`prompt()` | pequeno a médio |
| P1 | Escala tipográfica e de raio/altura no `@theme` (7 estilos, `radius-sm/md/lg`, `control-h`) e migração | médio |
| P1 | Componentes compartilhados: `Segmented` único, `Select` próprio, `IconButton`, `Tooltip` com `Kbd`, `Notice` | médio |
| P1 | Remover emoji e glifos de texto; mínimo de 10,5px; `tabular-nums` | pequeno |
| P2 | Navegação: fundir cabeçalho e barra lateral; busca global; rodapé de status | médio a grande |
| P2 | Gradiente do primário e fundo; paleta de tags sem cores de estado | pequeno |
| P3 | Responsivo: pontos de quebra, alvos de 40px, "Mais" | grande (decisão de produto antes) |

Ordem sugerida: P0 de temas primeiro, porque é a marca visível do Lumoverso e não depende do
resto; o `Dialog` em seguida, porque desbloqueia remover os 10 diálogos nativos.
