# Armazenamento

## SQLite

Na abertura, `Storage::open` cria diretórios e executa `sqlx::migrate!` sobre
`migrations/*.sql`. O banco é `database/jarvis.db`.

Aplicativo Tauri:

- Windows: `%APPDATA%\dev.tipo.jarvis`;
- Linux: `${XDG_DATA_HOME:-$HOME/.local/share}/dev.tipo.jarvis`.

Backend isolado:

- `data/database/jarvis.db`.

## Estrutura local

- `database/`: SQLite.
- `conversations/`: JSON de conversas por ano/mês.
- `logs/system.log`: eventos JSONL.
- `logs/jarvis.log`: diagnóstico do executável, com timestamp, nível e contexto;
  rotaciona em 1 MiB e mantém até três arquivos anteriores. Também pode ser
  aberto ou consultado em Configurações → Logs do aplicativo.
- `skills/`: `SKILL.md` e `metadata.json`.
- `modifications/`: diretório reservado.

## Memória

Memória persistente fica em `memory_entries`, categorizada como personal,
preference, project, instruction ou fact. A UI permite criar/remover e o
Agent Engine recupera apenas registros relevantes por termos da solicitação.

## Backup

Feche o aplicativo e copie a raiz completa de dados junto com o `.env`,
preferencialmente armazenado em local criptografado.

Não altere o banco ou JSON enquanto o processo está aberto. Não apague `data/`
para atualizar o projeto.
