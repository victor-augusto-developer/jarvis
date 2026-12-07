# Tipo Jarvis

Tipo Jarvis é um assistente pessoal desktop com interface Tauri, núcleo Rust,
interface TypeScript/HTML/CSS e automações locais Python. O objetivo do projeto
é conversar com o usuário, manter notas e conversas, controlar um conjunto
limitado de operações no computador e aplicar aprovação antes de ações com risco.

Este README descreve o estado implementado no repositório. Recursos reservados
ou apenas visuais, como scheduling e subagentes com ferramentas locais, não são
apresentados como concluídos.

## Funcionalidades implementadas

- Conversas persistentes em SQLite e arquivos JSON locais.
- Integração com API compatível de chat da Groq.
- Histórico de conversas, criação de títulos e recuperação de mensagens.
- Anotações com criação, busca, edição e confirmação de exclusão.
- Interface desktop com tema claro/escuro, notas, skills e configurações.
- Ferramentas locais para:
  - consultar informações básicas do sistema;
  - abrir um aplicativo pelo nome;
  - listar, ler, criar, editar, mover e excluir arquivos e diretórios.
- Motor de segurança central com três modos de autorização.
- Solicitações de permissão persistidas, grants com escopo e auditoria SQLite.
- Execução Python protegida por capabilities HMAC de curta duração.
- Skills instaladas por URL HTTPS com validação de conteúdo e tamanho.
- Memória persistente categorizada e recuperação contextual limitada.
- Monitoramento local de tarefas, ferramentas e eventos em tempo real.
- Subagentes textuais especializados com limite de 4 tarefas e execução paralela.
- Reconhecimento de voz por Vosk no Linux e System Speech no Windows.
- Síntese de voz por `spd-say`, `espeak-ng`, `espeak` ou System Speech.
- Bandeja do sistema, minimizar/restaurar, notificações e inicialização automática.
- Backup manual dos arquivos locais de dados e do banco SQLite.

## Funcionalidades ainda não implementadas

As seguintes áreas não devem ser consideradas prontas:

- Agendamento de lembretes.
- Execução local por subagentes: subagentes são textuais e não possuem ferramentas
  Python/desktop neste build.
- Subagentes não podem cancelar uma chamada HTTP já enviada; o cancelamento atual
  marca tarefas como canceladas e bloqueia novas conclusões no painel.
- Gravação de `tool_calls` pelo motor de interação: existe o modelo SQLite,
  mas o fluxo atual não o usa de forma completa.
- Suporte de voz desktop validado em hardware não testado.

## Tecnologias e arquitetura

| Camada | Tecnologia |
|---|---|
| Desktop | Tauri 2 |
| Núcleo | Rust 2021, Tokio, SQLx, SQLite |
| HTTP Groq | `reqwest`, API OpenAI-compatible |
| Interface | TypeScript 5, Vite 7, HTML, CSS |
| Automação local | Python 3 |
| Voz Linux | Vosk e SoundDevice |
| Voz Windows | Windows PowerShell + System.Speech |
| TTS | Speech Dispatcher, eSpeak ou System.Speech |

Fluxo principal:

1. O frontend TypeScript chama um comando Tauri.
2. O comando Rust valida a conversa, configuração ou operação solicitada.
3. Mensagens normais passam pelo `Agent Engine` e pela API da Groq.
4. Quando a Groq solicita uma ferramenta, o Rust gera uma operação autorizada.
5. O `PermissionManager` aplica o modo de segurança, grants, escopos e risco.
6. O Rust inicia o processo Python somente após emitir uma capability.
7. Python valida HMAC, operação, recurso e replay antes de executar.
8. SQLite e JSON recebem o resultado, quando aplicável.

Estrutura conceitual:

- **Agent Engine:** [src/agent/](src/agent/) — integração
  com Groq e execução de tool calls.
- **Interaction Engine:** [src/interaction/](src/interaction/) —
  intenção local de notas e persistência de turnos.
- **Security/Permission Manager:** [src/security/](src/security/) —
  modos, grants, capabilities, fila e auditoria.
- **Skills Engine:** [src/skills/](src/skills/) — download,
  validação, armazenamento e gerenciamento de `SKILL.md`.
