# ADR 0010 — Google Drive na biblioteca do Player

- Estado: aceita (2026-12-08). Implementada; login real ainda não validado.

## Contexto

As músicas multitrack da igreja ficam no Google Drive. Hoje a biblioteca só lê
pastas do computador. O servidor roda no PC da igreja e pode não ter o Drive
sincronizado.

## Decisão

- OAuth 2.0 de "app instalado": PKCE (S256), retorno em loopback
  `http://127.0.0.1:<porta do Sona>/…/callback`, `state` aleatório de uso único
  com validade de 10 minutos. Escopo mínimo: `drive.readonly`.
- O Sona não traz credencial própria: cada instalação usa o ID e o segredo do
  Google Cloud do usuário. Evita verificação de app pelo Google e não deixa
  segredo no instalador. Contrapartida: configuração manual única.
- Segredo e tokens ficam em `data/cloud/gdrive.json` (0600 no Unix). A API
  nunca os devolve. Configurar, entrar e sair só valem do computador do
  servidor (o navegador volta para 127.0.0.1; o segredo não passa pela rede).
- Cliente HTTP: `ureq` (bloqueante, rustls), em threads/`spawn_blocking`; o
  motor de áudio não é tocado. As URLs do Google são configuráveis no código
  para o teste usar um servidor falso em 127.0.0.1.
- Importar = baixar para `data/cloud/tmp`, reaproveitar `import_files` (a mesma
  conferência da importação local) e apagar os temporários. Roda em segundo
  plano com estado consultável.

## Consequências

- Só leitura: o Sona nunca altera o Drive.
- O login só funciona com o navegador no computador do servidor.
- Não medido: tempo de download real, limites de cota da API, comportamento com
  Drives compartilhados grandes. Validação com conta real pendente.
