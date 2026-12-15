# Sona — especificação viva

Documento de referência do comportamento. Mude junto com o código. Linguagem
controlada, inspirada no ASD-STE100 (sem alegação de conformidade formal).

## 1. Componentes

| Componente | Local | Estado |
|---|---|---|
| Núcleo de áudio (DSP, grafo, motor) | `crates/sona-core` | implementado, testado |
| Servidor de áudio | `crates/sona-server` | implementado com dispositivo simulado; hardware compilado, não validado |
| Console web | `apps/mixer-web` | implementado |
| Sona Bridge | `crates/sona-bridge` (+ `apps/mixer-web/bridge.html`) | implementado; LAN real pendente |
| Transporte de rede | `crates/sona-net` | implementado (ADR 0003) |
| Player multitrack | `crates/sona-server/src/player` (+ aba Player) | implementado (ADR 0009) |

## 2. Caminho do sinal

```text
entrada(s) → trim × polaridade → gate → passa-altas → EQ 4 bandas → compressor
          → pan/balanço → [pré-fader] → fader × mute → [pós-fader]
envio(canal, bus) = (pré ou pós) × nível do envio × (mute ? 0 : 1)
bus = Σ envios (+ envios de outros buses) → fader × mute → limitador → saídas
monitor = solo ativo ? Σ PFL/AFL dos canais em solo : bus acompanhado + envios
```

- Fonte mono: pan com potência constante (−3 dB no centro).
- Fonte estéreo: balanço (0 dB no centro). Filtros por lado; gate e compressor
  com detecção ligada (máximo de L e R).
- Envio pré-fader segue o pan e o mute; não segue o fader.
- Mute do canal zera fader e todos os envios.
- Ganhos (trim, fader, pan, envios, bus) mudam em rampa linear de 10 ms.
- Limitador de bus: sem lookahead; a saída nunca passa do teto.
- Bus desligado (`enabled: false`) processa, mede, mas não escreve em saída.

## 2b. Nome e tags do canal

Cada canal tem nome (editável no painel do canal ou com duplo clique na
faixa) e até 6 tags livres ("Vocal", "Banda"). A faixa mostra a primeira tag;
a mesa filtra os canais por tag. Cor da tag é fixa pelo texto. Cenas guardam
nome e tags junto com o mix.

Cada canal também tem **cor** (`color`, `#rrggbb`). Vazia, vale a cor da
primeira tag; sem tag, neutra. O servidor recusa qualquer outro formato
(`bad_color`). Cenas levam a cor junto com nome e tags (escopo "Nome e tags").

## 2d. Mesa: detalhes do canal, lista de canais e faixas

Layout da mesa (1366×768 como referência): [lista de canais] [faixas]
[gaveta de saídas] [detalhes do canal].

- **Detalhes à direita:** painel fixo de 400 px, abre ao selecionar uma faixa e
  não cobre as outras. Abas: Equalizador (curva + espectro ao vivo), Dinâmica
  (gate e compressor com redução ao vivo e curva de transferência), Envios,
  Entrada (nome, fonte, tags, cor, ganho, polaridade), Segurança e Plug-ins.
  Setas ← → trocam de canal e Esc fecha (fora de campos de texto).
- **Conflito com a gaveta de saídas:** os dois não cabem juntos em 1366 px.
  Abrir o detalhe recolhe a gaveta (sem mudar a preferência salva); abrir a
  gaveta fecha o detalhe.
- **Lista de canais** (240 px, retrátil, aberta por padrão só em janelas de
  1500 px ou mais): busca por nome, número ou tag, olho para esconder o canal
  da mesa (ele continua soando) e "Mostrar todos". Preferências ficam no
  navegador (`sona.mesa`).
- **Faixas:** largura Estreita (58 px), Padrão (78) ou Larga (104); barra e
  nome na cor do canal; mini-curva de EQ; fonte trocável na própria faixa;
  chips de envio (liga/desliga cada envio). Mini-curva e chips somem em janela
  com menos de 700 px de altura, para o fader não ficar curto.
- **Seleção múltipla:** Ctrl ou Shift (faixa ou lista). A barra aplica Mutar,
  Tirar mute e Restaurar EQ (com confirmação) a todos os selecionados.