- **Storage Engine:** [src/storage/](src/storage/) —
  SQLite, JSON por conversa e logs.
- **Python Automation:** [automations/](automations/) —
  ferramentas locais executadas após autorização.
- **Desktop UI:** [ui/](ui/) — TypeScript, HTML e CSS.
- **Tauri Desktop:** [src-tauri/](src-tauri/) — comandos,
  bandeja, voz, configuração e empacotamento.

Documentação técnica específica:

- [Arquitetura](docs/ARCHITECTURE.md)
- [Instalação](docs/INSTALLATION.md)
- [Configuração](docs/CONFIGURATION.md)
- [Segurança](docs/SECURITY.md)
- [Armazenamento](docs/STORAGE.md)
- [Skills](docs/SKILLS.md)
- [Voz](docs/VOICE.md)
- [Desenvolvimento](docs/DEVELOPMENT.md)

## Sistemas suportados

| Plataforma | Estado |
|---|---|
| Linux x64 | Build Tauri `cargo check` validado neste ambiente após instalação de GTK/WebKit/AppIndicator |
| Windows x64 | Código implementado; não validado neste ambiente, sem cross-compilation MinGW configurada |
| macOS | Não suportado pelo projeto atual; o voice engine declara explicitamente ausência de suporte |

Ubuntu/Debian e Fedora têm comandos documentados abaixo. Outras distribuições
podem funcionar se fornecerem pacotes equivalentes de GTK 3, WebKitGTK 4.1,
AppIndicator, librsvg e compilador C/C++. Isso não foi validado.

## Requisitos

Versões mínimas diretamente referenciadas pelo projeto:

| Ferramenta | Requisito | Observação |
|---|---|---|
| Rust | rust-version 1.81 | Use a toolchain stable mais recente |
| Cargo | incluso no Rustup | Gerencia dependências Rust |
| Node.js | Vite 7 exige Node 20.19+ ou 22.12+ | Recomendado Node 22 LTS |
| npm | compatível com Node.js instalado | O projeto possui `package-lock.json` |
| Python | 3.10+ recomendado | Não há uma versão mínima declarada no código |
| pip | incluso no Python | Necessário para Vosk/SoundDevice |
| Tauri CLI | `@tauri-apps/cli` 2 em `package.json` | Instalado por `npm ci` |
| C/C++ build tools | necessárias pelo Tauri e crates nativos | Não misture toolchains mínimas |

`Cargo.toml` declara Rust 1.81 e os crates. `Cargo.lock` fixa a resolução Rust.
`package.json` declara os pacotes frontend e Tauri. `package-lock.json`
deve ser usado para reprodução. Não existe atualmente `requirements.txt`,
`pyproject.toml` ou ambiente virtual obrigatório no repositório; os módulos
Python opcionais são instalados diretamente ou por pip.

## Instalação no Windows

Use PowerShell como administrador apenas para instalar dependências globais.
Execute os comandos do projeto em um PowerShell ou CMD normal.

### 1. Instale Rust e ferramentas C++

Instale Rust:

```powershell
winget install --id Rustlang.Rustup -e
rustup default stable
rustup update
rustc --version
cargo --version
```

Instale o Microsoft C++ Build Tools pelo Visual Studio Installer e selecione
“Desktop development with C++”. Verifique também que o Windows 10 SDK ou mais
novo está selecionado. Abra um novo terminal após a instalação.

### 2. Instale Python e Node.js

Use versões estáveis com instalador ou winget:

```powershell
winget install --id Python.Python.3.12 -e
winget install --id OpenJS.NodeJS.LTS -e
py --version
python --version
node --version
npm --version
```

Reinstale o terminal se `python`, `node` ou `npm` não forem encontrados.

### 3. Instale/valide o WebView2

O WebView2 é necessário ao Tauri 2 no Windows. Versões atuais do Windows 10/11
geralmente já o incluem. Confirme pela página de “Microsoft Edge WebView2
Runtime”. Não documentamos uma versão mínima não declarada pelo projeto.

### 4. Clone o projeto

```powershell
git clone https://github.com/victor-augusto-developer/jarvis.git
cd jarvis
```

### 5. Instale as dependências

```powershell
npm ci
python -m pip install --upgrade pip vosk sounddevice
cargo fetch
```

