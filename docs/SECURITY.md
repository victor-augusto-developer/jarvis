# Segurança e permissões

## Modos

- `full_autonomy`: executa operações não críticas sem prompt.
- `interactive`: requer aprovação quando não existe grant correspondente.
- `read_only`: permite leitura/listagem apenas em locais confiáveis.

Exclusão, encerramento de processo e instalação são críticas e só recebem
aprovação de uma única operação.

## Autorizações

O backend Rust descreve operação e recurso, calcula risco e consulta grants.
Somente a UI pode registrar uma decisão do usuário. Uma IA não concede grants.

Escopos disponíveis:

- uma operação;
- uma tarefa;
- a sessão atual;
- permanente até revogação.

Grants de uma operação expiram em cinco minutos. Capabilities HMAC para Python
expiram em 30 segundos e são vinculadas a operação, recurso e ID único.

## Proteções

- Caminhos `.env`, `.ssh`, `.aws`, credenciais, chaves privadas e equivalentes
  são bloqueados.
- Python valida assinatura, operação, recurso, expiração e replay.
- O limite de arquivos processados é aplicado antes de leitura/escrita.
- Solicitações pendentes são canceladas na inicialização.
- Histórico de decisões e resultados fica no SQLite.

## Operação segura

Revogue grants permanentes após concluir tarefas. Use somente leitura quando
não precisar alterar arquivos. Faça backup antes de autorizar exclusões.