- **Espectro (RTA):** 32 faixas de terço de oitava (25 Hz a 16 kHz) de **um
  canal por vez**, o que está com a aba Equalizador aberta. Cinza: entrada do
  canal (depois do ganho); colorido: depois do EQ e antes do compressor. Fica
  desligado (custo zero) quando ninguém olha. Com dois navegadores abertos, o
  último a pedir vence e o outro mostra o espectro vazio.

## 2c. Cenas, escopo e Recall Safe

Cena = cópia do mix com ordem (número = posição) e, opcionalmente, uma música
do Player. Cada canal e bus da cena guarda `scope` (bits do que a cena muda);
o mix atual guarda `safe` (Recall Safe, vale para todas as cenas). Categorias:
faders, mute, pan, entrada (trim e polaridade), passa-altas, EQ, gate,
compressor, envios, fonte (patch), nome e tags. Padrão: tudo, menos a fonte.
Em bus valem faders (fader, limitador e fone), mute e envios.

- Chamar: muda só o que está no escopo e **não** está em Recall Safe.
  Fontes, saídas, tipo e liga/desliga de bus só mudam se o escopo incluir a
  fonte. Cenas antigas (sem `scope`) chamam como antes.
- Atualizar com a mesa (`scene.save` numa cena que já existe): grava só o que
  está no escopo; o escopo não muda.
- Música ligada: carregar a música (`load`, `next`, `prev`) chama a cena. A
  troca automática no fim da música não chama.
- Mensagens: `scene.save|recall|delete` (`name`), `scene.move` (`name`, `delta`),
  `scene.song` (`name`, `song`), `scene.scope` (`name`, `bus`, `index`, `bits`).
  Recall Safe é `patch` em `/channels/N/safe` e `/buses/N/safe`.

### Grupos DCA e Mute Safe

`MixerConfig.dcas` (8 grupos: nome, `fader_db`, `mute`); cada canal guarda os
grupos de que participa em `dca` (bits) e `mute_safe`. Em `plan::compile`, o
fader efetivo do canal é o dele mais o deslocamento de cada grupo (limitado a
+10 dB; grupo em −∞ silencia), e o mute do grupo cala o canal, exceto se ele
tem Mute Safe. Os bits `dca` e `mute_safe` não entram no escopo das cenas
(valem sempre no mix vivo).

## 3. Tipos de bus

| Tipo | Uso | Regras |
|---|---|---|
| `broadcast` | transmissão (OBS) | limitador ligado no padrão |
| `pa_return` | retorno USB para a mesa física | nasce desligado; ligar pede confirmação; só admin |
| `recording` | gravação | — |
| `monitor` | fone de um operador | único tipo com solo/PFL e acompanhamento |
| `group` | subgrupo | pode enviar para outros buses |

## 4. Validação do grafo (`sona_core::plan::validate`)

Erros (configuração recusada, motor não muda): entrada, saída, bus ou canal
inexistente; dois envios para o mesmo bus; bus enviando para si mesmo; ciclo
entre buses (inclui acompanhamento de monitor); solo em bus que não é monitor;
mais canais ou buses que a capacidade.

Avisos (configuração aceita): `possible_console_loop` quando um canal vindo de um
aparelho chega, por qualquer caminho, a um `pa_return` ligado que sai para o
mesmo aparelho; `input_disconnected` e `output_disconnected` quando o hardware
atual não tem o canal salvo (a configuração salva não é alterada; o motor usa
silêncio no lugar).

## 5. Dispositivos (ADR 0007)

Principal (dita o relógio: Ui24R, simulado ou relógio interno), secundários
(entradas e saídas extras, via ponte de deriva) e 8 vagas de rede para bridges.
Faixas fixas na lista de canais: principal 0–63, secundários 64–95, rede
96–111, player 112–163. Configuração em `data/audio.json`; `GET|POST /api/audio`.

### 5a. Perfil Ui24R

