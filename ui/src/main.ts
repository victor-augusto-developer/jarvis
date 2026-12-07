import "./styles.css";
import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Conversation = {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
  status: string;
  message_count: number;
  messages: Message[];
};

type Message = {
  id: string;
  role: string;
  content: string;
  timestamp: string;
};

type Note = {
  id: string;
  content: string;
  created_at: string;
  updated_at: string;
  category: string | null;
  tags: string[];
  status: string;
  metadata: Record<string, unknown>;
};

type Turn = {
  user_message: Message;
  assistant_message: Message;
};

type Skill = {
  id: string;
  name: string;
  description: string;
  source_url: string;
  file_path: string;
  version: string | null;
  enabled: boolean;
  installed_at: string;
  updated_at: string;
};

type AppSettings = {
  close_behavior: "tray" | "taskbar" | "exit";
  start_minimized: boolean;
  start_with_windows: boolean;
  voice_in_background: boolean;
  notifications_enabled: boolean;
  wake_word_enabled: boolean;
  wake_timeout_seconds: number;
  theme: string;
};

type GroqSettings = {
  model: string;
  base_url: string;
  api_key_configured: boolean;
};

type RuntimeSettings = {
  jarvis_name: string;
  jarvis_language: string;
  vosk_model_path: string;
};

type SecurityMode = "full_autonomy" | "interactive" | "read_only";
type PermissionScope = "single_operation" | "task" | "session" | "permanent";

type PermissionRequest = {
  id: string;
  agent_id: string;
  task_id: string;
  conversation_id: string | null;
  operation: string;
  resource: string;
  reason: string;
  risk: "low" | "medium" | "high" | "critical";
  status: string;
  created_at: string;
};

type PermissionGrant = {
  id: string;
  operation: string;
  resource: string;
  scope: PermissionScope;
  task_id: string | null;
  expires_at: string | null;
  created_at: string;
};

type SecurityAuditEntry = {
  id: string;
  agent_id: string;
  task_id: string;
  conversation_id: string | null;
  operation: string;
  resource: string;
  mode: SecurityMode;
  authorization_id: string | null;
  decision: string;
  result: string;
  error: string | null;
  created_at: string;
};

type SecurityState = {
  mode: SecurityMode;
  trusted_roots: string[];
  permissions: PermissionGrant[];
  pending_requests: PermissionRequest[];
  audit_history: SecurityAuditEntry[];
};

type MemoryEntry = {
  id: string;
  category: string;
  key: string | null;
  content: string;
  importance: number;
  source: string | null;
  expires_at: string | null;
  created_at: string;
  updated_at: string;
};

type MonitoringSnapshot = {
  tasks: Array<{
    id: string;
    agent_name: string;
    task_type: string;
    status: string;
    detail: string | null;
    started_at: string;
    completed_at: string | null;
    error: string | null;
  }>;
  tools: Array<{
    id: string;
    tool_name: string;
    status: string;
    result: string | null;
    error: string | null;
    started_at: string;
    completed_at: string | null;
  }>;
  events: Array<{
    id: string;
    event_type: string;
    details: Record<string, unknown>;
    timestamp: string;
  }>;
  health: {
    backend: string;
    storage: string;
    ai: string;
    ai_error: string | null;
    voice: string;
    overall: string;
  };
};

type DiagnosticLogEntry = {
  id: string;
  timestamp: string;
  level: "INFO" | "DEBUG" | "WARN" | "ERROR";
  context: string;
  message: string;
};

type ApplicationLogView = {
  path: string;
  content: string;
};

let selectedConversation: Conversation | null = null;
let voiceListening = false;
let wakePromptTimer: number | undefined;
let wakeTimeoutSeconds = 4;
let permissionQueue: PermissionRequest[] = [];
let activePermissionRequest: PermissionRequest | null = null;
let permissionDecisionPending = false;
let monitorTimer: number | undefined;
let monitorRefreshPending = false;
let conversationSearchTimer: number | undefined;
let groqApiKeyConfigured = false;
let groqActionsBusy = false;
let diagnosticEntries: DiagnosticLogEntry[] = [];
let selectedLogLevel = "ALL";
let currentMonitorHealth: MonitoringSnapshot["health"] | undefined;
const listenerRegistrations: Promise<unknown>[] = [];

