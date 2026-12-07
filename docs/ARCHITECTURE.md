# Arquitetura

## Visão geral

Tipo Jarvis usa Tauri 2 como shell desktop, Rust como núcleo, SQLite como
persistência, Python como executor de automações e Groq como modelo de chat.
A interface TypeScript chama comandos Tauri; o Rust aplica segurança antes de
iniciar subprocessos Python.

## Fluxo de mensagem

1. A UI cria ou abre uma conversa e chama `send_message`.
2. O Rust persiste a mensagem do usuário.
3. Intenções locais de notas e memória podem ser resolvidas sem Groq.
4. Para perguntas gerais, o Agent Engine envia histórico limitado, memória
   relevante e skills relevantes ao endpoint Groq.
5. Tool calls retornam para o Rust, que valida operação/recurso/permissão.
6. O Python recebe uma capability curta, valida HMAC e executa a operação.
7. Resultado, tarefa e execução são registrados no SQLite.

## Camadas

- `src/agent/`: integração Groq, planning textual e execução de subagentes.
- `src/interaction/`: turno de conversa e intenções locais.
- `src/security/`: políticas, grants, capabilities e auditoria.
- `src/storage/`: SQLite, conversas JSON e logs.
- `src/memory/`: memória categorizada e recuperação contextual.
- `src/monitor.rs`: snapshots de tarefas, ferramentas e eventos.
- `src/skills/`: validação e conteúdo Markdown de skills.
- `src/tools/`: descritores e despacho de ferramentas.
- `automations/`: automações Python.
- `ui/src/`: interface desktop.
- `src-tauri/src/main.rs`: comandos, tray, voz e empacotamento.

## Limites importantes

- Subagentes são textuais; não possuem tools locais.
- O `memory` não envia histórico completo à Groq.
- Skills são dados externos não confiáveis; seu Markdown não é executado.
- Monitoramento usa snapshots SQLite a cada três segundos enquanto a página está
  aberta e recebe logs estruturados do backend por eventos Tauri. Os logs também
  são persistidos em JSONL com rotação limitada.
- Preferências de integração e runtime são centralizadas em `src/config.rs` e
  persistidas na tabela `settings`. Chaves de API ficam no cofre nativo do SO;
  o frontend recebe apenas o estado configurado, nunca o segredo salvo.
