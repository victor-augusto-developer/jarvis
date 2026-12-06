# Configuração

## Arquivo `.env`

Para desenvolvimento, crie o arquivo na raiz:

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

- `GROQ_API_KEY`: obrigatória.
- `GROQ_MODEL`: obrigatória; `GROQ_MODELS` é aceito como compatibilidade.
- `GROQ_BASE_URL`: opcional, HTTPS obrigatório.
- `JARVIS_NAME`: opcional.
- `JARVIS_LANGUAGE`: opcional.
- `VOSK_MODEL_PATH`: opcional no Linux.

O modelo é escolhido por `GROQ_MODEL` ou pelo primeiro item de
`GROQ_MODELS`. Configuração por usuário:

- Linux: `${XDG_CONFIG_HOME:-$HOME/.config}/tipo-jarvis/.env`
- Windows: `%APPDATA%\Tipo Jarvis\.env`

Altere a configuração antes de iniciar o processo. Erros de chave, modelo ou
conectividade são exibidos pela interface quando uma conversa requer Groq.