`vosk` e `sounddevice` são necessários apenas para voz no Linux Vosk. No
Windows Speech, não instale esses módulos para STT; eles não são usados pelo
engine de voz Windows.

### 6. Configure o ambiente

PowerShell:

```powershell
Copy-Item .env.example .env
notepad .env
```

CMD:

```bat
copy .env.example .env
notepad .env
```

Preencha o `.env` conforme a seção de configuração abaixo.

### 7. Execute em desenvolvimento

Aplicativo completo:

```powershell
npm exec tauri -- dev
```

O comando inicia o Vite e o processo Tauri. Não execute separadamente
`npm run dev` e `cargo run` para usar o aplicativo completo.

### 8. Gere um instalador Windows

```powershell
npm run build
npm exec tauri -- build
```

Saídas típicas em `src-tauri\target\release\bundle\`:

- `msi\Tipo Jarvis_1.0.0_x64_en-US.msi`
- `nsis\Tipo Jarvis_1.0.0_x64-setup.exe`

Os nomes exatos podem variar conforme arquitetura e versão do instalador.
Execute o MSI/EXE gerado e abra “Tipo Jarvis” no menu Iniciar.

Não instalamos ou testamos cross-compilation Windows neste ambiente.

## Instalação no Linux

Estado: somente Ubuntu/Debian e Fedora possuem pacotes documentados nesta
seção com base nas dependências usadas pelo projeto. Builds e hardware não
foram validados nesta máquina.

### Ubuntu/Debian

```bash
sudo apt update
sudo apt install -y \
  build-essential pkg-config curl git \
  libgtk-3-dev libwebkit2gtk-4.1-dev \
  libappindicator3-dev librsvg2-dev patchelf \
  python3 python3-pip python3-venv portaudio19-dev
```

Rust:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
rustup default stable
rustup update
rustc --version
cargo --version
```

Node.js: use Node 22 por nvm ou pelo gerenciador disponível:

```bash
curl -o- https://raw.githubusercontent.com/nvm-sh/nvm/v0.40.1/install.sh | bash
source "$HOME/.nvm/nvm.sh"
nvm install 22
nvm use 22
node --version
npm --version
```

O vínculo do nvm acima é uma opção de instalação, não uma dependência
do projeto. Confirme o script diretamente antes de executá-lo em ambientes
controlados.

### Fedora

```bash
sudo dnf install \
  gcc gcc-c++ make pkgconf-pkg-config curl git \
  gtk3-devel webkit2gtk4.1-devel \
  libappindicator-gtk3-devel librsvg2-devel patchelf \
  python3 python3-pip python3-devel portaudio-devel
```

Rust e Node seguem os mesmos procedimentos acima. Fedora pode exigir nomes
equivalentes adicionais para AppIndicator/WebKit conforme a release.

### Arch e outras distribuições

Instale pacotes equivalentes para GTK 3, WebKitGTK 4.1, AppIndicator,
librsvg2, patchelf, PortAudio e ferramentas C/C++. A compatibilidade não é
declarada ou testada até que o build Tauri completo seja aprovado.

### Clone e dependências

```bash
git clone https://github.com/victor-augusto-developer/jarvis.git
cd jarvis
npm ci
python3 -m pip install --user --upgrade pip vosk sounddevice
cargo fetch
```

Em sistemas com Python gerenciado por PEP 668:

```bash
python3 -m venv .venv
source .venv/bin/activate
python -m pip install --upgrade pip vosk sounddevice
```

### Configure e execute

```bash
cp .env.example .env
${EDITOR:-nano} .env
npm exec tauri -- dev
```

Backend Rust isolado:

```bash
cargo run
```

Esse comando inicializa `data/` e termina após imprimir a inicialização.
Ele não abre a janela Tauri nem executa toda a interface.

### Pacotes Linux

```bash
npm run build
npm exec tauri -- build
```

Saídas possíveis em `src-tauri/target/release/bundle/`:

- `deb/*.deb`
- `rpm/*.rpm`
- `appimage/*.AppImage`

O conjunto disponível depende das ferramentas instaladas e da distribuição.
Instale conforme o formato disponível:

