# Desenvolvimento

## Preparação

```bash
npm ci
cargo fetch
cp .env.example .env
```

## Desenvolvimento desktop

```bash
npm exec tauri -- dev
```

Backend Rust isolado:

```bash
cargo run
```

## Testes e verificações

```bash
cargo test
cargo fmt --all -- --check
cargo clippy --all-targets

python3 -m unittest discover -s automations -v

npm run build
cargo check --manifest-path src-tauri/Cargo.toml
```

## Build

```bash
npm run build
npm exec tauri -- build
```

O resultado fica em `src-tauri/target/release/bundle/`, quando as ferramentas
da plataforma estiverem disponíveis.

## Adicionar ferramenta

1. Defina o nome e parâmetros em `src/agent/brain.rs`.
2. Adicione operação/recurso em `src/tools/python.rs`.
3. Aplique política em `src/security/`.
4. Implemente ou valide a automação em `automations/`.
5. Registre tarefa/execução no monitoramento.
6. Adicione testes Rust/Python.
