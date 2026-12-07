# Configuração

## Configurações pela interface

Abra **Configurações → APIs e modelos de IA → Groq** para salvar a chave no
cofre de credenciais do sistema operacional. No Windows, isso usa o Windows
Credential Manager; macOS e Linux usam os cofres nativos disponíveis. O modelo
é salvo nas configurações locais do Jarvis. A interface nunca recupera nem
exibe uma chave já salva; a opção Mostrar/Ocultar controla apenas o texto ainda
digitado. Use **Testar conexão** para validar a chave e a disponibilidade do
modelo. Remover a chave também desativa o uso de uma chave antiga do ambiente.
As preferências e credenciais usam identificadores por provedor para permitir
adicionar outros serviços à mesma estrutura.

As credenciais são enviadas somente à API oficial `api.groq.com` para chamadas
do modelo e para o teste de conexão. Elas não são gravadas em logs nem no banco
de configurações.

## Arquivo `.env`

O arquivo `.env` continua disponível para desenvolvimento e compatibilidade:

```bash
cp .env.example .env
```

Nunca envie `.env`, chaves ou tokens ao Git.

## Variáveis

```dotenv
GROQ_API_KEY=sua_chave_aqui
GROQ_MODEL=seu_modelo
GROQ_BASE_URL=https://api.groq.com/openai/v1
JARVIS_NAME=Tipo Jarvis
JARVIS_LANGUAGE=pt-BR
VOSK_MODEL_PATH=
```

- `GROQ_API_KEY`: opcional no desktop quando configurada na interface; continua
  sendo aceita como fallback para desenvolvimento.
- `GROQ_MODEL`: opcional no desktop; `GROQ_MODELS` é aceito como compatibilidade
  e usa o primeiro valor.
- `GROQ_BASE_URL`: opcional; usa HTTPS e o host oficial `api.groq.com`.
- `JARVIS_NAME`: opcional.
- `JARVIS_LANGUAGE`: opcional.
- `VOSK_MODEL_PATH`: opcional no Linux.

O Jarvis desktop usa o modelo salvo na interface. Em execução pela linha de
comando, o modelo é escolhido por `GROQ_MODEL` ou pelo primeiro item de
`GROQ_MODELS`. Configuração `.env` por usuário:

- Linux: `${XDG_CONFIG_HOME:-$HOME/.config}/tipo-jarvis/.env`
- Windows: `%APPDATA%\Tipo Jarvis\.env`

Altere a configuração antes de iniciar o processo. Erros de chave, modelo ou
conectividade são exibidos pela interface quando uma conversa requer Groq.