```bash
# Debian/Ubuntu
sudo apt install ./src-tauri/target/release/bundle/deb/*.deb

# Fedora
sudo dnf install ./src-tauri/target/release/bundle/rpm/*.rpm

# AppImage
chmod +x src-tauri/target/release/bundle/appimage/*.AppImage
./src-tauri/target/release/bundle/appimage/*.AppImage
```

## Configuração de APIs e modelos

No aplicativo desktop, configure a API da Groq em **Configurações → APIs e
modelos de IA**. A chave fica no cofre de credenciais do sistema operacional
(Windows Credential Manager no Windows), e o modelo fica nas configurações
locais. A chave não é mostrada novamente após salvar nem incluída em logs.
**Testar conexão** verifica a autenticação e a disponibilidade do modelo.

## Configuração do `.env`

Crie o arquivo na raiz para execução em desenvolvimento:

```bash
cp .env.example .env
```

No Windows, o programa também procura em
`%APPDATA%\Tipo Jarvis\.env`.

No Linux, procura em `${XDG_CONFIG_HOME:-$HOME/.config}/tipo-jarvis/.env`.
Exemplo, usando apenas valores fictícios:

```dotenv
GROQ_API_KEY=sua_chave_aqui
GROQ_MODEL=seu_modelo
GROQ_BASE_URL=https://api.groq.com/openai/v1

JARVIS_NAME=Tipo Jarvis
JARVIS_LANGUAGE=pt-BR
```

Variáveis:

| Variável | Necessidade | Comportamento |
|---|---|---|
| `GROQ_API_KEY` | Opcional no desktop | Fallback de desenvolvimento enviado à Groq |
| `GROQ_MODEL` | Opcional no desktop | Nome do modelo usado na API |
| `GROQ_MODELS` | Compatibilidade | Alternativa aceita pelo parser; usa o primeiro valor |
| `GROQ_BASE_URL` | Opcional | Padrão `https://api.groq.com/openai/v1`; host oficial HTTPS obrigatório |
| `JARVIS_NAME` | Opcional | Padrão `Tipo Jarvis` |
| `JARVIS_LANGUAGE` | Opcional | Padrão `pt-BR` |
| `VOSK_MODEL_PATH` | Voz Linux opcional | Caminho de um modelo Vosk |

O arquivo `.env` está no `.gitignore` e nunca deve ser enviado ao Git. Não use
o arquivo para colocar a chave em código-fonte, logs ou capturas. No desktop,
as alterações feitas pelas configurações entram em vigor nas próximas
solicitações sem reiniciar o aplicativo.

## Instalação das dependências

### Rust

```bash
cargo fetch
cargo build
```

O Cargo usa `Cargo.toml` e `Cargo.lock`. Não execute `cargo add` ou altere
versões sem atualizar e revisar os locks.

### Frontend

```bash
npm ci
npm run build
npm run preview
```

`npm run preview` serve o build frontend localmente, mas não inicia os comandos
Tauri nem o backend. Use-o apenas para inspeção da interface.

### Python

O projeto não usa um comando de download centralizado no momento.
Dependências básicas dos scripts:

```bash
python3 -m pip install --upgrade pip vosk sounddevice
```

Nos sistemas Windows, Python não precisa desses módulos para as automações
básicas atuais. O modelo Vosk é necessário somente no Linux STT.

### Nativas

- Linux: GTK 3, WebKitGTK 4.1, AppIndicator, librsvg2, patchelf e PortAudio.
- Windows: MSVC C++, Windows SDK, WebView2.
- Ambas: Rustup/Cargo, Node.js/npm e Python.

## Como executar

### Backend Rust isolado

```bash
cargo run
```

Ele usa `data/` como raiz de armazenamento em relação ao diretório atual,
carrega `.env` e grava o evento de inicialização. Para o aplicativo desktop,
use Tauri.

### Interface desktop completa

```bash
npm exec tauri -- dev
```

O Vite roda em `127.0.0.1:1420` e o Tauri inicia a janela e os comandos nativos.

### Testes

Rust:

```bash
cargo test
```

Python:

```bash
python3 -m unittest discover -s automations -v
```

Frontend de produção:

```bash
npm run build
```

Tauri:

```bash
cargo check --manifest-path src-tauri/Cargo.toml
```

No momento desta documentação, esse comando não passa em ambientes Linux sem
`gdk-3.0`, WebKitGTK e demais dependências nativas.