document.querySelector<HTMLDivElement>("#app")!.innerHTML = `
  <aside class="sidebar" id="sidebar">
    <div class="brand">
      <div class="brand-mark" aria-hidden="true"></div>
      <div>
        <strong>Tipo Jarvis</strong>
        <span>Assistente pessoal</span>
      </div>
      <button class="icon-button collapse-button" id="collapse" title="Recolher barra lateral" aria-label="Recolher barra lateral">
        <svg viewBox="0 0 24 24"><path d="M9 5l7 7-7 7"/></svg>
      </button>
    </div>
    <button class="new-chat" id="new-chat">
      <svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>
      Nova conversa
      <kbd>N</kbd>
    </button>
    <label class="search">
      <svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="6"/><path d="M16 16l4 4"/></svg>
      <input id="search" type="search" placeholder="Pesquisar conversas" />
    </label>
    <nav class="conversation-list" id="conversation-list" aria-label="Conversas"></nav>
    <div class="sidebar-footer">
      <button class="nav-item" id="monitor-button"><span class="nav-dot"></span>Monitoramento</button>
      <button class="nav-item" id="agents-button"><span class="nav-dot"></span>Agentes</button>
      <button class="nav-item" id="notes-button"><span class="nav-dot"></span>Anotações</button>
      <button class="nav-item" id="skills-button">
        <span class="nav-dot"></span>
        Skills
      </button>
      <button class="nav-item" id="settings-button">
        <svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="3"/><path d="M19 12a7 7 0 0 0-.1-1l2-1.5-2-3.4-2.4 1a7 7 0 0 0-1.7-1L14.5 3h-5l-.3 3.1a7 7 0 0 0-1.7 1l-2.4-1-2 3.4 2 1.5A7 7 0 0 0 5 12c0 .4 0 .7.1 1l-2 1.5 2 3.4 2.4-1a7 7 0 0 0 1.7 1l.3 3.1h5l.3-3.1a7 7 0 0 0 1.7-1l2.4 1 2-3.4-2-1.5c.1-.3.1-.7.1-1z"/></svg>
        Configurações
      </button>
    </div>
  </aside>

  <main class="main">
    <header class="topbar">
      <button class="icon-button menu-button" id="menu" title="Mostrar barra lateral" aria-label="Mostrar barra lateral">
        <svg viewBox="0 0 24 24"><path d="M4 7h16M4 12h16M4 17h16"/></svg>
      </button>
      <div class="connection-state"><span></span>Local</div>
    </header>
    <section class="welcome" id="welcome">
      <div class="jarvis-orbit"><div></div></div>
      <p class="eyebrow">Tipo Jarvis</p>
      <h1>Como posso ajudar?</h1>
      <div class="suggestions">
        <button data-prompt="Analise as informações disponíveis neste computador">Analisar o computador</button>
        <button data-prompt="Pesquise e organize minhas próximas tarefas">Organizar tarefas</button>
        <button data-prompt="Abra o aplicativo informado pelo usuário">Abrir um aplicativo</button>
      </div>
    </section>
    <section class="conversation" id="conversation" hidden>
      <div class="messages" id="messages"></div>
    </section>
    <section class="skills-page" id="skills-page" hidden>
      <div class="skills-header">
        <div>
          <p class="eyebrow">Biblioteca</p>
          <h1>Skills</h1>
        </div>
        <button class="primary-button" id="show-add-skill">Adicionar skill</button>
      </div>
      <form class="skill-form" id="skill-form" hidden>
        <label>
          Nome
          <input id="skill-name" required placeholder="python" />
        </label>
        <label>
          Endereço do SKILL.md
          <input id="skill-url" required type="url" placeholder="https://exemplo.com/skills/python/SKILL.md" />
        </label>
        <button class="primary-button" type="submit">Instalar</button>
        <button class="secondary-button" type="button" id="cancel-add-skill">Cancelar</button>
      </form>
      <div class="skill-error" id="skill-error" hidden></div>
      <div class="skills-list" id="skills-list"></div>
    </section>
    <section class="skills-page" id="notes-page" hidden>
      <div class="skills-header">
        <div>
          <p class="eyebrow">Memória local</p>
          <h1>Anotações</h1>
        </div>
        <button class="primary-button" id="show-add-note">Nova anotação</button>
      </div>
      <form class="skill-form note-form" id="note-form" hidden>
        <label>
          Conteúdo
          <textarea id="note-content" required rows="3" maxlength="100000" placeholder="O que deseja guardar?"></textarea>
        </label>
        <label>
          Categoria (opcional)
          <input id="note-category" maxlength="100" placeholder="Pessoal, trabalho..." />
        </label>
        <label>
          Tags (separadas por vírgula)
          <input id="note-tags" maxlength="500" placeholder="projeto, prazo" />
        </label>
        <button class="primary-button" type="submit">Salvar anotação</button>
        <button class="secondary-button" type="button" id="cancel-add-note">Cancelar</button>
      </form>
      <div class="skill-error" id="notes-error" role="alert" hidden></div>
      <div class="skills-list" id="notes-list"></div>
    </section>
    <section class="skills-page" id="monitor-page" hidden>
      <div class="skills-header">
        <div>
          <p class="eyebrow">Tempo real</p>
          <h1>Monitoramento</h1>
        </div>
        <button class="secondary-button" id="refresh-monitor">Atualizar</button>
      </div>
      <div class="skill-error" id="monitor-error" role="alert" hidden></div>
      <div class="monitor-health" id="monitor-health"></div>
      <section class="monitor-panel monitor-live-panel">
        <div class="monitor-panel-heading">
          <div>
            <h2>Atividade e logs em tempo real</h2>
            <p>Eventos recentes do frontend, backend, IA, voz e ferramentas.</p>
          </div>
          <div class="monitor-log-actions">
            <select id="monitor-log-filter" aria-label="Filtrar logs por nível">
              <option value="ALL">Todos os níveis</option>
              <option value="INFO">INFO</option>
              <option value="DEBUG">DEBUG</option>
              <option value="WARN">WARN</option>
              <option value="ERROR">ERROR</option>
            </select>
            <button class="secondary-button" id="monitor-open-logs" type="button">Abrir pasta de logs</button>
          </div>
        </div>
        <div id="monitor-logs" class="monitor-log-list" aria-live="polite"></div>
      </section>
      <section class="monitor-panel monitor-events">
        <h2>Últimos erros</h2>
        <div id="monitor-errors" class="monitor-log-list"></div>
      </section>
      <div class="monitor-grid">
        <section class="monitor-panel">
          <h2>Tarefas do agente</h2>
          <div id="monitor-tasks" class="security-list"></div>
        </section>
        <section class="monitor-panel">
          <h2>Execuções de ferramentas</h2>
          <div id="monitor-tools" class="security-list"></div>
        </section>
        <section class="monitor-panel monitor-events">
          <h2>Eventos do sistema</h2>
          <div id="monitor-events" class="security-list"></div>
        </section>
      </div>
    </section>
    <section class="skills-page" id="agents-page" hidden>
      <div class="skills-header">
        <div>
          <p class="eyebrow">Arquitetura em preparação</p>
          <h1>Agentes</h1>
        </div>
      </div>
      <div class="agent-status-card">
        <p class="eyebrow">Estado atual</p>
        <h2>Agente principal ativo</h2>
        <p>Subagentes especializados executam tarefas textuais independentes com limite de quatro e timeout. Eles não recebem ferramentas locais.</p>
        <form id="subagent-form" class="memory-form">
          <input id="subagent-objective" maxlength="4000" required placeholder="Objetivo para delegar" />
          <button class="primary-button" type="submit">Executar subagentes</button>
          <button class="danger-button" id="cancel-running-tasks" type="button">Cancelar tarefas</button>
        </form>
        <div id="subagent-results" class="security-list"></div>
        <div id="agent-status-list" class="security-list"></div>
      </div>
    </section>
    <section class="settings-page" id="settings-page" hidden>
      <div class="skills-header">
        <div>
          <p class="eyebrow">Preferências</p>
          <h1>Configurações</h1>
        </div>
      </div>
      <section class="security-section ai-provider-section" aria-labelledby="ai-provider-title">
        <div class="security-heading">
          <div>
            <p class="eyebrow">APIs e modelos de IA</p>
            <h2 id="ai-provider-title">Groq</h2>
          </div>
          <span class="provider-badge"><span id="groq-key-indicator"></span><span id="groq-key-state">Verificando configuração</span></span>
        </div>
        <div class="provider-card">
          <label class="provider-field">
            Chave de API
            <span class="secret-input">
              <input id="groq-api-key" type="password" autocomplete="new-password" spellcheck="false" placeholder="Cole sua chave da Groq" />
              <button class="secondary-button" id="toggle-groq-key" type="button" aria-label="Mostrar chave">Mostrar</button>
            </span>
            <small>A chave é guardada no cofre de credenciais do sistema e nunca é exibida após salvar.</small>
          </label>
          <label class="provider-field">
            Modelo
            <span class="model-input">
              <input id="groq-model" type="text" list="groq-model-options" maxlength="128" value="llama-3.3-70b-versatile" placeholder="llama-3.3-70b-versatile" />
              <datalist id="groq-model-options"></datalist>
              <button class="secondary-button" id="load-groq-models" type="button">Carregar modelos</button>
            </span>
            <small>Escolha um modelo disponível na sua conta ou informe um identificador manualmente.</small>
          </label>
          <label class="provider-field">
            Endpoint da API
            <input id="groq-base-url" type="url" autocomplete="off" spellcheck="false" value="https://api.groq.com/openai/v1" />
            <small>A chave só é enviada por HTTPS ao host oficial api.groq.com.</small>
          </label>
          <div class="provider-actions">
            <button class="primary-button" id="save-groq-settings" type="button">Salvar configuração</button>
            <button class="secondary-button" id="test-groq-connection" type="button">Testar conexão</button>
            <button class="danger-button" id="remove-groq-key" type="button" disabled>Remover chave</button>
          </div>
          <p class="provider-status" id="groq-connection-status" role="status" aria-live="polite"></p>
        </div>
      </section>
      <section class="security-section" aria-labelledby="runtime-config-title">
        <div class="section-title">
          <p class="eyebrow">Configuração interna</p>
          <h2 id="runtime-config-title">Identidade e voz</h2>
        </div>
        <div class="runtime-config-grid">
          <label>Nome do assistente<input id="runtime-jarvis-name" maxlength="80" value="Tipo Jarvis" /></label>
          <label>Idioma das respostas<input id="runtime-jarvis-language" maxlength="32" value="pt-BR" placeholder="pt-BR" /></label>
          <label class="runtime-path-field">Pasta do modelo Vosk (Linux)<input id="runtime-vosk-path" maxlength="4096" placeholder="Deixe vazio para usar a localização padrão" /></label>
        </div>
        <p class="security-description">Alterações no nome e idioma valem para as próximas requisições. Alterar o modelo Vosk vale após reiniciar o reconhecimento de voz.</p>
        <div class="settings-actions">
          <button class="primary-button" id="save-runtime-settings" type="button">Salvar configurações</button>
        </div>
        <p class="provider-status" id="runtime-settings-status" role="status" aria-live="polite"></p>
        <div class="skill-error" id="runtime-settings-error" role="alert" hidden></div>
      </section>
      <section class="settings-section" aria-labelledby="behavior-title">
        <div class="section-title">
          <p class="eyebrow">Aplicativo</p>
          <h2 id="behavior-title">Comportamento</h2>
        </div>
      <div class="settings-grid">
        <label><input id="setting-start-minimized" type="checkbox" /> Iniciar minimizado</label>
        <label><input id="setting-start-windows" type="checkbox" /> Iniciar com o sistema</label>
        <label><input id="setting-voice-background" type="checkbox" /> Manter escuta em segundo plano</label>
        <label><input id="setting-notifications" type="checkbox" /> Notificações nativas</label>
        <label><input id="setting-wake-word" type="checkbox" /> Reconhecer a palavra “Jarvis”</label>
        <label>
          Espera antes de perguntar (segundos)
          <input id="setting-wake-timeout" type="number" min="2" max="15" value="4" />
        </label>
        <label>
          Ao fechar
          <select id="setting-close-behavior">
            <option value="tray">Minimizar para a bandeja</option>
            <option value="taskbar">Minimizar para a barra de tarefas</option>
            <option value="exit">Encerrar completamente</option>
          </select>
        </label>
        <label>
          Tema
          <select id="setting-theme">
            <option value="dark">Preto</option>
            <option value="dim">Preto suave</option>
          </select>
        </label>
      </div>
      <div class="settings-actions">
        <button class="primary-button" id="save-settings">Salvar configurações</button>
        <button class="secondary-button" id="reload-devices">Atualizar dispositivos de entrada</button>
      </div>
      <div class="audio-devices" id="audio-devices"></div>
      </section>
      <section class="security-section" aria-labelledby="diagnostics-title">
        <div class="security-heading">
          <div>
            <p class="eyebrow">Diagnóstico local</p>
            <h2 id="diagnostics-title">Logs do aplicativo</h2>
          </div>
          <div class="settings-actions">
            <button class="secondary-button" id="refresh-logs">Atualizar logs</button>
            <button class="secondary-button" id="open-log-folder">Abrir pasta</button>
          </div>
        </div>
        <p class="security-description" id="log-path">Os logs ficam armazenados localmente.</p>
        <textarea class="log-viewer" id="log-viewer" readonly aria-label="Conteúdo dos logs" placeholder="Nenhum registro disponível."></textarea>
        <div class="skill-error" id="logs-error" role="alert" hidden></div>
      </section>
      <section class="security-section" aria-labelledby="memory-title">
        <div class="security-heading">
          <div>
            <p class="eyebrow">Contexto persistente</p>
            <h2 id="memory-title">Memória</h2>
          </div>
          <button class="secondary-button" id="refresh-memory">Atualizar</button>
        </div>
        <form id="memory-form" class="memory-form">
          <select id="memory-category" aria-label="Categoria da memória">
            <option value="personal">Pessoal</option>
            <option value="preference">Preferência</option>
            <option value="project">Projeto</option>
            <option value="instruction">Instrução</option>
            <option value="fact">Fato</option>
          </select>
          <input id="memory-key" maxlength="100" placeholder="Chave opcional" />
          <input id="memory-content" maxlength="2000" required placeholder="Informação a lembrar" />
          <input id="memory-importance" type="number" min="0" max="100" value="70" aria-label="Importância" />
          <button class="primary-button" type="submit">Salvar memória</button>
        </form>
        <div class="security-list" id="memory-list"></div>
      </section>
      <section class="security-section" aria-labelledby="security-title">
        <div class="security-heading">
          <div>
            <p class="eyebrow">Proteção do sistema</p>
            <h2 id="security-title">Segurança e permissões</h2>
          </div>
          <button class="secondary-button" id="refresh-security">Atualizar</button>
        </div>
        <p class="security-description" id="security-description"></p>
        <div class="security-mode-row">
          <label for="security-mode">Modo de segurança</label>
          <select id="security-mode">
            <option value="full_autonomy">Autonomia total</option>
            <option value="interactive">Solicitar autorização</option>
            <option value="read_only">Somente leitura e operações limitadas</option>
          </select>
          <button class="primary-button" id="save-security-mode">Aplicar modo</button>
        </div>
        <div class="security-subsection">
          <h3>Locais confiáveis para leitura no modo limitado</h3>
          <form id="trusted-location-form" class="trusted-location-form">
            <input id="trusted-location-path" required aria-label="Caminho do diretório confiável" placeholder="/caminho/do/projeto" />
            <button class="secondary-button" type="submit">Adicionar diretório</button>
          </form>
          <div class="security-list" id="trusted-locations"></div>
        </div>
        <div class="security-subsection">
          <h3>Permissões concedidas</h3>
          <div class="security-list" id="permission-grants"></div>
        </div>
        <div class="security-subsection">
          <h3>Solicitações pendentes</h3>
          <div class="security-list" id="pending-permissions"></div>
        </div>
        <div class="security-subsection">
          <h3>Histórico de segurança</h3>
          <div class="security-list" id="security-history"></div>
        </div>
        <div class="settings-actions">
          <button class="danger-button" id="reset-security">Revogar permissões e locais confiáveis</button>
        </div>
        <div class="skill-error" id="security-error" role="alert" hidden></div>
      </section>
      <div class="skill-error" id="settings-error" hidden></div>
    </section>
    <footer class="composer-wrap">
      <div class="composer">
        <textarea id="input" rows="1" placeholder="Envie uma mensagem ao Jarvis"></textarea>
        <button class="voice-button" id="voice" title="Ativar escuta por voz" aria-label="Ativar ou desativar escuta por voz">
          <svg viewBox="0 0 24 24"><rect x="9" y="3" width="6" height="12" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3M9 21h6"/></svg>
        </button>
        <button class="voice-button" id="stop-speech" title="Interromper fala" aria-label="Interromper fala" hidden>■</button>
        <button class="send-button" id="send" title="Enviar" aria-label="Enviar">
          <svg viewBox="0 0 24 24"><path d="M12 19V5M5 12l7-7 7 7"/></svg>
        </button>
      </div>
      <p>Digite uma mensagem para continuar.</p>
      <p class="processing-status" id="interaction-status" aria-live="polite">Pronto</p>
      <p class="processing-status" id="processing-status" hidden>Processando...</p>
      <p class="skill-error" id="chat-error" role="alert" hidden></p>
    </footer>
    <div class="permission-backdrop" id="permission-dialog" hidden>
      <section class="permission-dialog" role="dialog" aria-modal="true" aria-labelledby="permission-title">
        <p class="eyebrow">Decisão de segurança</p>
        <h2 id="permission-title">O Jarvis precisa de autorização</h2>
        <p class="permission-reason" id="permission-reason"></p>
        <dl class="permission-details">
          <div><dt>Operação</dt><dd id="permission-operation"></dd></div>
          <div><dt>Recurso</dt><dd id="permission-resource"></dd></div>
          <div><dt>Risco</dt><dd id="permission-risk"></dd></div>
          <div><dt>Ferramenta/agente</dt><dd id="permission-agent"></dd></div>
        </dl>
        <div class="permission-actions" id="permission-actions"></div>
        <button class="secondary-button" id="deny-permission">Negar</button>
      </section>
    </div>
  </main>
`;