Quando o principal é da Soundcraft e tem 32 entradas, as portas recebem o
nome da mesa conforme o mapa USB do manual da Ui24R (V1.0, seção 9.0.2):
USB 1–2 Master L/R, 3–10 AUX 1–8, 11–30 Ch 1–20, 31–32 Line In L/R. Os
canais do Sona seguem a numeração da mesa: "Ch 1" é a USB 11 e vem primeiro;
depois Line In, Master e AUX. Master e AUX ganham a tag "mix da mesa" (já são
mixagens; somá-los aos canais duplica o áudio). Instalações antigas são
reorganizadas ao abrir: só canais com o nome automático são renomeados, e os
ajustes, o solo e as cenas seguem o canal. Player L/R e retornos de efeito
não saem pela USB da mesa. 🔧 Mapa a confirmar na bancada (microfone na
entrada 1 deve aparecer no "Ch 1").

## 5b. Tempo real

- Bloco padrão 128 amostras a 48 kHz; aceita qualquer bloco (fatia acima de
  `max_block`).
- Capacidade fixa por motor: 96 canais, 16 buses (memória toda alocada na criação).
- Medidores: atômicos com pico desde a última leitura; leitura a 20 Hz.
- Estatísticas: carga do bloco, pior carga, blocos atrasados, entrada sem dados.
- Entrada do principal (ASIO e outros): fila com reserva (`input_slack`, em
  blocos: 2 estabilidade, 1 equilibrado, 0,5 baixa latência). O motor espera a
  reserva encher no começo; se faltar dado, usa silêncio, conta em
  `input_starved`, aumenta a reserva em meio bloco (teto de 3 blocos) e espera
  de novo. `input_reserve` (amostras) mostra a reserva atual. A reserva só
  cresce até reabrir o aparelho.

## 5c. Player multitrack (ADR 0009)

- Até 24 faixas por música (WAV, AIFF, FLAC, MP3); taxa convertida para a do
  motor. Arquivos em `data/multitrack/`, enviados pelo navegador.
- Repertório em ordem; "parar no fim de cada música" (padrão) para e carrega a
  próxima; desligado, toca a próxima.
- Por faixa: volume (−60 a +10 dB), mute, solo, fone. Volume geral do player.
- Saída "canal único" (canal "Player") ou "faixa por canal" (canais "MT …").
  Faixa de fone vai só para o canal "Click + guia", que não envia para
  transmissão, gravação nem PA.
- Falta de dados do disco depois de pronto conta em `underruns`.
- Saída por faixa (`out`): "" automática (click e guia → fones; as demais →
  saída padrão), `fones`, `player` (soma estéreo) ou `own` (canal próprio
  "MT …"). A saída padrão é o modo `simple` (soma) ou `split` (canal próprio).
  Destinos que são canais já existentes da mesa não existem: o motor não soma
  uma faixa dentro de um canal que tem entrada própria.
- Biblioteca: o Sona navega só nas pastas escolhidas (`roots`; sem `..`, sem
  atalhos que saiam delas). Pasta com 2 ou mais arquivos de áudio é multitrack
  e pode ser importada: cada arquivo é copiado, decodificado inteiro e
  conferido (arquivo cortado ou corrompido é recusado, com o motivo) e entra
  como faixa. A música guarda a pasta de origem (`source`); a mesma pasta não
  entra duas vezes. Google Drive não existe: exige uma conta Google
  autorizada para o Sona. Rotas: `GET /api/player/browse?path=`,
  `POST /api/player/roots` (`roots`), `POST /api/player/import` (`path`).
- Mute geral (`master_mute`): silencia todas as faixas; atalho M.
- Partes (`sections`): nome e tempo; até 64 por música, em ordem de tempo.
  Atalhos: Espaço toca/pausa, ← volta ao começo da parte (ou à anterior se
  estiver nos 2 s iniciais), → próxima parte, ↑ ↓ músicas, M mute geral, `[` `]`
  tom. Não valem com o foco em campo de texto, lista ou seleção.
- Tom (`key_shift`, −6 a +6 semitons): renderizado antes de tocar, nunca no
  tempo real. Cada faixa que acompanha o tom (`transpose`; padrão: todas
  menos click, guia, contagem, bateria e percussão) é processada uma vez com
  o Signalsmith Stretch (MIT) e guardada em `<música>/.tom/`. Enquanto
  prepara, o Play fica bloqueado e a tela mostra o progresso (`prep`). Trocar o
  tom, a marca T ou a saída da música atual recarrega. Voltar a 0 usa os
  originais. Mesma duração e mesma taxa do original.