### Qualidade

```bash
cargo fmt --all -- --check
cargo clippy --all-targets
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
```

Não rode `clippy` ou Tauri sem as bibliotecas nativas instaladas e não trate
aviso ignorado como validação concluída.

## Compilação de produção

Frontend isolado:

```bash
npm run build
```

O resultado fica em `dist/`.

Aplicação desktop completa:

```bash
npm exec tauri -- build
```

Internamente o Tauri executa `npm run build` antes do empacotamento, conforme
`src-tauri/tauri.conf.json`.

Outputs Windows:

- `src-tauri/target/release/bundle/msi/`
- `src-tauri/target/release/bundle/nsis/`

Outputs Linux:

- `src-tauri/target/release/bundle/deb/`
- `src-tauri/target/release/bundle/rpm/`
- `src-tauri/target/release/bundle/appimage/`

Os instaladores dependem das ferramentas presentes no sistema de build.
Teste o conteúdo em uma máquina limpa antes de considerar uma release.

## Estrutura de pastas

```text
.
├── automations/                 Ferramentas Python e testes
├── migrations/                  Migrações SQLx do SQLite
├── src/
│   ├── agent/                   Groq, planner reservado e executor reservado
│   ├── interaction/             Turnos e intenções locais
│   ├── memory/                  Reservado; não persistente atualmente
│   ├── notes/                   CRUD de anotações
│   ├── security/                Modos, grants, auditoria e capabilities
│   ├── skills/                  Download e gerenciamento de skills
│   ├── storage/                 SQLite, JSON e logs
│   ├── tools/python.rs          Descrição e despacho autorizado ao Python
│   ├── config.rs                Variáveis de ambiente
│   ├── lib.rs                   Exportações da biblioteca
│   └── main.rs                  Executável Rust isolado
├── src-tauri/
│   ├── src/main.rs              Comandos desktop, voz e bandeja
│   ├── Cargo.toml               Dependências nativas Tauri
│   ├── build.rs                 Build script Tauri
│   └── tauri.conf.json          Janela, recursos e bundle
├── ui/
│   └── src/main.ts/styles.css   Interface desktop
├── data/                        Dados locais do backend Rust isolado
├── Cargo.toml/Cargo.lock        Núcleo Rust
├── package.json/package-lock.json Interface e CLI Tauri
└── README.md
```

## Banco de dados e armazenamento

### Inicialização

O `Storage::open` cria automaticamente:

- diretório raiz;
- `database/`;
- `conversations/`;
- `logs/`;
- `modifications/`.

As migrações em `migrations/*.sql` são executadas pelo SQLx na abertura do
storage. O banco fica em:

- backend isolado: `data/database/jarvis.db`;
- aplicativo Tauri: diretório `app_data_dir()` definido pelo Tauri para
  `dev.tipo.jarvis`, normalmente:
  - Windows: `%APPDATA%\dev.tipo.jarvis`;
  - Linux: `${XDG_DATA_HOME:-$HOME/.local/share}/dev.tipo.jarvis`.

Consulte o `app_data_dir()` no sistema real se o diretório acima não existir.
Não copie dados enquanto o aplicativo está aberto.

### Conversas e notas

- SQLite: conversas, mensagens, notas, settings, skills, eventos e segurança.
- SQLite: `memory_entries`, `agent_tasks`, `tool_executions` registram memória,
  tarefas e execuções.
- JSON: `conversations/<ano>/<mês>/conversation_<id>.json`.
- Logs JSONL: `<raiz>/logs/system.log`.
- Skills: `<raiz>/skills/<nome>/SKILL.md` e `metadata.json`.
- Modificações: diretório reservado em `<raiz>/modifications/`.

### Backup

1. Feche completamente o Tipo Jarvis.
2. Copie a raiz de dados inteira, não somente `jarvis.db`.
3. Inclua o `.env` somente em armazenamento criptografado.

Exemplo Linux para dados de desenvolvimento:

```bash
tar -czf tipo-jarvis-backup.tar.gz data
```

Exemplo Windows PowerShell para dados de desenvolvimento:

```powershell
Compress-Archive -Path .\data -DestinationPath tipo-jarvis-backup.zip
```