if (window.innerWidth <= 740) {
  document.querySelector("#sidebar")!.classList.add("collapsed");
}

async function refreshGroqSettings() {
  const settings = await invoke<GroqSettings>("get_groq_settings");
  (document.querySelector<HTMLInputElement>("#groq-model")!).value = settings.model;
  (document.querySelector<HTMLInputElement>("#groq-base-url")!).value = settings.base_url;
  const keyState = document.querySelector<HTMLSpanElement>("#groq-key-state")!;
  const indicator = document.querySelector<HTMLSpanElement>("#groq-key-indicator")!;
  keyState.textContent = settings.api_key_configured ? "Chave configurada" : "Chave não configurada";
  groqApiKeyConfigured = settings.api_key_configured;
  indicator.classList.toggle("configured", settings.api_key_configured);
  updateGroqActionState();
}

async function refreshRuntimeSettings() {
  const settings = await invoke<RuntimeSettings>("get_runtime_settings");
  (document.querySelector<HTMLInputElement>("#runtime-jarvis-name")!).value = settings.jarvis_name;
  (document.querySelector<HTMLInputElement>("#runtime-jarvis-language")!).value = settings.jarvis_language;
  (document.querySelector<HTMLInputElement>("#runtime-vosk-path")!).value = settings.vosk_model_path;
}

function updateGroqActionState() {
  for (const selector of ["#save-groq-settings", "#test-groq-connection", "#load-groq-models"]) {
    document.querySelector<HTMLButtonElement>(selector)!.disabled = groqActionsBusy;
  }
  document.querySelector<HTMLButtonElement>("#remove-groq-key")!.disabled =
    groqActionsBusy || !groqApiKeyConfigured;
}

function setGroqActionsBusy(busy: boolean) {
  groqActionsBusy = busy;
  updateGroqActionState();
}

function showGroqConnectionStatus(message: string, state: "idle" | "success" | "error" | "pending") {
  const status = document.querySelector<HTMLParagraphElement>("#groq-connection-status")!;
  status.textContent = message;
  status.dataset.state = state;
}

async function saveGroqProviderSettings() {
  const apiKeyInput = document.querySelector<HTMLInputElement>("#groq-api-key")!;
  const model = document.querySelector<HTMLInputElement>("#groq-model")!.value.trim();
  const baseUrl = document.querySelector<HTMLInputElement>("#groq-base-url")!.value.trim();
  await invoke("save_groq_settings", {
    apiKey: apiKeyInput.value.trim() || null,
    model,
    baseUrl
  });
  apiKeyInput.value = "";
  apiKeyInput.type = "password";
  const visibilityButton = document.querySelector<HTMLButtonElement>("#toggle-groq-key")!;
  visibilityButton.textContent = "Mostrar";
  visibilityButton.setAttribute("aria-label", "Mostrar chave");
  await refreshGroqSettings();
}

function logFrontend(level: "INFO" | "WARN" | "ERROR" | "DEBUG", context: string, reason: unknown) {
  const message = reason instanceof Error
    ? `${reason.name}: ${reason.message}${reason.stack ? `\n${reason.stack}` : ""}`
    : String(reason);
  void tauriInvoke("log_frontend_event", { level, context, message }).catch((loggingError) => {
    console.error("Could not write Jarvis diagnostic log", loggingError);
  });
}

function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const started = performance.now();
  const context = `command.${command}`;
  if (command !== "log_frontend_event") {
    logFrontend("DEBUG", context, "Started");
  }
  return tauriInvoke<T>(command, args).then((result) => {
    if (command !== "log_frontend_event") {
      logFrontend("DEBUG", context, `Completed in ${Math.round(performance.now() - started)} ms`);
    }
    return result;
  }).catch((reason) => {
    if (command !== "log_frontend_event") {
      logFrontend("ERROR", context, reason);
    }
    throw reason;
  });
}

function registerListener<T>(
  eventName: string,
  handler: (payload: T) => void | Promise<void>
) {
  const registration = listen<T>(eventName, (event) => {
    Promise.resolve(handler(event.payload)).catch((reason) => {
      logFrontend("ERROR", `event.${eventName}`, reason);
      showChatError(`Falha ao processar um evento do aplicativo (${eventName}). Consulte os logs.`);
    });
  }).catch((reason) => {
    logFrontend("ERROR", `event.${eventName}.register`, reason);
    showChatError(`Não foi possível inicializar um recurso do aplicativo (${eventName}).`);
  });
  listenerRegistrations.push(registration);
}

registerListener<DiagnosticLogEntry>("jarvis:diagnostic-log", appendDiagnosticLog);

window.addEventListener("error", (event) => {
  logFrontend("ERROR", "frontend.unhandled_error", event.error ?? event.message);
  showChatError("Ocorreu um erro na interface. Os detalhes técnicos foram registrados nos logs.");
});

window.addEventListener("unhandledrejection", (event) => {
  logFrontend("ERROR", "frontend.unhandled_rejection", event.reason);
  showChatError("Uma operação não foi concluída. Os detalhes técnicos foram registrados nos logs.");
});

logFrontend("INFO", "frontend.bootstrap", "Frontend modules loaded");

async function refreshConversations(search = "") {
  const conversations = await invoke<Conversation[]>("list_conversations");
  const filtered = conversations.filter((conversation) =>
    conversation.title.toLowerCase().includes(search.toLowerCase())
  );
  const list = document.querySelector<HTMLDivElement>("#conversation-list")!;
  list.innerHTML = filtered.length
    ? filtered.map((conversation) => `
      <button class="conversation-item ${selectedConversation?.id === conversation.id ? "active" : ""}" data-id="${conversation.id}">
        <span>${escapeHtml(conversation.title)}</span>
        <small>${formatDate(conversation.updated_at)}</small>
      </button>`).join("")
    : `<p class="empty-list">Nenhuma conversa</p>`;

  list.querySelectorAll<HTMLButtonElement>(".conversation-item").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await openConversation(
          filtered.find((conversation) => conversation.id === button.dataset.id)!
        );
      } catch (reason) {
        showChatError(`Não foi possível abrir a conversa: ${String(reason)}`);
      }
    });
  });
}

async function createConversation(title = "Nova conversa") {
  stopMonitorRefresh();
  selectedConversation = await invoke<Conversation>("create_conversation", { title });
  document.querySelector("#welcome")!.setAttribute("hidden", "");
  document.querySelector("#conversation")!.removeAttribute("hidden");
  document.querySelector("#skills-page")!.setAttribute("hidden", "");
  document.querySelector("#notes-page")!.setAttribute("hidden", "");
  document.querySelector("#monitor-page")!.setAttribute("hidden", "");
  document.querySelector("#agents-page")!.setAttribute("hidden", "");
  document.querySelector("#settings-page")!.setAttribute("hidden", "");
  document.querySelector(".composer-wrap")!.removeAttribute("hidden");
  document.querySelector("#messages")!.innerHTML = "";
  await refreshConversations();
  document.querySelector<HTMLTextAreaElement>("#input")!.focus();
}

async function openConversation(conversation: Conversation) {
  stopMonitorRefresh();
  selectedConversation = await invoke<Conversation>("get_conversation", {
    conversationId: conversation.id
  });
  document.querySelector("#welcome")!.setAttribute("hidden", "");
  document.querySelector("#conversation")!.removeAttribute("hidden");
  document.querySelector("#skills-page")!.setAttribute("hidden", "");
  document.querySelector("#notes-page")!.setAttribute("hidden", "");
  document.querySelector("#monitor-page")!.setAttribute("hidden", "");
  document.querySelector("#agents-page")!.setAttribute("hidden", "");
  document.querySelector("#settings-page")!.setAttribute("hidden", "");
  document.querySelector(".composer-wrap")!.removeAttribute("hidden");
  await refreshConversations();
  renderMessages();
}

function renderMessages() {
  const container = document.querySelector<HTMLDivElement>("#messages")!;
  container.innerHTML = (selectedConversation?.messages ?? []).map((message) => `
    <article class="message ${message.role}">
      <div class="message-author">${message.role === "user" ? "Você" : "Tipo Jarvis"}</div>
      <div class="message-content">${renderMessageContent(message.content)}</div>
    </article>
  `).join("");
  container.querySelectorAll<HTMLButtonElement>("[data-copy-code]").forEach((button) => {
    button.addEventListener("click", async () => {
      await navigator.clipboard.writeText(button.dataset.copyCode!);
      button.textContent = "Copiado";
      window.setTimeout(() => (button.textContent = "Copiar"), 1200);
    });
  });
  container.scrollTop = container.scrollHeight;
}

function renderMessageContent(content: string) {
  const parts = content.split(/(```[\w-]*\n[\s\S]*?```)/g);
  return parts.map((part) => {
    if (part.startsWith("```")) {
      const match = part.match(/^```[\w-]*\n([\s\S]*?)```$/);
      if (match) {
        const code = match[1].replace(/\n$/, "");
        return `<div class="code-block"><button data-copy-code="${escapeHtml(code).replaceAll('"', "&quot;")}">Copiar</button><pre><code>${escapeHtml(code)}</code></pre></div>`;
      }
    }
    return escapeHtml(part).replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>").replace(/\n/g, "<br>");
  }).join("");
}

async function sendMessage(speakResponse = false) {
  const input = document.querySelector<HTMLTextAreaElement>("#input")!;
  const submittedValue = input.value;
  const content = input.value.trim();
  if (!content) return;
  const sendButton = document.querySelector<HTMLButtonElement>("#send")!;
  if (sendButton.disabled) return;
  const error = document.querySelector<HTMLParagraphElement>("#chat-error")!;
  error.setAttribute("hidden", "");
  sendButton.disabled = true;
  sendButton.setAttribute("aria-busy", "true");
  const processing = document.querySelector<HTMLParagraphElement>("#processing-status")!;
  processing.removeAttribute("hidden");
  processing.textContent = speakResponse ? "Processando sua solicitação de voz..." : "Processando sua solicitação...";
  setInteractionStatus("Enviando solicitação...", "thinking");
  let optimisticMessageId: string | null = null;
  let requestConversationId: string | null = null;
  try {
    if (!selectedConversation) await createConversation(content.slice(0, 48));

    const conversationId = selectedConversation!.id;
    requestConversationId = conversationId;
    optimisticMessageId = `pending-${Date.now()}`;
    selectedConversation!.messages.push({
      id: optimisticMessageId,
      role: "user",
      content,
      timestamp: new Date().toISOString()
    });
    renderMessages();
    setInteractionStatus("Jarvis está pensando...", "thinking");
    const turn = await invoke<Turn>("send_message", {
      conversationId,
      content,
      fromVoice: speakResponse
    });
    if (input.value === submittedValue) input.value = "";
    if (selectedConversation?.id === conversationId) {
      const optimisticIndex = selectedConversation.messages.findIndex(
        (message) => message.id === optimisticMessageId
      );
      if (optimisticIndex >= 0) {
        selectedConversation.messages.splice(
          optimisticIndex,
          1,
          turn.user_message,
          turn.assistant_message
        );
      } else {
        selectedConversation.messages.push(turn.user_message, turn.assistant_message);
      }
      renderMessages();
    }
    await refreshConversations();
    if (speakResponse) {
      try {
        await invoke("speak_text", { text: turn.assistant_message.content });
      } catch (reason) {
        setInteractionStatus(`Resposta por voz indisponível: ${String(reason)}`);
        logFrontend("ERROR", "voice.synthesis", reason);
      }
    } else {
      setInteractionStatus("Resposta pronta", "completed");
    }
  } catch (reason) {
    logFrontend("ERROR", "interaction.send", reason);
    if (requestConversationId) {
      try {
        const recoveredConversation = await invoke<Conversation>("get_conversation", {
          conversationId: requestConversationId
        });
        if (selectedConversation?.id === requestConversationId) {
          selectedConversation = recoveredConversation;
          renderMessages();
        }
      } catch (recoveryError) {
        logFrontend("ERROR", "interaction.history_recovery", recoveryError);
      }
    }
    setInteractionStatus("Solicitação não concluída", "error");
    showChatError(`Não foi possível enviar a mensagem: ${String(reason)}`);
  } finally {
    sendButton.disabled = false;
    sendButton.removeAttribute("aria-busy");
    processing.setAttribute("hidden", "");
  }
}