Partes do arquivo: na importação de uma pasta, os marcadores do WAV (`cue ` +
`LIST adtl`/`labl`) da primeira faixa que os tiver viram as partes da música.
Palavras de reconhecimento (`cue_words`: click/guia/contagem vão para os fones;
`no_pitch_words`: faixas que começam fora da troca de tom) ficam na biblioteca
e se editam em Configurações → Player.

## 5d. Escuta no Sona Bridge

O bridge toca uma cópia do que chega do servidor (ou do que ele envia) numa
saída escolhida deste computador, com volume próprio. Não muda o que vai para o
OBS nem para o servidor. Mudar só o volume não reconecta. Sem destino de
recepção, o bridge recebe só para a escuta.

## 5f. Atualização automática (crate `sona-update`)

Modelo do Lumo (`desktop/src/update.ts`): o instalador novo é **baixado em
segundo plano, conferido e só então anunciado**; nada é instalado sem o operador.

- **Publicação:** a cada push na `main`, o workflow `desktop.yml` publica os
  arquivos `Sona-Setup.exe` e `Sona-Setup.json` (e `Sona-Bridge-Setup.*`) na
  Release fixa `sona` do repositório público do Lumoverso
  (`geovanelourenco/lumoverso`, variável `LUMOVERSO_REPO`), com o token do secret
  `LUMOVERSO_RELEASES_TOKEN` (escrita só nesse repositório). Cada app do
  Lumoverso tem a sua Release fixa (`lumo`, `sona`, `prism`) e só lê a pasta
  dela. Continua publicando também na Release `instaladores-<branch>` deste
  repositório (os apps instalados antes da mudança atualizam de lá e passam a
  ler o endereço novo). O JSON tem `version`, `build` (commit), `sha256` e
  `size`. O endereço vem de `SONA_UPDATE_URL` (variável do repositório; padrão:
  `https://github.com/geovanelourenco/lumoverso/releases/download/sona`). Só
  builds da `main` carregam o endereço; os demais ficam com a atualização
  desligada.
- **App:** confere 20 s depois de abrir e a cada 6 h. `build` igual ao instalado,
  sem `build` ou sem sha256: nada. Baixa para `<dados>/updates/`, confere o
  sha256 (corrompido é apagado) e marca "pronta". Build `dev` ou sem endereço:
  desligado.
- **Aviso:** `GET /api/update` (sessão): `{enabled, checking, ready{version,build},
  error, current, can_install}`; `POST /api/update/check` confere agora;
  `POST /api/update/install` reinicia para instalar (só neste computador e só com
  atualização pronta). A tela mostra a faixa "Nova versão pronta" com
  "Reiniciar e atualizar" (pergunta antes, e avisa se há transmissão no ar) e
  "Depois"; Configurações → Sobre mostra o estado e "Verificar agora".
- **Instalação:** o instalador do Tauri (NSIS) roda com `/S` (silencioso; fecha o
  app em uso) e `/R` (abre o app de novo). Acontece em "Reiniciar e atualizar" ou
  ao sair do app pela bandeja (sem `/R`: quem saiu quer ficar fora). O Sona
  instala por usuário (sem aviso do Windows). O Sona Bridge instala para todos
  os usuários: o Windows pede autorização de administrador.
- **Fora do escopo:** assinatura de código (o SmartScreen avisa como hoje),
  atualização do servidor de linha de comando (só avisa se habilitado; não instala)
  e reverter versão.

## 6. Protocolo de controle (WebSocket `/api/ws?token=…`)

Cliente → servidor:

| type | campos |
|---|---|
| `patch` | `path` (JSON Pointer), `value` (merge patch) |
| `scene.save` / `scene.recall` / `scene.delete` | `name` |
| `watch` | `channel` (índice ou `null`): canal que o analisador de espectro vigia |
| `ping` | — |

