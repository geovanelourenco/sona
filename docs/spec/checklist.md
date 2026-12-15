# Checklist de implementação

Legenda: ✅ feito e verificado · 🟡 parcial · ⏳ não começado · 🔧 depende de hardware.

## Requisitos funcionais

| ID | Estado | Evidência / o que falta |
|---|---|---|
| FR-01 Listar dispositivos | 🟡 | Bancada 2026-11-27: o Sona listou a Soundcraft no Windows (pares WASAPI); build com ASIO para os 32 canais num dispositivo, pendente de teste.  `sona-server devices`, `GET /api/devices` e vista Áudio do console (principal, entradas e saídas extras, estado, deriva e atraso). Testado só com o ALSA "null". 🔧 Ui24R. |
| FR-02 Captura e saída multicanal | 🟡 | Bancada 2026-11-27: Ui24R pelo ASIO com 32 entradas no mixer e sinal chegando; falta conferir mapeamento canal a canal e as saídas USB.  Mapeamento sem troca provado no motor (`routing.rs::mapeamento_multicanal_sem_troca`). Duplex cpal abre 64×64 no ALSA null. 🔧 Ui24R com sinais distintos. |
| FR-03 Processamento em tempo real | ✅ | `dsp.rs`: ganho, mute com rampa, pan, polaridade, EQ, passa-altas, gate, compressor, limitador, estéreo. `realtime.rs`: zero alocação. |
| FR-04 Buses independentes | ✅ | `routing.rs::buses_sao_independentes` (retorno de PA idêntico amostra a amostra), `envio_pre_fader_ignora_o_fader`. |
| FR-05 Uma fonte em vários destinos | 🟡 | Motor: `uma_fonte_em_dois_destinos`. Vários aparelhos ao mesmo tempo com deriva compensada (ADR 0007, `multidevice.rs`). Falta validar com cabo virtual e OBS reais. |
| FR-06 Controle remoto | ✅ | e2e: dois clientes com o mesmo `rev`; sem clientes o motor segue a 375 blocos/s. |
| FR-07 Monitoração individual | ✅ | Motor: `solo_so_afeta_o_monitor_de_quem_pediu` (programa e outro fone idênticos amostra a amostra). e2e: PFL de canal com fader fechado chega só ao fone 1. Falta escuta no navegador (fase 4). |
| FR-08 Bridge bidirecional | 🟡 | `crates/sona-bridge` (+ tela): envia e recebe ao mesmo tempo, deriva compensada, reconexão, vaga fixa por nome (também quando reconecta antes de a sessão antiga fechar), pacotes autenticados (ADR 0003). e2e pela rede do container: 0 perdas, ~28 ms ida e volta. Escuta local ("ouvir o que chega") com e2e: nível igual ao recebido, volume sem reconectar. 🔧 Falta LAN real e escuta num fone real no Windows. |
| FR-09 Endpoints do sistema | 🟡 | Sem cabo virtual (ADR 0004): plugin "Sona" do OBS (testado com o libobs 30 real) e captura do áudio do sistema no bridge. Não aparece como microfone para outros programas. Plugin e instalador movidos para a estrutura do OBS 33 (`ProgramData\obs-studio\plugins\sona-obs\sona-obs.dll`; a `bin\64bit` é "Legacy" e deixa de carregar no OBS 34, previsto para ~ago/2027; fonte: obsproject.com/kb/legacy-plugin-developer-info, lido em 2026-12-08). O plugin é só de áudio: não usa `gs_image_file` nem `monitoring_type`. Não testado com o OBS 33 real (o teste local usa o libobs 30). 🔧 Falta testar no Windows (instalador, OBS 33, loopback). |
| Perfil Ui24R (numeração da mesa) | 🟡 | `audio/ui24r.rs`, `apply_desk_layout`: mapa USB do manual V1.0 (p. 101), canais na numeração da mesa, migração de instalações antigas com testes. 🔧 Confirmar o mapa na mesa real. |
| FR-13 Player multitrack | 🟡 | ADR 0009. Testes: decodificação e conversão 44,1→48 kHz (`player::decode`), fila de tempo real, busca e fim (`audio::player_rt`), fluxo completo (`player::toca_soma_e_fone`), canais na mesa (`canais_do_player_seguem_o_modo`). e2e FR-13: envio, canal "Player" com nível, click só no fone, fim sozinho, 0 falhas do disco, faixa por canal. Carga com 7 faixas: ver `docs/evidence`. 🔧 Falta tocar no Windows com a Ui24R; marcadores de partes não feitos. |
| Player: tom, saída por faixa, mute geral, partes, atalhos | 🟡 | `player::pitch` (seno +6 semitons dá ~622 Hz, mesma duração), `player::dest_tests` (destino, partes, preparo do tom ponta a ponta). Tela conferida no navegador com música de teste. Biblioteca por pastas com importação conferida (`player::library`, 3 testes; tela conferida no navegador). Google Drive não feito (precisa de conta Google autorizada). Partes lidas dos marcadores `cue `/`labl` do WAV na importação (`player::markers`, 3 testes; só WAV, não lê AIFF/FLAC). Palavras de click/guia e de faixas sem tom editáveis (`Library.cue_words`, `no_pitch_words`). Não medido: custo de CPU do preparo e da importação no Windows. |
| FR-10 Persistência e cenas | ✅ | e2e: reinício restaura mix e cenas; entrada ausente vira aviso visível e o motor roda; estado corrompido não derruba. |
| Cenas: escopo, Recall Safe, ordem, música ligada | ✅ | `state::scene_tests` (6 testes: escopo, safe vence escopo, fonte só com escopo, atualizar respeita escopo, ordem e música, cena antiga). e2e: tests/e2e/acceptance.mjs. |
| Configurações: Áudio, Mesa, Biblioteca e nuvem, Player, Show, Atalhos, Aparência, Acesso, Sobre | ✅ | Telas conferidas no navegador. Aparência: tema (Violeta, Grafite, Carvão), zoom e menu do botão direito (só neste navegador). Mesa: mostra o aparelho principal. Saída padrão do Player e palavras de reconhecimento em Player. Cache da janela: botão em Sobre (limpa Cache Storage e recarrega) e item da bandeja que limpa os dados do WebView2 (`clear_all_browsing_data`); só compilado, não executado no Windows. Google Drive: NÃO conecta; a tela diz isso. Código pronto na branch `google-drive` (fora da main por decisão: login simples exige projeto do Sona no Google Cloud; ver ADR 0010 naquela branch). |
| Saídas em gaveta retrátil na mesa | ✅ | Tela conferida no navegador (fechada: faixa com "no ar" e medidores; aberta: os buses; lembra o estado após recarregar). Vermelho só em "no ar" e clip. Sem teste automatizado de tela. Não feito: botão "expandir" para uma tela cheia de saídas (opção B do mock; não pedido). |
| Show: cópias e restauração | ✅ | `state::backup_tests` (3 testes: ida e volta de mix e cenas, nome fora da lista recusado, limite de 30). Rotas `/api/show/*`; tela em Configurações → Show. Restaurar guarda antes o estado atual. e2e: tests/e2e/acceptance.mjs. |
| Mesa: detalhes à direita, lista de canais, cor, largura, mini-EQ, seleção múltipla | ✅ | `spectrum::tests` (2), `dsp::espectro_do_canal_vigiado...` (tom de 2 kHz acende a faixa certa só no canal vigiado), `dsp::cor_do_canal_so_aceita_hex`, `realtime::process_nao_aloca...` (agora também com o analisador ligado), `channelColor.test.ts`, e2e (espectro nos medidores e cor validada). Telas conferidas no navegador em 1366×768 e 1366×620 nos temas Violeta e Grafite (sem rolagem da página; erros de console: nenhum); capturas em `docs/evidence/screenshots/nova-mesa/` (2026-12-13, container de teste, servidor simulado; não testado: Windows, tablet, mesa real). Corrige também a luz C da faixa, que nunca acendia (o servidor manda a redução em dB positiva). Não feito: envio por canal na faixa além de liga/desliga, pan em botão giratório, janela com mais de um navegador vigiando canais diferentes (último vence). |
| Atualização automática (como no Lumo) | 🟡 | `sona-update` (6 testes: baixa e confere, mesmo build, sha256 errado, sem publicação, dev/sem endereço, instalar sem atualização), `tests/update.rs` (API: 401 sem sessão, 409 sem atualização, conferir agora, instalar só com atualização pronta e só local) e e2e (servidor de linha de comando: desligado, 404 ao instalar). Fluxo com servidor de publicação falso. **Não testado:** instalador real no Windows (flags `/S /R` confirmadas só no código do `tauri-bundler` 2.8.1, o CI usa o CLI 2.12.6), UAC do Bridge, SmartScreen, e a publicação no GitHub (primeira execução do workflow na `main`). Publicação: Release fixa `sona` no repositório público `geovanelourenco/lumoverso` (precisa do secret `LUMOVERSO_RELEASES_TOKEN`; sem ele o passo avisa e não publica). |
| Grupos DCA, Mute Safe, mutar todos, abas Segurança e Plug-ins no canal | ✅ | `config::dca_tests` (5), `state::backup_tests::grupos_dca...`, `routing::dca_move_e_cala_os_membros_no_motor` (mede o nível na saída). DCA soma ao fader dos membros e cala (menos Mute Safe) na compilação do plano; barra "Grupos" na mesa; "Mutar todos" respeita a tag filtrada e o Mute Safe. A aba Plug-ins lista só os módulos do Sona (sem VST/CLAP, de propósito). e2e: tests/e2e/acceptance.mjs. |
| FR-11 Recuperação de falhas | 🟡 | Entrada ausente vira silêncio; principal que falta ou cai é trocado pelo relógio interno e reaberto a cada ~3 s; secundário que cai é reaberto sozinho; console reconecta sozinho. Falta fade na volta e validação com USB real. 🔧 |
| FR-12 Descoberta e autenticação | 🟡 | Primeira configuração e Configurações pela interface: senha de acesso remoto (sem ela, pedidos da rede são recusados) e senha do app (opcional, neste computador). Troca encerra sessões; bloqueio após 5 erros; recuperação pela linha de comando. e2e com pedidos reais pelo IP da rede (11 verificações). Descoberta por mDNS (`sona.local`, lista no bridge, reencontra quando o IP muda). Falta HTTPS fora da LAN; dois servidores na mesma rede disputariam `sona.local` (o bridge lista os dois pelo nome). |

