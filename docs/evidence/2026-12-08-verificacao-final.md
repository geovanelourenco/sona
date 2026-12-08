# Verificação completa — 2026-12-08

Máquina: container Linux 6.18 x86_64, 4 CPUs, rustc 1.97.0, Node 22.23.5 (VM
compartilhada; não é o Windows nem a Ui24R).

Comandos (os de CLAUDE.md), todos com código de saída 0:

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test   # 96 testes, 0 falhas
(cd apps/mixer-web && npm run typecheck && npm test && npm run build)          # 14 testes
cargo build --release -p sona-server -p sona-bridge && node tests/e2e/acceptance.mjs   # 27/27
SONA_E2E_REDUNDANCY=1 node tests/e2e/acceptance.mjs                            # 23/23 (na época, antes das novas verificações)
```

O que isto prova: lógica, protocolo, telas e o fluxo servidor↔bridge pelo
loopback do container.

O que isto NÃO prova:

- Nada foi medido no Windows nem com a Ui24R (robotização, ASIO, instalador).
- Latência: o loopback do container deu de 25 a 50 ms de ida e volta em
  execuções diferentes; a tabela da tela é uma estimativa por conta, não medida.
- A proteção contra perda foi testada com perda simulada no código
  (`sona-net`, 1000 pacotes, 10 % de perda aleatória), não em Wi-Fi real.
- Plugin do OBS: testado com o libobs 30; não com o OBS 33. O novo layout de
  pastas segue a documentação oficial (obsproject.com/kb/legacy-plugin-developer-info,
  lida em 2026-12-08), mas o instalador não foi rodado num Windows.
- A verificação `FR-08 … falhas depois de a fila se adaptar` falhou 1 vez em 5
  execuções seguidas neste container (pausas de agendamento da VM; o teste já
  documenta essa sensibilidade). As outras 4 passaram.
