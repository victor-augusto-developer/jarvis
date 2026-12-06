# Instalação

## Requisitos comuns

- Rust 1.81 ou mais novo;
- Node.js 20.19+ ou 22.12+;
- npm;
- Python 3.10 recomendado;
- Tauri CLI instalado pelas dependências npm;
- dependências nativas da plataforma.

## Windows

No PowerShell:

```powershell
winget install --id Rustlang.Rustup -e
winget install --id OpenJS.NodeJS.LTS -e
winget install --id Python.Python.3.12 -e
rustup default stable
git clone https://github.com/victor-augusto-developer/jarvis.git
cd jarvis
npm ci
cargo fetch
Copy-Item .env.example .env
npm exec tauri -- dev
```

Instale Microsoft C++ Build Tools com Desktop development with C++ e Windows
SDK. Instale Microsoft Edge WebView2 Runtime.

Build e instalador:

```powershell
npm exec tauri -- build
```

## Linux - Ubuntu/Debian

```bash
sudo apt update
sudo apt install -y build-essential pkg-config curl git \
  libgtk-3-dev libwebkit2gtk-4.1-dev libappindicator3-dev \
  librsvg2-dev patchelf python3 python3-pip python3-venv portaudio19-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
rustup default stable
git clone https://github.com/victor-augusto-developer/jarvis.git
cd jarvis
npm ci
cargo fetch
cp .env.example .env
npm exec tauri -- dev
```

## Linux - Fedora

```bash
sudo dnf install gcc gcc-c++ make pkgconf-pkg-config curl git \
  gtk3-devel webkit2gtk4.1-devel libappindicator-gtk3-devel \
  librsvg2-devel patchelf python3 python3-pip python3-devel portaudio-devel
```

Rust, clone e dependências npm/cargo são iguais ao Ubuntu/Debian.

## Build Linux

```bash
npm exec tauri -- build
```

Outputs podem incluir `.deb`, `.rpm` e `.AppImage` em
`src-tauri/target/release/bundle/`, conforme ferramentas disponíveis.