async function refreshSkills() {
  const skills = await invoke<Skill[]>("list_skills");
  document.querySelector<HTMLDivElement>("#skill-error")!.setAttribute("hidden", "");
  const list = document.querySelector<HTMLDivElement>("#skills-list")!;
  list.innerHTML = skills.length
    ? skills.map((skill) => `
      <article class="skill-card" data-id="${skill.id}">
        <div class="skill-card-main">
          <div class="skill-status ${skill.enabled ? "enabled" : ""}"></div>
          <div>
            <h2>${escapeHtml(skill.name)}</h2>
            <p>${escapeHtml(skill.description)}</p>
            <small>Instalada em ${formatDate(skill.installed_at)}</small>
          </div>
        </div>
        <div class="skill-actions">
          <button class="secondary-button view-skill">Visualizar</button>
          <button class="secondary-button update-skill">Atualizar</button>
          <button class="secondary-button toggle-skill">${skill.enabled ? "Desativar" : "Ativar"}</button>
          <button class="danger-button remove-skill">Remover</button>
        </div>
      </article>
    `).join("")
    : `<p class="empty-list">Nenhuma skill instalada.</p>`;

  list.querySelectorAll<HTMLElement>(".skill-card").forEach((card) => {
    const skill = skills.find((item) => item.id === card.dataset.id)!;
    card.querySelector(".toggle-skill")!.addEventListener("click", async () => {
      try {
        await invoke("set_skill_enabled", { skillId: skill.id, enabled: !skill.enabled });
        await refreshSkills();
      } catch (reason) {
        showSkillError(String(reason));
      }
    });
    card.querySelector(".update-skill")!.addEventListener("click", async () => {
      try {
        await invoke("update_skill", { skillId: skill.id });
        await refreshSkills();
      } catch (reason) {
        showSkillError(String(reason));
      }
    });
    card.querySelector(".remove-skill")!.addEventListener("click", async () => {
      if (!window.confirm(`Remover a skill "${skill.name}"?`)) return;
      try {
        await invoke("remove_skill", { skillId: skill.id });
        await refreshSkills();
      } catch (reason) {
        showSkillError(String(reason));
      }
    });
    card.querySelector(".view-skill")!.addEventListener("click", async () => {
      try {
        const content = await invoke<string>("load_skill_content", { skillId: skill.id });
        const preview = window.open("", "_blank", "width=760,height=680");
        if (!preview) throw new Error("A janela de visualização foi bloqueada.");
        preview.document.body.innerHTML = `<pre style="white-space:pre-wrap;font-family:ui-monospace,monospace;padding:24px">${escapeHtml(content)}</pre>`;
      } catch (reason) {
        showSkillError(String(reason));
      }
    });
  });
}

function showSkillError(message: string) {
  const error = document.querySelector<HTMLDivElement>("#skill-error")!;
  error.textContent = message;
  error.removeAttribute("hidden");
}

function showChatError(message: string) {
  const error = document.querySelector<HTMLParagraphElement>("#chat-error")!;
  error.textContent = message;
  error.removeAttribute("hidden");
}

function setInteractionStatus(
  message: string,
  state: "idle" | "listening" | "thinking" | "responding" | "completed" | "error" = "idle"
) {
  const status = document.querySelector<HTMLParagraphElement>("#interaction-status")!;
  status.textContent = message;
  status.dataset.state = state;
}

function showSkills() {
  stopMonitorRefresh();
  document.querySelector("#welcome")!.setAttribute("hidden", "");
  document.querySelector("#conversation")!.setAttribute("hidden", "");
  document.querySelector("#skills-page")!.removeAttribute("hidden");
  document.querySelector("#notes-page")!.setAttribute("hidden", "");
  document.querySelector("#monitor-page")!.setAttribute("hidden", "");
  document.querySelector("#agents-page")!.setAttribute("hidden", "");
  document.querySelector("#settings-page")!.setAttribute("hidden", "");
  document.querySelector(".composer-wrap")!.setAttribute("hidden", "");
  void refreshSkills().catch((reason) => showSkillError(String(reason)));
}

async function refreshNotes() {
  const notes = await invoke<Note[]>("list_notes");
  const list = document.querySelector<HTMLDivElement>("#notes-list")!;
  const error = document.querySelector<HTMLDivElement>("#notes-error")!;
  error.setAttribute("hidden", "");
  list.innerHTML = notes.length
    ? notes.map((note) => `
      <article class="skill-card note-card" data-id="${escapeHtml(note.id)}">
        <div class="note-details">
          <p class="note-content">${escapeHtml(note.content)}</p>
          <textarea class="note-edit" maxlength="100000" hidden>${escapeHtml(note.content)}</textarea>
          <small>${note.category ? `${escapeHtml(note.category)} · ` : ""}${note.tags.map(escapeHtml).join(", ")}${note.tags.length ? " · " : ""}${formatDate(note.updated_at)}</small>
        </div>
        <div class="skill-actions">
          <button class="secondary-button edit-note">Editar</button>
          <button class="primary-button save-note" hidden>Salvar</button>
          <button class="secondary-button cancel-note-edit" hidden>Cancelar edição</button>
          <button class="danger-button delete-note">Apagar</button>
        </div>
      </article>
    `).join("")
    : `<p class="empty-list">Nenhuma anotação salva.</p>`;
  list.querySelectorAll<HTMLElement>(".note-card").forEach((card) => {
    const note = notes.find((item) => item.id === card.dataset.id)!;
    const content = card.querySelector<HTMLParagraphElement>(".note-content")!;
    const editor = card.querySelector<HTMLTextAreaElement>(".note-edit")!;
    const edit = card.querySelector<HTMLButtonElement>(".edit-note")!;
    const save = card.querySelector<HTMLButtonElement>(".save-note")!;
    const cancel = card.querySelector<HTMLButtonElement>(".cancel-note-edit")!;
    edit.addEventListener("click", () => {
      editor.value = note.content;
      editor.removeAttribute("hidden");
      content.setAttribute("hidden", "");
      edit.setAttribute("hidden", "");
      save.removeAttribute("hidden");
      cancel.removeAttribute("hidden");
    });
    cancel.addEventListener("click", () => refreshNotes());
    save.addEventListener("click", async () => {
      try {
        await invoke("update_note", { noteId: note.id, content: editor.value });
        await refreshNotes();
      } catch (reason) {
        showNotesError(String(reason));
      }
    });
    card.querySelector(".delete-note")!.addEventListener("click", async () => {
      if (!window.confirm("Apagar esta anotação permanentemente?")) return;
      try {
        await invoke("delete_note", { noteId: note.id });
        await refreshNotes();
      } catch (reason) {
        showNotesError(String(reason));
      }
    });
  });
}

function showNotesError(message: string) {
  const error = document.querySelector<HTMLDivElement>("#notes-error")!;
  error.textContent = message;
  error.removeAttribute("hidden");
}

function showNotes() {
  stopMonitorRefresh();
  document.querySelector("#welcome")!.setAttribute("hidden", "");
  document.querySelector("#conversation")!.setAttribute("hidden", "");
  document.querySelector("#skills-page")!.setAttribute("hidden", "");
  document.querySelector("#notes-page")!.removeAttribute("hidden");
  document.querySelector("#monitor-page")!.setAttribute("hidden", "");
  document.querySelector("#agents-page")!.setAttribute("hidden", "");
  document.querySelector("#settings-page")!.setAttribute("hidden", "");
  document.querySelector(".composer-wrap")!.setAttribute("hidden", "");
  void refreshNotes().catch((reason) => showNotesError(String(reason)));
}

function stopMonitorRefresh() {
  if (monitorTimer !== undefined) {
    window.clearInterval(monitorTimer);
    monitorTimer = undefined;
  }
}

async function refreshMonitoring() {
  if (monitorRefreshPending) return;
  monitorRefreshPending = true;
  try {
    const snapshot = await invoke<MonitoringSnapshot>("get_monitoring_state");
    document.querySelector<HTMLDivElement>("#monitor-error")!.setAttribute("hidden", "");
    renderMonitorHealth(snapshot.health);
    const tasks = document.querySelector<HTMLDivElement>("#monitor-tasks")!;
    tasks.innerHTML = snapshot.tasks.length
      ? snapshot.tasks.map((task) => `
        <article class="security-item">
          <div>
            <strong>${escapeHtml(task.agent_name)} · ${operationStatusLabel(task.status)}</strong>
            <code>${escapeHtml(task.task_type)} · ${formatDuration(task.started_at, task.completed_at, task.status)}</code>
            <small>${formatTimestamp(task.started_at)} · ${escapeHtml(task.detail ?? "")}${task.error ? ` · ${escapeHtml(task.error)}` : ""}</small>
          </div>
        </article>
      `).join("")
      : `<p class="empty-list">Nenhuma tarefa registrada.</p>`;

    const tools = document.querySelector<HTMLDivElement>("#monitor-tools")!;
    tools.innerHTML = snapshot.tools.length
      ? snapshot.tools.map((tool) => `
        <article class="security-item">
          <div>
            <strong>${escapeHtml(tool.tool_name)} · ${operationStatusLabel(tool.status)}</strong>
            <code>${formatDuration(tool.started_at, tool.completed_at, tool.status)} · ${formatTimestamp(tool.started_at)}</code>
            <small>${escapeHtml(tool.error ?? tool.result ?? "Sem resultado textual")}</small>
          </div>
        </article>
      `).join("")
      : `<p class="empty-list">Nenhuma ferramenta executada.</p>`;

    const events = document.querySelector<HTMLDivElement>("#monitor-events")!;
    events.innerHTML = snapshot.events.length
      ? snapshot.events.map((event) => `
        <article class="security-item audit-item">
          <div>
            <strong>${escapeHtml(event.event_type)}</strong>
            <code>${escapeHtml(JSON.stringify(event.details))}</code>
            <small>${formatTimestamp(event.timestamp)}</small>
          </div>
        </article>
      `).join("")
      : `<p class="empty-list">Nenhum evento registrado.</p>`;

    document.querySelector<HTMLDivElement>("#agent-status-list")!.innerHTML = `
      <article class="security-item">
        <div><strong>Agente principal</strong><small>Disponível para conversas e ferramentas autorizadas</small></div>
      </article>
    `;
  } catch (reason) {
    logFrontend("ERROR", "monitor.refresh", reason);
    const error = document.querySelector<HTMLDivElement>("#monitor-error")!;
    error.textContent = `Não foi possível atualizar o monitoramento: ${String(reason)}`;
    error.removeAttribute("hidden");
  } finally {
    monitorRefreshPending = false;
  }
}