## Segurança de operação

| Item | Estado |
|---|---|
| Ciclo no grafo recusado | ✅ motor + e2e |
| Retorno de PA nasce desligado, ligar pede confirmação | ✅ |
| Aviso de laço pela mesa | ✅ `aviso_de_laco_pela_mesa` |
| Solo nunca afeta transmissão ou PA | ✅ por construção e por teste |
| PA físico independe do servidor | 🔧 arquitetura garante (servidor só lê USB e devolve retornos); validar na igreja |

## Metas de engenharia (medidas, não afirmadas)

| Meta | Estado |
|---|---|
| 24 mono + 4 estéreo de rede, ≥ 4 buses estéreo | 🟡 bench: 7 % do orçamento a 128 amostras, média. Picos isolados acima do orçamento sem prioridade de tempo real. Ver `docs/evidence`. |
| Latência LAN < 20 ms | 🟡 ~14 ms por sentido sem rede física (fila 12 ms + pacote 2,5 ms + bloco); 🔧 medir na LAN |
| Rede dos bridges: perfis, proteção contra perda, tabela de latência, veredito | 🟡 | `sona-net`: redundância no pacote (cada pacote repete o anterior, sinalizador no byte 7, coberto pela assinatura), `Rx` remonta e recupera; teste com 10 % de perda aleatória em 1000 pacotes (recupera as isoladas, só pares seguidos viram silêncio). Perfis (`NET_PROFILES`) valem no servidor e no bridge (vêm no `bridge.ok`). Vista Áudio: perfil, proteção, tabela de latência estimada, contadores por bridge (perdidos, recuperados, atrasados, falhas da fila) e veredito (`netVerdict`, 8 testes). e2e passa com e sem a proteção (`SONA_E2E_REDUNDANCY=1`), sem perdas no loopback. 🔧 Não medido em Wi-Fi real; a latência é estimada, não medida. |
| 2 h sem underrun | 🔧 precisa do hardware alvo |
| Entrada da mesa sem dados (robotizado) | 🟡 reserva ajustável e adaptativa na fila de entrada (`InputGate`, 3 testes); contadores na vista Áudio. 🔧 Não medido no Windows: ler `input_starved` e `input_reserve` em `/api/health` durante o problema. |

## Próximos passos (ordem proposta)

1. Bancada com a Ui24R em Linux e Windows (ADR 0002) — pede acesso ao hardware.
2. Prioridade de tempo real na thread de áudio e novo bench.
3. Validar os instaladores num Windows real (instalação, firewall, autostart).
4. Grupos DCA depois que o grafo estiver estável.