Para dados instalados, copie o diretório `app_data_dir()` mostrado pelo sistema.
Não coloque backups com `.env` dentro do repositório.

### Restauração

1. Feche o aplicativo.
2. Renomeie a pasta de dados antiga.
3. Restaure `database/`, `conversations/`, `logs/`, `skills/` e `modifications/`.
4. Restaure o `.env` no local correto.
5. Abra o aplicativo e confirme conversas, notas e segurança.

Os JSON não substituem o SQLite: mantenha ambos sincronizados. Não apague
`data/` para corrigir um problema a menos que esteja disposto a perder dados.

## Voz

### Linux

Instale e teste os módulos:

```bash
python3 -m pip install vosk sounddevice
python3 -c "import vosk, sounddevice; print('voice dependencies ok')"
```

Instale um modelo Vosk compatível com Português. O engine procura:

1. variável `VOSK_MODEL_PATH`;
2. `~/.local/share/tipo-jarvis/vosk-model`;
3. `/opt/tipo-jarvis/vosk-model`.

Exemplo:

```bash
export VOSK_MODEL_PATH="$HOME/.local/share/tipo-jarvis/vosk-model"
npm exec tauri -- dev
```

A enumeração tenta `wpctl`, `pactl` ou `arecord`.

Instale o TTS de sua preferência:

```bash
sudo apt install speech-dispatcher espeak-ng
```

### Windows

O STT usa `System.Speech` via PowerShell e o dispositivo padrão de entrada.
O TTS usa `System.Speech.Synthesis`. Nenhum `vosk` ou `sounddevice` é necessário
para STT/TTS Windows.

### Habilitação

1. Abra Configurações.
2. Ative “Reconhecer a palavra Jarvis”.
3. Opcionalmente habilite “Manter escuta em segundo plano”.
4. Clique no microfone na interface para iniciar/parar.
5. Use “Atualizar dispositivos de entrada” para visualizar fontes detectadas.

O timeout da palavra de ativação aceita 2–15 segundos. A escuta em segundo plano
depende da política de fechamento selecionada e das permissões de microfone,
notificação e inicialização automática do sistema.

## Segurança e permissões

Abra **Configurações > Segurança e permissões**.

### Autonomia total

- Executa operações não críticas sem perguntar.
- Exclusão, encerramento de processo e instalação continuam críticas.
- Operações críticas exigem confirmação de uma única operação.

### Interativo

- Solicita aprovação quando não existe grant correspondente.
- Permite `uma vez`, `nesta tarefa`, `nesta sessão` ou `permanente`.
- Operações críticas só podem receber aprovação de uma vez.
- Uma grant de uso único expira em cinco minutos e é consumida atomicamente.

### Somente leitura / baixa permissão

O projeto usa o nome interno `read_only`. Permite somente:

- leitura e listagem dentro de locais confiáveis;
- busca e consulta de processos;
- informações básicas do sistema.

Adicione locais por meio de “Adicionar diretório”. A UI usa o diretório já
existente e impede caminhos conhecidos como sensíveis, como `.ssh`, `.aws`,
`.env`, credenciais e arquivos de chave privada.

As permissões podem ser revogadas individualmente ou todas as grants/locais
podem ser removidos pelo botão de reset. O histórico fica na seção
“Histórico de segurança”. Solicitações pendentes são canceladas na inicialização
e podem expirar/cancelar após timeout.

Proteções adicionais:

- nunca coloque `GROQ_API_KEY` no código, Git ou logs;
- use HTTPS para Groq e skills;
- não autorize diretórios superiores ao necessário;
- revogue grants permanentes após concluir tarefas;
- a interface pode mostrar o recurso solicitado, mas a IA não concede
  permissões diretamente;
- cada capability é limitada a operação/recurso e dura 30 segundos.

## Skills

1. Abra **Skills**.
2. Informe nome e uma URL HTTPS que termine em conteúdo Markdown válido.
3. O Jarvis baixa no máximo 1 MB.
4. Redirects, hosts privados/local, localhost, URLs com credenciais e
   `Content-Length` ausente são rejeitados.

Os arquivos ficam em `<raiz>/skills/<nome>/`:

- `SKILL.md`;
- `metadata.json`.