function formatDuration(startedAt: string, completedAt: string | null, status: string) {
  const duration = Math.max(0, Date.parse(completedAt ?? new Date().toISOString()) - Date.parse(startedAt));
  const seconds = duration / 1000;
  const label = seconds < 60
    ? `${seconds.toFixed(1)} s`
    : `${Math.floor(seconds / 60)} min ${Math.floor(seconds % 60)} s`;
  if (completedAt) return label;
  if (status === "waiting") return `${label} · aguardando`;
  return `${label} · ${seconds >= 30 ? "demorando" : "em andamento"}`;
}

function operationStatusLabel(status: string) {
  switch (status) {
    case "running": return "Em andamento";
    case "waiting": return "Aguardando resposta";
    case "completed": return "Concluída";
    case "failed": return "Falhou";
    case "cancelled": return "Cancelada";
    default: return status;
  }
}

function renderMonitorHealth(health: MonitoringSnapshot["health"]) {
  currentMonitorHealth = health;
  const aiEvents = diagnosticEntries.filter((entry) => entry.context.startsWith("api.groq"));
  const lastAiEvent = aiEvents[aiEvents.length - 1];
  const aiLabel = health.ai === "not_configured"
    ? "Chave não configurada"
    : health.ai === "error"
      ? `Falha ao consultar${health.ai_error ? `: ${health.ai_error}` : ""}`
      : lastAiEvent?.level === "ERROR"
        ? `Falha na última conexão: ${lastAiEvent.message.slice(0, 100)}`
        : lastAiEvent?.message.includes("Sending chat completion request")
          ? "Solicitação em andamento"
          : lastAiEvent?.message.includes("connection test succeeded")
            || /HTTP 2\d\d/.test(lastAiEvent?.message ?? "")
            ? "Conexão validada"
            : "Chave configurada · conexão não testada";
  const voiceLabel = health.voice === "awaiting_command"
    ? "Aguardando comando"
    : health.voice === "listening"
      ? "Reconhecimento ativo"
      : health.voice === "capturing"
        ? "Reconhecendo fala"
        : health.voice === "speaking"
          ? "Síntese em andamento"
          : health.voice === "error"
            ? "Falha"
            : "Em espera";
  const statusLabel = health.overall === "online"
    ? "Operacional"
    : health.overall === "needs_setup"
      ? "Configuração necessária"
      : "Atenção necessária";
  const healthCards = [
    ["Jarvis", statusLabel],
    ["Frontend ↔ backend", health.backend === "online" ? "Conectado" : health.backend],
    ["Armazenamento local", health.storage === "online" ? "Disponível" : health.storage],
    ["Conexão com a IA", aiLabel],
    ["Serviços de voz", voiceLabel]
  ];
  document.querySelector<HTMLDivElement>("#monitor-health")!.innerHTML = healthCards.map(([title, status]) => `
    <article class="health-card">
      <span>${escapeHtml(title)}</span>
      <strong>${escapeHtml(status)}</strong>
    </article>
  `).join("");
}

function appendDiagnosticLog(entry: DiagnosticLogEntry) {
  if (diagnosticEntries.some((existing) => existing.id === entry.id)) return;
  diagnosticEntries.push(entry);
  diagnosticEntries = diagnosticEntries.slice(-500);
  if (!document.querySelector("#monitor-page")?.hasAttribute("hidden")) {
    renderDiagnosticLogs();
  }
}

function parseDiagnosticLogs(content: string): DiagnosticLogEntry[] {
  return content.split("\n").filter(Boolean).map((line, index) => {
    try {
      const entry = JSON.parse(line) as Partial<DiagnosticLogEntry>;
      if (entry.timestamp && entry.level && entry.context && typeof entry.message === "string") {
        return {
          id: entry.id ?? `${entry.timestamp}:${entry.context}:${index}`,
          timestamp: entry.timestamp,
          level: entry.level,
          context: entry.context,
          message: entry.message
        } as DiagnosticLogEntry;
      }
    } catch {
      return {
        id: `unparsed:${index}`,
        timestamp: new Date().toISOString(),
        level: "WARN" as const,
        context: "logs.parse",
        message: line
      };
    }
    return {
      id: `invalid:${index}`,
      timestamp: new Date().toISOString(),
      level: "WARN" as const,
      context: "logs.parse",
      message: line
    };
  });
}

async function refreshMonitorLogs() {
  const result = await invoke<ApplicationLogView>("get_application_logs");
  const loaded = parseDiagnosticLogs(result.content);
  const existing = new Set(diagnosticEntries.map((entry) => entry.id));
  diagnosticEntries = [...diagnosticEntries, ...loaded.filter((entry) => !existing.has(entry.id))]
    .slice(-500);
  renderDiagnosticLogs();
}

function renderDiagnosticLogs() {
  const container = document.querySelector<HTMLDivElement>("#monitor-logs");
  if (!container) return;
  const entries = diagnosticEntries
    .filter((entry) => selectedLogLevel === "ALL" || entry.level === selectedLogLevel)
    .slice(-200)
    .reverse();
  container.innerHTML = entries.length
    ? entries.map((entry) => `
      <article class="monitor-log-entry level-${entry.level.toLowerCase()}">
        <div class="monitor-log-meta">
          <strong>${escapeHtml(entry.level)}</strong>
          <code>${escapeHtml(entry.context)}</code>
          <time>${formatTimestamp(entry.timestamp)}</time>
        </div>
        <p>${escapeHtml(entry.message)}</p>
        ${entry.level === "ERROR" ? `<button class="secondary-button copy-log-error" data-log-id="${escapeHtml(entry.id)}" type="button">Copiar detalhes técnicos</button>` : ""}
      </article>
    `).join("")
    : `<p class="empty-list">Nenhum registro para este filtro.</p>`;
  if (currentMonitorHealth) renderMonitorHealth(currentMonitorHealth);
  renderLatestErrors();
  for (const logContainer of [
    container,
    document.querySelector<HTMLDivElement>("#monitor-errors")!
  ]) {
    logContainer.querySelectorAll<HTMLButtonElement>(".copy-log-error").forEach((button) => {
      button.addEventListener("click", () => void copyDiagnosticEntry(button));
    });
  }
}

function renderLatestErrors() {
  const container = document.querySelector<HTMLDivElement>("#monitor-errors");
  if (!container) return;
  const entries = diagnosticEntries.filter((entry) => entry.level === "ERROR").slice(-5).reverse();
  container.innerHTML = entries.length
    ? entries.map((entry) => `
      <article class="monitor-log-entry level-error">
        <div class="monitor-log-meta">
          <strong>ERROR</strong>
          <code>${escapeHtml(entry.context)}</code>
          <time>${formatTimestamp(entry.timestamp)}</time>
        </div>
        <p>${escapeHtml(entry.message)}</p>
        <button class="secondary-button copy-log-error" data-log-id="${escapeHtml(entry.id)}" type="button">Copiar detalhes técnicos</button>
      </article>
    `).join("")
    : `<p class="empty-list">Nenhum erro registrado.</p>`;
}

async function copyDiagnosticEntry(button: HTMLButtonElement) {
  const entry = diagnosticEntries.find((item) => item.id === button.dataset.logId);
  if (!entry) return;
  try {
    await navigator.clipboard.writeText(JSON.stringify(entry, null, 2));
    button.textContent = "Detalhes copiados";
  } catch (reason) {
    logFrontend("ERROR", "monitor.copy_error", reason);
    const error = document.querySelector<HTMLDivElement>("#monitor-error")!;
    error.textContent = `Não foi possível copiar os detalhes: ${String(reason)}`;
    error.removeAttribute("hidden");
  }
}

function showMonitor() {
  document.querySelector("#welcome")!.setAttribute("hidden", "");
  document.querySelector("#conversation")!.setAttribute("hidden", "");
  document.querySelector("#skills-page")!.setAttribute("hidden", "");
  document.querySelector("#notes-page")!.setAttribute("hidden", "");
  document.querySelector("#settings-page")!.setAttribute("hidden", "");
  document.querySelector("#agents-page")!.setAttribute("hidden", "");
  document.querySelector("#monitor-page")!.removeAttribute("hidden");
  document.querySelector(".composer-wrap")!.setAttribute("hidden", "");
  void refreshMonitoring();
  void refreshMonitorLogs().catch((reason) => {
    logFrontend("ERROR", "monitor.logs", reason);
    const error = document.querySelector<HTMLDivElement>("#monitor-error")!;
    error.textContent = `Não foi possível carregar o histórico de logs: ${String(reason)}`;
    error.removeAttribute("hidden");
  });
  stopMonitorRefresh();
  monitorTimer = window.setInterval(() => void refreshMonitoring(), 3000);
}

function showAgents() {
  document.querySelector("#welcome")!.setAttribute("hidden", "");
  document.querySelector("#conversation")!.setAttribute("hidden", "");
  document.querySelector("#skills-page")!.setAttribute("hidden", "");
  document.querySelector("#notes-page")!.setAttribute("hidden", "");
  document.querySelector("#settings-page")!.setAttribute("hidden", "");
  document.querySelector("#monitor-page")!.setAttribute("hidden", "");
  document.querySelector("#agents-page")!.removeAttribute("hidden");
  document.querySelector(".composer-wrap")!.setAttribute("hidden", "");
  stopMonitorRefresh();
  void refreshMonitoring();
}

async function showSettings() {
  stopMonitorRefresh();
  document.querySelector("#welcome")!.setAttribute("hidden", "");
  document.querySelector("#conversation")!.setAttribute("hidden", "");
  document.querySelector("#skills-page")!.setAttribute("hidden", "");
  document.querySelector("#notes-page")!.setAttribute("hidden", "");
  document.querySelector("#monitor-page")!.setAttribute("hidden", "");
  document.querySelector("#agents-page")!.setAttribute("hidden", "");
  document.querySelector("#settings-page")!.removeAttribute("hidden");
  document.querySelector(".composer-wrap")!.setAttribute("hidden", "");
  try {
    const settings = await invoke<AppSettings>("get_app_settings");
    (document.querySelector("#setting-start-minimized") as HTMLInputElement).checked = settings.start_minimized;
    (document.querySelector("#setting-start-windows") as HTMLInputElement).checked = settings.start_with_windows;
    (document.querySelector("#setting-voice-background") as HTMLInputElement).checked = settings.voice_in_background;
    (document.querySelector("#setting-notifications") as HTMLInputElement).checked = settings.notifications_enabled;
    (document.querySelector("#setting-wake-word") as HTMLInputElement).checked = settings.wake_word_enabled;
    (document.querySelector("#setting-wake-timeout") as HTMLInputElement).value = String(settings.wake_timeout_seconds);
    wakeTimeoutSeconds = settings.wake_timeout_seconds;
    (document.querySelector("#setting-close-behavior") as HTMLSelectElement).value = settings.close_behavior;
    const theme = settings.theme === "dim" ? "dim" : "dark";
    (document.querySelector("#setting-theme") as HTMLSelectElement).value = theme;
    applyTheme(theme);
  } catch (reason) {
    showSettingsError(String(reason));
  }
  void refreshGroqSettings().catch((reason) => {
    showGroqConnectionStatus(`Não foi possível carregar as configurações da Groq: ${String(reason)}`, "error");
  });
  void refreshRuntimeSettings().catch((reason) => {
    showSettingsError(`Não foi possível carregar as configurações internas: ${String(reason)}`);
  });
  void refreshSecurity().catch((reason) => showSecurityError(String(reason)));
  void refreshMemory().catch((reason) => showSettingsError(String(reason)));
  void refreshApplicationLogs().catch((reason) => showLogsError(String(reason)));
}

