# Configuração

## Configurações pela interface

Abra **Configurações → APIs e modelos de IA → Groq** para salvar a chave no
cofre de credenciais do sistema operacional. No Windows, isso usa o Windows
Credential Manager; macOS e Linux usam os cofres nativos disponíveis. O modelo
e o endpoint permitido são salvos nas configurações locais do Jarvis. A
interface nunca recupera nem exibe uma chave já salva; Mostrar/Ocultar controla
apenas o texto ainda digitado. Use **Testar conexão** para validar a chave e a
disponibilidade do modelo. Remover a chave também desativa o uso de uma chave
antiga do ambiente. As preferências e credenciais usam identificadores por
provedor para permitir adicionar outros serviços à mesma estrutura.

As credenciais são enviadas somente à API oficial `api.groq.com` para chamadas
do modelo e para o teste de conexão. Elas não são gravadas em logs nem no banco
de configurações.

Em **Configurações → Identidade e voz**, configure o nome e idioma das respostas
e, no Linux, o caminho do modelo Vosk. Nome e idioma são aplicados na próxima
requisição. O caminho do modelo é lido quando o reconhecimento de voz inicia;
reinicie o listener de voz para aplicar uma troca enquanto ele estiver ativo.

O painel **Monitoramento** reúne estado do backend, armazenamento, configuração
da IA e voz, operações recentes e logs em tempo real. Os filtros INFO, DEBUG,
WARN e ERROR não alteram a gravação local dos logs. Os detalhes técnicos de um
erro podem ser copiados; **Abrir pasta de logs** abre o arquivo JSONL local.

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

| Variável | Configuração dentro do aplicativo | Persistência / aplicação |
| --- | --- | --- |
| `GROQ_API_KEY` | APIs e modelos de IA → Groq → Chave de API | Cofre de credenciais do sistema; alterações valem na próxima chamada |
| `GROQ_MODEL` | APIs e modelos de IA → Groq → Modelo | Preferências locais; alterações valem na próxima chamada |
| `GROQ_MODELS` | Compatibilidade legada: primeiro modelo da lista | Não é mais necessário; selecione o modelo na interface |
| `GROQ_BASE_URL` | APIs e modelos de IA → Groq → Endpoint da API | Preferências locais; HTTPS e host `api.groq.com` são obrigatórios |
| `JARVIS_NAME` | Identidade e voz → Nome do assistente | Preferências locais; próxima requisição |
| `JARVIS_LANGUAGE` | Identidade e voz → Idioma das respostas | Preferências locais; próxima requisição |
| `VOSK_MODEL_PATH` | Identidade e voz → Pasta do modelo Vosk | Preferências locais; aplicado na próxima inicialização do listener |

As variáveis acima são mantidas como fallback para instalações antigas e
desenvolvimento. Depois que os valores são salvos na interface, as preferências
locais têm precedência. Uma chave removida pela interface não volta a ser usada
do ambiente.

`JARVIS_CAPABILITY_KEY` não é uma configuração do usuário: o backend cria uma
capability temporária e a injeta somente no processo Python que executa uma
operação. Variáveis como `HOME`, `APPDATA` e `XDG_CONFIG_HOME` são usadas pelo
sistema operacional para localizar dados e não são configurações funcionais do
Jarvis.

O Jarvis desktop usa as preferências salvas na interface. Em execução pela
linha de comando, os valores ainda podem ser fornecidos pelo ambiente.
Configuração `.env` por usuário:

- Linux: `${XDG_CONFIG_HOME:-$HOME/.config}/tipo-jarvis/.env`
- Windows: `%APPDATA%\Tipo Jarvis\.env`

Erros de autenticação, detalhes retornados pela API e falhas de conexão são
exibidos na interface e registrados com o módulo responsável. A chave nunca é
incluída nos logs.