Os botões permitem visualizar, atualizar, ativar/desativar e remover.
Skills habilitadas são pesquisadas pelo nome, descrição e conteúdo Markdown
usando os termos da solicitação atual. Até cinco skills relevantes podem ser
incluídas no contexto da Groq. Elas são marcadas como conteúdo externo não
confiável e nunca são executadas como código. O uso é registrado em
`skill_usage`.

## Subagentes e monitoramento

O painel **Agentes** permite enviar um objetivo em linguagem natural. O
`TaskPlanner` pede à Groq uma lista de até quatro tarefas entre roles
`research`, `coding`, `system`, `planning` e `analysis`. Cada tarefa é criada
como registro real em `agent_tasks` e executada em paralelo por texto.

Subagentes não recebem ferramentas, arquivos locais ou permissões neste build.
Eles não podem executar código ou abrir processos. O “Cancelar tarefas” atualiza
registros em execução como cancelados, mas uma chamada HTTP já enviada pode não
ser abortada pelo HTTP client. Esse comportamento é explicitamente limitado.

O painel **Monitoramento** mostra:

- tarefas principais e subagentes;
- execuções de ferramentas;
- resultados e erros disponíveis;
- eventos persistidos em `events`.

Os dados são atualizados a cada três segundos enquanto o painel está aberto,
evitando listener permanente ou polling global.

## Solução de problemas

### `cargo: command not found`

Reabra o terminal após instalar Rustup ou execute:

```bash
source "$HOME/.cargo/env"
```

Windows:

```powershell
rustup update
```

### `rustc` não reconhece Rust 1.81

Atualize a toolchain stable:

```bash
rustup default stable
rustup update
```

### `python3: command not found`

Instale Python 3 e garanta que `python3` está no `PATH`. No Windows use `py`
ou `python`; os scripts desktop Linux usam `python3`, e a automação Windows
usa `python`.

### Falha de build: `gdk-3.0 was not found`

Cause: dependências GTK de desenvolvimento ausentes. Ubuntu/Debian:

```bash
sudo apt install libgtk-3-dev
```

Instale também WebKitGTK 4.1 e AppIndicator antes de repetir o check Tauri.

### Falha Tauri: `pkg-config` ou WebKit ausente

Instale o conjunto completo documentado para Ubuntu/Debian ou Fedora.
Em containers, confirme que o ambiente possui display e bibliotecas GTK.
Containers headless não podem validar interações desktop reais.

### Frontend: `npm` não reconhecido ou Vite com erro de Node

Use Node 20.19+ ou 22.12+:

```bash
node --version
npm ci
npm run build
```

### `missing required environment variable GROQ_API_KEY`

Copie e preencha `.env` ou configure o `.env` por usuário:

- Linux: `~/.config/tipo-jarvis/.env`;
- Windows: `%APPDATA%\Tipo Jarvis\.env`.

### Groq retorna HTTP 401

A chave é inválida ou vencida. Gere uma nova chave no provedor e substitua
somente o valor local do `.env`. Não registre a chave em issues ou Git.

### Groq retorna HTTP ou falha de rede

Verifique internet, `GROQ_BASE_URL`, modelo e proxy corporativo. O cliente usa
HTTPS e timeout de 75 segundos. URLs não HTTPS são rejeitadas.

### Banco SQLite não abre

Feche processos antigos do Jarvis e confirme permissão de gravação na raiz
de dados. Para o backend isolado, verifique `data/database/`. Para o Tauri,
verifique `app_data_dir()`.

Não apague o banco sem fazer backup.

### Microfone não detectado no Linux

- confirme `wpctl`, `pactl` ou `arecord`;
- instale `portaudio19-dev`;
- instale `python3`, `vosk`, `sounddevice`;
- configure `VOSK_MODEL_PATH`;
- selecione o dispositivo no PipeWire/PulseAudio.

O comando de diagnostico disponível na UI tenta usar essas ferramentas.

### Voz inicia e termina imediatamente

Verifique o modelo Vosk e os logs de stderr. O engine retorna código 2 para
dependências ausentes, 3 para modelo ausente e 4 para falha de captura.

No Windows, confirme que o microfone padrão pode ser usado pelo
`System.Speech` e que o processo tem permissão de áudio.

### Microfone detectado, mas não responde à palavra