function showSettingsError(message: string) {
  const error = document.querySelector<HTMLDivElement>("#settings-error")!;
  error.textContent = message;
  error.removeAttribute("hidden");
}

async function refreshApplicationLogs() {
  const result = await invoke<ApplicationLogView>("get_application_logs");
  document.querySelector<HTMLParagraphElement>("#log-path")!.textContent = result.path;
  const viewer = document.querySelector<HTMLTextAreaElement>("#log-viewer")!;
  viewer.value = result.content.trimEnd();
  viewer.scrollTop = viewer.scrollHeight;
  document.querySelector<HTMLDivElement>("#logs-error")!.setAttribute("hidden", "");
}

function showLogsError(message: string) {
  const error = document.querySelector<HTMLDivElement>("#logs-error")!;
  error.textContent = message;
  error.removeAttribute("hidden");
}

async function refreshMemory() {
  const entries = await invoke<MemoryEntry[]>("list_memories");
  const list = document.querySelector<HTMLDivElement>("#memory-list")!;
  list.innerHTML = entries.length
    ? entries.map((entry) => `
      <article class="security-item">
        <div>
          <strong>${escapeHtml(entry.category)} · importância ${entry.importance}</strong>
          <code>${escapeHtml(entry.content)}</code>
          <small>${entry.key ? `Chave ${escapeHtml(entry.key)} · ` : ""}${formatDate(entry.updated_at)}</small>
        </div>
        <button class="danger-button remove-memory" data-id="${escapeHtml(entry.id)}">Remover</button>
      </article>
    `).join("")
    : `<p class="empty-list">Nenhuma memória persistente.</p>`;
  list.querySelectorAll<HTMLButtonElement>(".remove-memory").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await invoke("remove_memory", { memoryId: button.dataset.id });
        await refreshMemory();
      } catch (reason) {
        showSettingsError(String(reason));
      }
    });
  });
}

function securityModeDescription(mode: SecurityMode) {
  const descriptions: Record<SecurityMode, string> = {
    full_autonomy: "Executa operações seguras sem perguntar. Exclusões, instalação e ações críticas continuam exigindo confirmação explícita.",
    interactive: "Solicita autorização antes de cada operação sem permissão existente. As decisões são limitadas ao recurso e à duração escolhidos.",
    read_only: "Permite consultas e leituras apenas dentro dos diretórios confiáveis. Bloqueia alterações, execução de scripts e operações destrutivas."
  };
  return descriptions[mode];
}

async function refreshSecurity() {
  const state = await invoke<SecurityState>("get_security_state");
  document.querySelector<HTMLDivElement>("#security-error")!.setAttribute("hidden", "");
  const mode = document.querySelector<HTMLSelectElement>("#security-mode")!;
  mode.value = state.mode;
  document.querySelector<HTMLParagraphElement>("#security-description")!.textContent =
    securityModeDescription(state.mode);

  const roots = document.querySelector<HTMLDivElement>("#trusted-locations")!;
  roots.innerHTML = state.trusted_roots.length
    ? state.trusted_roots.map((path) => `
      <article class="security-item">
        <code>${escapeHtml(path)}</code>
        <button class="danger-button remove-trusted-location" data-path="${escapeHtml(path)}">Remover</button>
      </article>
    `).join("")
    : `<p class="empty-list">Nenhum diretório confiável. No modo limitado, leituras ficam bloqueadas até adicionar um local.</p>`;
  roots.querySelectorAll<HTMLButtonElement>(".remove-trusted-location").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await invoke("remove_trusted_location", { path: button.dataset.path });
        await refreshSecurity();
      } catch (reason) {
        showSecurityError(String(reason));
      }
    });
  });

  const grants = document.querySelector<HTMLDivElement>("#permission-grants")!;
  grants.innerHTML = state.permissions.length
    ? state.permissions.map((permission) => `
      <article class="security-item">
        <div>
          <strong>${escapeHtml(permission.operation)}</strong>
          <code>${escapeHtml(permission.resource)}</code>
          <small>${escapeHtml(permission.scope)}${permission.task_id ? ` · tarefa ${escapeHtml(permission.task_id)}` : ""}${permission.expires_at ? ` · expira ${formatDate(permission.expires_at)}` : ""}</small>
        </div>
        <button class="danger-button revoke-permission" data-id="${escapeHtml(permission.id)}">Revogar</button>
      </article>
    `).join("")
    : `<p class="empty-list">Nenhuma permissão concedida.</p>`;
  grants.querySelectorAll<HTMLButtonElement>(".revoke-permission").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await invoke("revoke_permission", { permissionId: button.dataset.id });
        await refreshSecurity();
      } catch (reason) {
        showSecurityError(String(reason));
      }
    });
  });

  const pending = document.querySelector<HTMLDivElement>("#pending-permissions")!;
  pending.innerHTML = state.pending_requests.length
    ? state.pending_requests.map((request) => `
      <article class="security-item">
        <div>
          <strong>${escapeHtml(request.operation)}</strong>
          <code>${escapeHtml(request.resource)}</code>
          <small>Risco ${escapeHtml(request.risk)} · ${escapeHtml(request.reason)}</small>
        </div>
        <button class="secondary-button review-permission" data-id="${escapeHtml(request.id)}">Revisar</button>
      </article>
    `).join("")
    : `<p class="empty-list">Nenhuma solicitação pendente.</p>`;
  pending.querySelectorAll<HTMLButtonElement>(".review-permission").forEach((button) => {
    button.addEventListener("click", () => {
      const request = state.pending_requests.find((item) => item.id === button.dataset.id);
      if (request) enqueuePermissionPrompt(request);
    });
  });

  const history = document.querySelector<HTMLDivElement>("#security-history")!;
  history.innerHTML = state.audit_history.length
    ? state.audit_history.map((entry) => `
      <article class="security-item audit-item">
        <div>
          <strong>${escapeHtml(entry.operation)} · ${escapeHtml(entry.decision)}</strong>
          <code>${escapeHtml(entry.resource)}</code>
          <small>${escapeHtml(entry.mode)} · ${escapeHtml(entry.result)} · ${formatDate(entry.created_at)}</small>
        </div>
      </article>
    `).join("")
    : `<p class="empty-list">Nenhuma operação de segurança registrada.</p>`;
}

function showSecurityError(message: string) {
  const error = document.querySelector<HTMLDivElement>("#security-error")!;
  error.textContent = message;
  error.removeAttribute("hidden");
}

function enqueuePermissionPrompt(request: PermissionRequest) {
  if (activePermissionRequest?.id === request.id
      || permissionQueue.some((item) => item.id === request.id)) return;
  permissionQueue.push(request);
  if (!activePermissionRequest) showNextPermissionPrompt();
}

function showNextPermissionPrompt() {
  activePermissionRequest = permissionQueue.shift() ?? null;
  const dialog = document.querySelector<HTMLDivElement>("#permission-dialog")!;
  if (!activePermissionRequest) {
    dialog.setAttribute("hidden", "");
    return;
  }
  const request = activePermissionRequest;
  document.querySelector<HTMLParagraphElement>("#permission-reason")!.textContent = request.reason;
  document.querySelector<HTMLDListElement>(".permission-details")!.querySelector("#permission-operation")!.textContent =
    request.operation.replaceAll("_", " ");
  document.querySelector<HTMLElement>("#permission-resource")!.textContent = request.resource;
  document.querySelector<HTMLElement>("#permission-risk")!.textContent = request.risk;
  document.querySelector<HTMLElement>("#permission-agent")!.textContent =
    `${request.agent_id} · tarefa ${request.task_id}`;
  const actions = document.querySelector<HTMLDivElement>("#permission-actions")!;
  const critical = request.risk === "critical"
    || ["delete_file", "terminate_process", "install_program"].includes(request.operation);
  const scopes: Array<{ value: PermissionScope; label: string }> = critical
    ? [{ value: "single_operation", label: "Permitir esta operação" }]
    : [
        { value: "single_operation", label: "Permitir uma vez" },
        { value: "task", label: "Permitir nesta tarefa" },
        { value: "session", label: "Permitir nesta sessão" },
        { value: "permanent", label: "Permitir até revogar" }
      ];
  actions.innerHTML = scopes.map(({ value, label }) => `
    <button class="primary-button allow-permission" data-scope="${value}">${label}</button>
  `).join("");
  actions.querySelectorAll<HTMLButtonElement>(".allow-permission").forEach((button) => {
    button.addEventListener("click", () => {
      void resolveActivePermission(true, button.dataset.scope as PermissionScope);
    });
  });
  dialog.removeAttribute("hidden");
  actions.querySelector<HTMLButtonElement>("button")?.focus();
}

async function resolveActivePermission(allow: boolean, scope: PermissionScope | null) {
  if (!activePermissionRequest || permissionDecisionPending) return;
  permissionDecisionPending = true;
  const request = activePermissionRequest;
  document.querySelectorAll<HTMLButtonElement>(
    "#permission-actions button, #deny-permission"
  ).forEach((button) => (button.disabled = true));
  try {
    await invoke("resolve_permission", {
      requestId: request.id,
      allow,
      scope
    });
    activePermissionRequest = null;
    permissionDecisionPending = false;
    showNextPermissionPrompt();
    await refreshSecurity();
  } catch (reason) {
    permissionDecisionPending = false;
    document.querySelectorAll<HTMLButtonElement>(
      "#permission-actions button, #deny-permission"
    ).forEach((button) => (button.disabled = false));
    try {
      const state = await invoke<SecurityState>("get_security_state");
      if (!state.pending_requests.some((item) => item.id === request.id)) {
        activePermissionRequest = null;
        showNextPermissionPrompt();
        await refreshSecurity();
        return;
      }
    } catch (stateError) {
      showSecurityError(
        `${String(reason)} Não foi possível atualizar o estado da solicitação: ${String(stateError)}`
      );
      return;
    }
    showSecurityError(String(reason));
  }
}

function escapeHtml(value: string) {
  const element = document.createElement("div");
  element.textContent = value;
  return element.innerHTML;
}

function applyTheme(theme: string) {
  document.documentElement.dataset.theme = theme === "dim" ? "dim" : "dark";
}

function formatDate(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.valueOf()) ? "" : date.toLocaleDateString("pt-BR", {
    day: "2-digit",
    month: "short"
  });
}

function formatTimestamp(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.valueOf()) ? "" : date.toLocaleString("pt-BR", {
    day: "2-digit",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit"
  });
}