Servidor → cliente: `hello` (sessão, nome, estado, motor, player), `state`
(estado inteiro + `rev` + `by`), `meters` (`ch`, `gr` em dB positivo, `gate`, `bus`, `lim`, `spec`: `{ch, pre, post}` em dB, 32 faixas, ou `null`),
`engine`, `player` (biblioteca e transporte), `player.tick` (posição e pico por
faixa, 10 Hz enquanto toca), `error` (`message`, `issues`), `revoked` (sessão
encerrada), `pong`.

HTTP:

| Rota | Token | Uso |
|---|---|---|
| `GET /api/health` | não | versão, build (commit do instalador) e estado do motor |
| `GET /api/access` | não | `local`, `setup_needed`, `app_password`, `remote_enabled`, `lan_urls` |
| `POST /api/login` | não | `password`, `name` → `token`, `name`. 401 senha errada, 403 remoto desligado, 429 bloqueio |
| `POST /api/access` | sim | `app_password`, `remote_password` (texto ou `null`), `finish_setup` |
| `GET /api/state` | sim | estado |
| `GET /api/devices` | sim | dispositivos de áudio do sistema |
| `GET /api/bridge` (WebSocket) | sim | controle do Sona Bridge (ADR 0003) |
| `GET /api/audio` / `POST /api/audio` | sim | configuração de áudio e estado de cada aparelho; aplicar reabre os aparelhos (~1 s sem som) |
| `GET /api/player` / `POST /api/player` | sim | estado; `action`: `play`, `pause`, `stop`, `seek` (`seconds`), `load` (`id`), `next`, `prev`, `settings` (`mode`, `master_db`, `stop_at_end`), `reorder` (`ids`) |
| `POST /api/player/songs` | sim | `name` → `id` |
| `POST` / `DELETE /api/player/songs/{id}` | sim | nome, `bpm`, `key`, `tracks` (`file` + `name`, `gain_db`, `mute`, `solo`, `cue`) / apaga a música e os arquivos |
| `PUT` / `DELETE /api/player/songs/{id}/files/{arquivo}` | sim | corpo cru do arquivo de áudio (sem limite de tamanho, gravado em partes) / tira a faixa |

Interface estática na raiz (servida também para a rede, para mostrar a tela de
entrada), com `Cache-Control: no-cache`. O `hello` traz `version` e `build`; a
tela compara com o build dela e avisa quando está desatualizada (cache antigo). Regras de acesso: ADR 0005.

Temas da interface: Violeta (padrão), Grafite e Carvão, do design system Lumoverso
(ADR 0006). A escolha é por navegador ou app (`localStorage`, chave `sona.ui`, campo
`theme`), aplicada como `data-theme` no `<html>` antes do primeiro quadro. O tema muda
só fundos, linhas e acento; ok, âmbar, vermelho e ciano ficam iguais. Texto branco sobre
fundo de acento usa `accent-strong` (mínimo de 4,5:1 em cada tema).

## 7. Persistência

`data/state.json` (`format: 1`, `mixer`, `scenes`), `data/auth.json` (hashes
das sessões, da senha do app e da senha remota; `setup_done`) e
`data/multitrack/library.json` (repertório, modo, mix por faixa).
Gravação 0,5 s depois da última mudança e no desligamento.

Cópias do show: `data/backups/show-<segundos>-<nome>.json` (mix, cenas, ordem e
músicas ligadas), até 30; restaurar guarda antes uma cópia `antes-de-restaurar`.
Rotas `GET/POST /api/show/backups` e `POST /api/show/restore`.

Rede dos bridges: `net_profile` em `data/audio.json` (0 cabo: fila 12 ms, teto
80 ms; 1 Wi-Fi bom: 30/120 ms; 2 Wi-Fi instável: 60/200 ms), aplicado ao abrir o
motor, e o bridge usa o mesmo perfil (o servidor o informa no `bridge.ok`). A
latência mostrada na tela é estimada, não medida.

Proteção contra perda (`net_redundancy`): o bit 0 do byte 7 do cabeçalho marca
que a carga traz, depois das amostras do pacote, as do pacote anterior (2× de
banda). Quem recebe (`sona_net::Rx`) usa a cópia quando falta exatamente o
pacote anterior; perdas seguidas viram silêncio, como antes. Pacote sem a
marca é idêntico ao da versão 1.

## 8. Requisitos e onde são verificados

Ver `docs/spec/checklist.md`.