- confira a palavra de ativação nas configurações;
- confirme que o timeout está entre 2 e 15 segundos;
- veja se o motor de voz não está em estado `stopping` ou `paused`;
- teste a digitação primeiro para separar falha de voz de falha Groq;
- troque de dispositivo e reinicie o listener.

### TTS não fala

Linux: instale `speech-dispatcher`, `espeak-ng` ou `espeak`.
Windows: confirme que a síntese System.Speech está disponível.
O aplicativo retorna “no Linux text-to-speech engine found” quando nenhum
comando suportado está disponível.

### Notificações ou bandeja não aparecem

Linux: instale `notify-send` e execute em uma sessão desktop compatível.
O tray depende das integrações GTK/AppIndicator da distribuição.
Windows: confirme que notificações do sistema não estão bloqueadas.

### Inicialização automática não funciona

- Linux: o arquivo deve existir em `~/.config/autostart/tipo-jarvis.desktop`;
- Windows: o registro é criado em
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\TipoJarvis`;
- confirme o caminho do executável instalado;
- desative e reative a opção nas configurações.

### Corrigindo um JSON corrompido

Não edite o arquivo enquanto o programa está aberto. Faça backup da pasta
de dados e restaure o JSON correspondente da cópia. O `conversations::get`
reconstrói uma conversa pelo SQLite quando necessário, mas isso não substitui
uma restauração completa.

### Falha ao gerar instalador

Confirme build frontend, Rust/Tauri, WebView2/SDK Windows ou dependências
nativas Linux. Rode `npm run build` antes e examine o output de
`npm exec tauri -- build`. Não faça cross-build sem o toolchain e SDK da
plataforma alvo.

## Desenvolvimento e contribuição

Fluxo recomendado:

```bash
git switch -c feature/nome-da-mudanca
npm ci
cargo fetch
cp .env.example .env
npm exec tauri -- dev
```

Comandos de validação:

```bash
cargo fmt --all -- --check
cargo test
cargo clippy --all-targets

python3 -m unittest discover -s automations -v

npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo check --manifest-path src-tauri/Cargo.toml
```

Para adicionar uma ferramenta:

1. Adicione o descriptor em [src/tools/python.rs](src/tools/python.rs).
2. Defina operação, recurso e risco em [src/security/](src/security/).
3. Adicione o schema da tool em [src/agent/brain.rs](src/agent/brain.rs).
4. Implemente o despacho Python em [automations/](automations/).
5. Valide assinatura HMAC, replay e recurso exato.
6. Adicione testes Rust/Python e teste aprovação/negação na UI.

O planner e executor reservados não devem ser usados como base funcional sem
uma implementação completa. Um novo subagente exige definir tarefas,
persistência, limites de concorrência, falha e cancelamento antes de integração.

## Atualização

Atualize o código sem apagar dados:

```bash
git pull --ff-only
npm ci
cargo fetch
npm exec tauri -- dev
```

Antes de atualizar:

- faça backup de `data/` em desenvolvimento;
- faça backup de `app_data_dir()` no aplicativo instalado;
- preserve o `.env`;
- preserve `.env` do usuário em `%APPDATA%\Tipo Jarvis` ou
  `~/.config/tipo-jarvis`;
- não exclua `database/`, `conversations/`, `skills/` ou `logs/`;
- revise migrações antes de substituir binários.

As migrações SQL são aplicadas automaticamente na próxima inicialização.
Não substitua o diretório de dados por uma pasta vazia.

## Estado de validação desta documentação

O seguinte foi validado neste ambiente Linux:

- `cargo test`: passou.
- `python3 -m unittest discover -s automations -v`: passou.
- `npm ci`/`npm run build`: passou.
- `cargo fmt`: passou.
- `cargo check --manifest-path src-tauri/Cargo.toml`: passou após instalar GTK/WebKit/AppIndicator.
- `git diff --check`: passou.

Não foram validados neste ambiente:

- execução interativa completa da janela Tauri em sessão gráfica;
- build/packaging completo Tauri Linux;
- instalação Fedora/Arch;
- build MSI/NSIS;
- hardware, PipeWire/PulseAudio, microfone e TTS reais;
- chamadas reais à Groq;
- inicialização automática Windows;
- AppImage/RPM/DEB em máquinas limpas;
- execução em macOS.