document.querySelector("#new-chat")!.addEventListener("click", async () => {
  try {
    await createConversation();
  } catch (reason) {
    showChatError(`Não foi possível criar a conversa: ${String(reason)}`);
  }
});
document.querySelector("#send")!.addEventListener("click", () => sendMessage());
document.querySelector<HTMLTextAreaElement>("#input")!.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    sendMessage();
  }
});
document.querySelector("#search")!.addEventListener("input", (event) => {
  const search = (event.target as HTMLInputElement).value;
  window.clearTimeout(conversationSearchTimer);
  conversationSearchTimer = window.setTimeout(() => {
    void refreshConversations(search).catch((reason) => {
      showChatError(`Não foi possível pesquisar conversas: ${String(reason)}`);
    });
  }, 160);
});
document.querySelector("#collapse")!.addEventListener("click", () => {
  document.querySelector("#sidebar")!.classList.add("collapsed");
});
document.querySelector("#menu")!.addEventListener("click", () => {
  document.querySelector("#sidebar")!.classList.remove("collapsed");
});
document.querySelectorAll<HTMLButtonElement>(".suggestions button").forEach((button) => {
  button.addEventListener("click", async () => {
    try {
      await createConversation(button.dataset.prompt!.slice(0, 48));
      const input = document.querySelector<HTMLTextAreaElement>("#input")!;
      input.value = button.dataset.prompt!;
      await sendMessage();
    } catch (reason) {
      showChatError(`Não foi possível iniciar a solicitação: ${String(reason)}`);
    }
  });
});

document.querySelector("#skills-button")!.addEventListener("click", showSkills);
document.querySelector("#notes-button")!.addEventListener("click", showNotes);
document.querySelector("#monitor-button")!.addEventListener("click", showMonitor);
document.querySelector("#agents-button")!.addEventListener("click", showAgents);
document.querySelector("#settings-button")!.addEventListener("click", showSettings);
document.querySelector<HTMLSelectElement>("#security-mode")!.addEventListener("change", (event) => {
  const mode = (event.target as HTMLSelectElement).value as SecurityMode;
  document.querySelector<HTMLParagraphElement>("#security-description")!.textContent =
    securityModeDescription(mode);
});
document.querySelector("#refresh-security")!.addEventListener("click", () => {
  void refreshSecurity().catch((reason) => showSecurityError(String(reason)));
});
document.querySelector("#refresh-monitor")!.addEventListener("click", () => {
  void refreshMonitoring();
});
document.querySelector<HTMLSelectElement>("#monitor-log-filter")!.addEventListener("change", (event) => {
  selectedLogLevel = (event.target as HTMLSelectElement).value;
  renderDiagnosticLogs();
});
document.querySelector("#monitor-open-logs")!.addEventListener("click", async () => {
  try {
    await invoke("open_application_log_folder");
  } catch (reason) {
    const error = document.querySelector<HTMLDivElement>("#monitor-error")!;
    error.textContent = `Não foi possível abrir a pasta de logs: ${String(reason)}`;
    error.removeAttribute("hidden");
  }
});
document.querySelector("#refresh-memory")!.addEventListener("click", () => {
  void refreshMemory().catch((reason) => showSettingsError(String(reason)));
});
document.querySelector("#refresh-logs")!.addEventListener("click", async () => {
  try {
    await refreshApplicationLogs();
  } catch (reason) {
    showLogsError(`Não foi possível carregar os logs: ${String(reason)}`);
  }
});
document.querySelector("#open-log-folder")!.addEventListener("click", async () => {
  try {
    await invoke("open_application_log_folder");
  } catch (reason) {
    showLogsError(`Não foi possível abrir a pasta de logs: ${String(reason)}`);
  }
});
document.querySelector<HTMLFormElement>("#subagent-form")!.addEventListener("submit", async (event) => {
  event.preventDefault();
  const objective = (document.querySelector("#subagent-objective") as HTMLInputElement).value.trim();
  const results = document.querySelector<HTMLDivElement>("#subagent-results")!;
  results.innerHTML = `<p class="empty-list">Planejando e executando subagentes...</p>`;
  try {
    const tasks = await invoke<Array<{
      role: string;
      objective: string;
      result: string | null;
      error: string | null;
    }>>("run_subagents", { objective });
    results.innerHTML = tasks.length
      ? tasks.map((task) => `
        <article class="security-item">
          <div>
            <strong>${escapeHtml(task.role)}</strong>
            <code>${escapeHtml(task.objective)}</code>
            <small>${escapeHtml(task.error ?? task.result ?? "Sem resultado")}</small>
          </div>
        </article>
      `).join("")
      : `<p class="empty-list">Nenhum subagente foi criado.</p>`;
  } catch (reason) {
    results.innerHTML = `<p class="empty-list">${escapeHtml(String(reason))}</p>`;
  }
});
document.querySelector("#cancel-running-tasks")!.addEventListener("click", async () => {
  try {
    await invoke("cancel_running_tasks");
    await refreshMonitoring();
  } catch (reason) {
    showChatError(String(reason));
  }
});
document.querySelector<HTMLFormElement>("#memory-form")!.addEventListener("submit", async (event) => {
  event.preventDefault();
  const category = (document.querySelector("#memory-category") as HTMLSelectElement).value;
  const key = (document.querySelector("#memory-key") as HTMLInputElement).value.trim();
  const content = (document.querySelector("#memory-content") as HTMLInputElement).value.trim();
  const importance = Number((document.querySelector("#memory-importance") as HTMLInputElement).value);
  try {
    await invoke("upsert_memory", {
      category,
      key: key || null,
      content,
      importance
    });
    (document.querySelector("#memory-key") as HTMLInputElement).value = "";
    (document.querySelector("#memory-content") as HTMLInputElement).value = "";
    await refreshMemory();
  } catch (reason) {
    showSettingsError(String(reason));
  }
});
document.querySelector("#save-security-mode")!.addEventListener("click", async () => {
  const mode = document.querySelector<HTMLSelectElement>("#security-mode")!.value as SecurityMode;
  if (mode === "full_autonomy"
      && !window.confirm("Autonomia total executa operações não críticas sem perguntar. Ações destrutivas e críticas ainda exigem confirmação. Aplicar?")) {
    return;
  }
  try {
    await invoke("set_security_mode", { mode });
    document.querySelector<HTMLDivElement>("#security-error")!.setAttribute("hidden", "");
    await refreshSecurity();
  } catch (reason) {
    showSecurityError(String(reason));
  }
});
document.querySelector<HTMLFormElement>("#trusted-location-form")!.addEventListener("submit", async (event) => {
  event.preventDefault();
  const input = document.querySelector<HTMLInputElement>("#trusted-location-path")!;
  try {
    await invoke("add_trusted_location", { path: input.value.trim() });
    input.value = "";
    await refreshSecurity();
  } catch (reason) {
    showSecurityError(String(reason));
  }
});
document.querySelector("#reset-security")!.addEventListener("click", async () => {
  if (!window.confirm("Revogar todas as permissões e remover todos os locais confiáveis?")) return;
  try {
    await invoke("reset_security_permissions");
    permissionQueue = [];
    activePermissionRequest = null;
    document.querySelector("#permission-dialog")!.setAttribute("hidden", "");
    await refreshSecurity();
  } catch (reason) {
    showSecurityError(String(reason));
  }
});
document.querySelector("#deny-permission")!.addEventListener("click", () => {
  void resolveActivePermission(false, null);
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && activePermissionRequest) {
    void resolveActivePermission(false, null);
  }
});
document.querySelector("#show-add-note")!.addEventListener("click", () => {
  document.querySelector("#note-form")!.removeAttribute("hidden");
  document.querySelector<HTMLTextAreaElement>("#note-content")!.focus();
});
document.querySelector("#cancel-add-note")!.addEventListener("click", () => {
  document.querySelector("#note-form")!.setAttribute("hidden", "");
});
document.querySelector<HTMLFormElement>("#note-form")!.addEventListener("submit", async (event) => {
  event.preventDefault();
  const content = document.querySelector<HTMLTextAreaElement>("#note-content")!.value.trim();
  const category = document.querySelector<HTMLInputElement>("#note-category")!.value.trim();
  const tags = document.querySelector<HTMLInputElement>("#note-tags")!.value
    .split(",")
    .map((tag) => tag.trim())
    .filter(Boolean);
  try {
    await invoke("create_note", { content, category: category || null, tags });
    document.querySelector("#note-form")!.setAttribute("hidden", "");
    document.querySelector<HTMLTextAreaElement>("#note-content")!.value = "";
    document.querySelector<HTMLInputElement>("#note-category")!.value = "";
    document.querySelector<HTMLInputElement>("#note-tags")!.value = "";
    await refreshNotes();
  } catch (reason) {
    showNotesError(String(reason));
  }
});
document.querySelector("#save-settings")!.addEventListener("click", async () => {
  const settings: AppSettings = {
    close_behavior: (document.querySelector("#setting-close-behavior") as HTMLSelectElement).value as AppSettings["close_behavior"],
    start_minimized: (document.querySelector("#setting-start-minimized") as HTMLInputElement).checked,
    start_with_windows: (document.querySelector("#setting-start-windows") as HTMLInputElement).checked,
    voice_in_background: (document.querySelector("#setting-voice-background") as HTMLInputElement).checked,
    notifications_enabled: (document.querySelector("#setting-notifications") as HTMLInputElement).checked,
    wake_word_enabled: (document.querySelector("#setting-wake-word") as HTMLInputElement).checked,
    wake_timeout_seconds: Number((document.querySelector("#setting-wake-timeout") as HTMLInputElement).value),
    theme: (document.querySelector("#setting-theme") as HTMLSelectElement).value
  };
  if (!Number.isInteger(settings.wake_timeout_seconds) || settings.wake_timeout_seconds < 2 || settings.wake_timeout_seconds > 15) {
    showSettingsError("O tempo de espera deve ser entre 2 e 15 segundos.");
    return;
  }
  try {
    await invoke("save_app_settings", { settings });
    applyTheme(settings.theme);
    wakeTimeoutSeconds = settings.wake_timeout_seconds;
    document.querySelector<HTMLDivElement>("#settings-error")!.setAttribute("hidden", "");
  } catch (reason) {
    showSettingsError(String(reason));
  }
});
document.querySelector("#toggle-groq-key")!.addEventListener("click", () => {
  const input = document.querySelector<HTMLInputElement>("#groq-api-key")!;
  const button = document.querySelector<HTMLButtonElement>("#toggle-groq-key")!;
  const visible = input.type === "password";
  input.type = visible ? "text" : "password";
  button.textContent = visible ? "Ocultar" : "Mostrar";
  button.setAttribute("aria-label", visible ? "Ocultar chave" : "Mostrar chave");
});
document.querySelector("#save-runtime-settings")!.addEventListener("click", async () => {
  const button = document.querySelector<HTMLButtonElement>("#save-runtime-settings")!;
  const error = document.querySelector<HTMLDivElement>("#runtime-settings-error")!;
  const status = document.querySelector<HTMLParagraphElement>("#runtime-settings-status")!;
  const settings: RuntimeSettings = {
    jarvis_name: (document.querySelector<HTMLInputElement>("#runtime-jarvis-name")!).value.trim(),
    jarvis_language: (document.querySelector<HTMLInputElement>("#runtime-jarvis-language")!).value.trim(),
    vosk_model_path: (document.querySelector<HTMLInputElement>("#runtime-vosk-path")!).value.trim()
  };
  button.disabled = true;
  status.textContent = "Salvando configurações locais...";
  try {
    await invoke("save_runtime_settings", { settings });
    error.setAttribute("hidden", "");
    status.textContent = "Configurações salvas. As próximas requisições usarão o nome e idioma atualizados.";
  } catch (reason) {
    status.textContent = "";
    error.textContent = `Não foi possível salvar as configurações: ${String(reason)}`;
    error.removeAttribute("hidden");
  } finally {
    button.disabled = false;
  }
});
document.querySelector("#load-groq-models")!.addEventListener("click", async () => {
  const button = document.querySelector<HTMLButtonElement>("#load-groq-models")!;
  setGroqActionsBusy(true);
  button.textContent = "Carregando...";
  showGroqConnectionStatus("Buscando modelos disponíveis na API da Groq...", "pending");
  try {
    const models = await invoke<string[]>("get_groq_models");
    const options = document.querySelector<HTMLDataListElement>("#groq-model-options")!;
    options.replaceChildren(...models.map((model) => {
      const option = document.createElement("option");
      option.value = model;
      return option;
    }));
    showGroqConnectionStatus(
      `${models.length} modelos disponíveis. Escolha um ou informe outro identificador.`,
      "success"
    );
  } catch (reason) {
    showGroqConnectionStatus(`Não foi possível carregar os modelos: ${String(reason)}`, "error");
  } finally {
    button.textContent = "Carregar modelos";
    setGroqActionsBusy(false);
  }
});
document.querySelector("#save-groq-settings")!.addEventListener("click", async () => {
  setGroqActionsBusy(true);
  showGroqConnectionStatus("Salvando no cofre de credenciais do sistema...", "pending");
  try {
    await saveGroqProviderSettings();
    showGroqConnectionStatus("Configuração salva com segurança.", "success");
  } catch (reason) {
    showGroqConnectionStatus(`Não foi possível salvar: ${String(reason)}`, "error");
  } finally {
    setGroqActionsBusy(false);
    await refreshGroqSettings().catch(() => undefined);
  }
});
document.querySelector("#test-groq-connection")!.addEventListener("click", async () => {
  setGroqActionsBusy(true);
  showGroqConnectionStatus("Salvando e testando a conexão com a Groq...", "pending");
  try {
    await saveGroqProviderSettings();
    const result = await invoke<string>("test_groq_connection");
    showGroqConnectionStatus(result, "success");
  } catch (reason) {
    showGroqConnectionStatus(`Falha no teste: ${String(reason)}`, "error");
    await refreshGroqSettings().catch(() => undefined);
  } finally {
    setGroqActionsBusy(false);
  }
});
document.querySelector("#remove-groq-key")!.addEventListener("click", async () => {
  if (!window.confirm("Remover a chave da Groq do cofre seguro do sistema?")) return;
  setGroqActionsBusy(true);
  showGroqConnectionStatus("Removendo chave...", "pending");
  try {
    await invoke("remove_groq_api_key");
    document.querySelector<HTMLInputElement>("#groq-api-key")!.value = "";
    await refreshGroqSettings();
    showGroqConnectionStatus("Chave removida do cofre seguro.", "success");
  } catch (reason) {
    showGroqConnectionStatus(`Não foi possível remover a chave: ${String(reason)}`, "error");
  } finally {
    setGroqActionsBusy(false);
  }
});
document.querySelector("#reload-devices")!.addEventListener("click", async () => {
  try {
    const devices = await invoke<string[]>("list_audio_devices");
    document.querySelector("#audio-devices")!.innerHTML = devices.length
      ? devices.map((device) => `<button class="secondary-button">${escapeHtml(device)}</button>`).join("")
      : "<p>Nenhum dispositivo de entrada encontrado.</p>";
  } catch (reason) {
    showSettingsError(String(reason));
  }
});
document.querySelector("#show-add-skill")!.addEventListener("click", () => {
  document.querySelector("#skill-form")!.removeAttribute("hidden");
});
document.querySelector("#cancel-add-skill")!.addEventListener("click", () => {
  document.querySelector("#skill-form")!.setAttribute("hidden", "");
});
document.querySelector<HTMLFormElement>("#skill-form")!.addEventListener("submit", async (event) => {
  event.preventDefault();
  const name = document.querySelector<HTMLInputElement>("#skill-name")!.value.trim();
  const sourceUrl = document.querySelector<HTMLInputElement>("#skill-url")!.value.trim();
  const error = document.querySelector<HTMLDivElement>("#skill-error")!;
  error.setAttribute("hidden", "");
  try {
    await invoke("install_skill", { name, sourceUrl });
    document.querySelector<HTMLInputElement>("#skill-name")!.value = "";
    document.querySelector<HTMLInputElement>("#skill-url")!.value = "";
    document.querySelector("#skill-form")!.setAttribute("hidden", "");
    await refreshSkills();
  } catch (reason) {
    showSkillError(String(reason));
  }
});

document.querySelector("#voice")!.addEventListener("click", async () => {
  setInteractionStatus(
    voiceListening ? "Desativando escuta..." : "Iniciando reconhecimento de voz...",
    "listening"
  );
  try {
    if (voiceListening) {
      await invoke("stop_voice_listener");
      voiceListening = false;
    } else {
      const settings = await invoke<AppSettings>("get_app_settings");
      if (!settings.wake_word_enabled) {
        showSettings();
        showSettingsError("Ative o reconhecimento da palavra de ativação nas configurações.");
        return;
      }
      await invoke("start_voice_listener");
      voiceListening = true;
    }
  } catch (reason) {
    setInteractionStatus("Falha ao controlar o microfone", "error");
    showChatError(`Não foi possível controlar a escuta: ${String(reason)}`);
  }
});

registerListener<{ state: string }>("jarvis:voice-state", (payload) => {
  const state = payload.state;
  voiceListening = ["listening", "capturing", "awaiting_command", "speaking"].includes(state);
  const button = document.querySelector<HTMLButtonElement>("#voice")!;
  const stopButton = document.querySelector<HTMLButtonElement>("#stop-speech")!;
  button.classList.toggle("active", voiceListening);
  stopButton.hidden = state !== "speaking";
  if (state === "awaiting_command") setInteractionStatus("Aguardando sua solicitação", "listening");
  else if (state === "capturing") setInteractionStatus("Reconhecendo sua fala", "listening");
  else if (state === "listening") setInteractionStatus("Aguardando “Jarvis”", "listening");
  else if (state === "speaking") setInteractionStatus("Respondendo por voz", "responding");
  else if (state === "error") setInteractionStatus("Falha na escuta", "error");
  else if (state === "paused") setInteractionStatus("Escuta desativada", "idle");
  button.title = state === "listening"
    ? "Escutando pela palavra Jarvis"
    : state === "awaiting_command"
      ? "Jarvis está aguardando sua solicitação"
      : state === "capturing"
      ? "Capturando comando"
      : state === "speaking"
        ? "Respondendo por voz"
        : state === "error"
          ? "Falha na escuta por voz"
          : "Escuta pausada";
});

registerListener<{ state: string }>("jarvis:interaction-state", (payload) => {
  const states: Record<string, string> = {
    thinking: "Jarvis está pensando...",
    completed: "Resposta pronta",
    error: "Solicitação não concluída"
  };
  const state = payload.state;
  const visualState = state === "thinking" ? "thinking" : state === "completed" ? "completed" : state === "error" ? "error" : "idle";
  setInteractionStatus(states[state] ?? "Pronto", visualState);
});

document.querySelector("#stop-speech")!.addEventListener("click", async () => {
  try {
    await invoke("stop_speaking");
  } catch (reason) {
    showChatError(`Não foi possível interromper a fala: ${String(reason)}`);
  }
});

registerListener("jarvis:tray-toggle-voice", async () => {
  try {
    if (voiceListening) {
      await invoke("stop_voice_listener");
      voiceListening = false;
    } else {
      await invoke("start_voice_listener");
      voiceListening = true;
    }
  } catch (reason) {
    showSettingsError(String(reason));
  }
});

registerListener("jarvis:open-settings", () => showSettings());

registerListener<PermissionRequest>("jarvis:permission-request", (payload) => {
  enqueuePermissionPrompt(payload);
  void refreshSecurity().catch((reason) => showSecurityError(String(reason)));
});

registerListener<{ text: string }>("jarvis:voice-command", async (payload) => {
  if (!payload.text) return;
  if (document.querySelector<HTMLButtonElement>("#send")!.disabled) {
    showChatError("Estou terminando a resposta anterior. Tente a solicitação novamente.");
    await invoke("resume_voice_listener").catch((reason) => {
      showChatError(`Não foi possível rearmar a escuta: ${String(reason)}`);
    });
    return;
  }
  window.clearTimeout(wakePromptTimer);
  setInteractionStatus("Comando de voz recebido", "thinking");
  const input = document.querySelector<HTMLTextAreaElement>("#input")!;
  input.value = payload.text;
  await sendMessage(true);
});

registerListener("jarvis:wake-word", async () => {
  window.clearTimeout(wakePromptTimer);
  try {
    if (!selectedConversation) await createConversation();
    document.querySelector("#welcome")!.setAttribute("hidden", "");
    document.querySelector("#conversation")!.removeAttribute("hidden");
    document.querySelector("#skills-page")!.setAttribute("hidden", "");
    document.querySelector("#notes-page")!.setAttribute("hidden", "");
    document.querySelector("#settings-page")!.setAttribute("hidden", "");
    document.querySelector(".composer-wrap")!.removeAttribute("hidden");
    document.querySelector<HTMLTextAreaElement>("#input")!.focus();
    setInteractionStatus("Ouvindo. Pode falar.", "listening");
    wakePromptTimer = window.setTimeout(() => {
      setInteractionStatus("Ainda estou ouvindo", "listening");
      void invoke("speak_text", { text: "Olá, senhor. Qual é o problema?" })
        .catch((reason) => {
          setInteractionStatus(`Fala indisponível: ${String(reason)}`, "error");
          logFrontend("ERROR", "voice.synthesis", reason);
        });
    }, wakeTimeoutSeconds * 1000);
  } catch (reason) {
    setInteractionStatus("Não foi possível iniciar a interação por voz", "error");
    showChatError(`Não foi possível iniciar a interação: ${String(reason)}`);
  }
});

registerListener<{ type: string; detail: string }>("jarvis:session-event", async (payload) => {
  if (payload.detail.includes("SessionLock")) {
    if (voiceListening) {
      await invoke("stop_voice_listener");
      voiceListening = false;
    }
  } else if (payload.detail.includes("SessionUnlock")) {
    const settings = await invoke<AppSettings>("get_app_settings");
    if (settings.voice_in_background && settings.wake_word_enabled && !voiceListening) {
      await invoke("start_voice_listener");
      voiceListening = true;
    }
  } else if (payload.detail.includes("Resume") && payload.type === "power_mode") {
    const settings = await invoke<AppSettings>("get_app_settings");
    if (settings.voice_in_background && settings.wake_word_enabled && !voiceListening) {
      await invoke("start_voice_listener");
      voiceListening = true;
    }
  }
});

await Promise.all(listenerRegistrations);

void refreshConversations().catch((reason) => {
  showChatError(`Não foi possível carregar as conversas: ${String(reason)}`);
});

void invoke<AppSettings>("get_app_settings")
  .then(async (settings) => {
    wakeTimeoutSeconds = settings.wake_timeout_seconds;
    if (settings.voice_in_background && settings.wake_word_enabled) {
      await invoke("start_voice_listener");
      voiceListening = true;
    }
  })
  .catch((reason) => showChatError(`Não foi possível carregar as preferências: ${String(reason)}`));
