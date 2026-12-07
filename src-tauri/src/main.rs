#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use base64::Engine;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    path::PathBuf,
};
use tauri::{
    menu::MenuBuilder,
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, State, WindowEvent,
};
use tipo_jarvis::skills::manager as skill_manager;
use tipo_jarvis::{
    agent::{executor, planner},
    interaction, memory, monitor,
    notes::manager as note_manager,
    security::{
        manager::PermissionManager,
        models::{Authorization, OperationRequest, PermissionScope, Risk, SecurityMode},
    },
    storage::{conversations, Storage},
    tools::python as python_tools,
};
use tokio::sync::{oneshot, Mutex as AsyncMutex};

struct StorageState {
    storage: Mutex<Option<Storage>>,
}

struct LogState {
    logger: Mutex<Option<ApplicationLogger>>,
}

struct ApplicationLogger {
    directory: PathBuf,
    path: PathBuf,
    lock: Mutex<()>,
}

#[derive(Clone, serde::Serialize)]
struct ApplicationLogEntry {
    id: String,
    timestamp: String,
    level: String,
    context: String,
    message: String,
}

impl ApplicationLogger {
    fn open(directory: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        Ok(Self {
            path: directory.join("jarvis.log"),
            directory,
            lock: Mutex::new(()),
        })
    }

    fn write(
        &self,
        level: &str,
        context: &str,
        message: &str,
    ) -> Result<ApplicationLogEntry, String> {
        let _guard = self.lock.lock().map_err(|_| "log lock failed")?;
        let entry = ApplicationLogEntry {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp: tipo_jarvis::storage::json::local_timestamp(),
            level: level.to_string(),
            context: context.chars().take(128).collect(),
            message: redact_log_message(message).chars().take(4000).collect(),
        };
        let mut line = serde_json::to_vec(&entry).map_err(|error| error.to_string())?;
        line.push(b'\n');
        self.rotate_if_needed(line.len() as u64)?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|error| error.to_string())?;
        file.write_all(&line).map_err(|error| error.to_string())?;
        Ok(entry)
    }

    fn rotate_if_needed(&self, incoming_bytes: u64) -> Result<(), String> {
        const MAX_BYTES: u64 = 1024 * 1024;
        const BACKUPS: usize = 3;
        let current_size = match fs::metadata(&self.path) {
            Ok(metadata) => metadata.len(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
            Err(error) => return Err(error.to_string()),
        };
        if current_size + incoming_bytes <= MAX_BYTES {
            return Ok(());
        }

        let oldest = self.directory.join(format!("jarvis.log.{BACKUPS}"));
        if oldest.exists() {
            fs::remove_file(oldest).map_err(|error| error.to_string())?;
        }
        for index in (1..BACKUPS).rev() {
            let source = self.directory.join(format!("jarvis.log.{index}"));
            if source.exists() {
                fs::rename(
                    source,
                    self.directory.join(format!("jarvis.log.{}", index + 1)),
                )
                .map_err(|error| error.to_string())?;
            }
        }
        if self.path.exists() {
            fs::rename(&self.path, self.directory.join("jarvis.log.1"))
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

fn redact_log_message(message: &str) -> String {
    let mut redacted = String::with_capacity(message.len());
    let mut redact_next = false;
    for token in message.split_whitespace() {
        if !redacted.is_empty() {
            redacted.push(' ');
        }
        let normalized = token.to_ascii_lowercase();
        if redact_next {
            if normalized == "bearer" {
                redacted.push_str(token);
            } else {
                redacted.push_str("[REDACTED]");
                redact_next = false;
            }
            continue;
        }
        if normalized == "bearer" || normalized == "authorization:" {
            redacted.push_str(token);
            redact_next = true;
            continue;
        }

        let sensitive_assignment = ["api_key=", "api-key=", "token=", "password=", "secret="]
            .iter()
            .find_map(|marker| normalized.find(marker).map(|index| (marker, index)));
        if let Some((marker, index)) = sensitive_assignment {
            let value_start = index + marker.len();
            redacted.push_str(&token[..value_start]);
            redacted.push_str("[REDACTED]");
        } else if let Some(index) = normalized.find("gsk_").or_else(|| normalized.find("sk-")) {
            redacted.push_str(&token[..index]);
            redacted.push_str("[REDACTED]");
        } else {
            redacted.push_str(token);
        }
    }
    redacted
}

fn write_application_log(
    app: &tauri::AppHandle,
    level: &str,
    context: &str,
    message: &str,
) -> Result<(), String> {
    let entry = app
        .try_state::<LogState>()
        .ok_or_else(|| "application logger is not initialized".to_string())
        .and_then(|state| {
            state
                .logger
                .lock()
                .map_err(|_| "logger state lock failed".to_string())?
                .as_ref()
                .ok_or_else(|| "application logger is not initialized".to_string())?
                .write(level, context, message)
        })?;
    if let Err(error) = app.emit("jarvis:diagnostic-log", entry) {
        let _ = writeln!(
            std::io::stderr().lock(),
            "Jarvis diagnostic event delivery failed: {error}"
        );
    }
    Ok(())
}

fn log_application(app: &tauri::AppHandle, level: &str, context: &str, message: &str) {
    if let Err(error) = write_application_log(app, level, context, message) {
        let _ = writeln!(
            std::io::stderr().lock(),
            "Jarvis diagnostic log write failed: {error}"
        );
    }
}

#[tauri::command]
fn log_frontend_event(
    app: tauri::AppHandle,
    level: String,
    context: String,
    message: String,
) -> Result<(), String> {
    let level = match level.as_str() {
        "INFO" | "WARN" | "ERROR" | "DEBUG" => level,
        _ => return Err("unsupported log level".to_string()),
    };
    write_application_log(&app, &level, &context, &message)
}

#[derive(serde::Serialize)]
struct ApplicationLogView {
    path: String,
    content: String,
}

#[tauri::command]
fn get_application_logs(state: State<'_, LogState>) -> Result<ApplicationLogView, String> {
    let logger = state
        .logger
        .lock()
        .map_err(|_| "logger state lock failed")?;
    let logger = logger
        .as_ref()
        .ok_or_else(|| "application logger is not initialized".to_string())?;
    let _guard = logger.lock.lock().map_err(|_| "log lock failed")?;
    let content = match fs::read_to_string(&logger.path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("could not read application logs: {error}")),
    };
    Ok(ApplicationLogView {
        path: logger.path.display().to_string(),
        content,
    })
}

#[tauri::command]
fn open_application_log_folder(app: tauri::AppHandle) -> Result<(), String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join("logs");
    let mut command = if cfg!(target_os = "windows") {
        let mut command = Command::new("explorer.exe");
        command.arg(&directory);
        command
    } else if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg(&directory);
        command
    } else if cfg!(target_os = "linux") {
        let mut command = Command::new("xdg-open");
        command.arg(&directory);
        command
    } else {
        return Err("Opening the log folder is not supported on this platform".to_string());
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("could not open the log folder: {error}"))?;
    log_application(&app, "INFO", "diagnostics", "User opened the log folder");
    Ok(())
}

fn parse_wake_command(text: &str) -> Option<Option<&str>> {
    let text = text.trim_start();
    let word = text.get(.."jarvis".len())?;
    if !word.eq_ignore_ascii_case("jarvis") {
        return None;
    }
    let rest = text.get("jarvis".len()..)?;
    if rest
        .chars()
        .next()
        .is_some_and(|character| character.is_alphanumeric())
    {
        return None;
    }
    let command = rest.trim_start_matches(|character: char| {
        character.is_whitespace() || matches!(character, ',' | ':' | '.')
    });
    Some((!command.is_empty()).then_some(command))
}

fn resume_voice_session(app: &tauri::AppHandle, state: &VoiceState) {
    if state.resume_after_speech.swap(false, Ordering::SeqCst) {
        await_voice_command(app, state);
    }
}

fn await_voice_command(app: &tauri::AppHandle, state: &VoiceState) {
    if voice_listener_is_running(&state.process) {
        state.awaiting_command.store(true, Ordering::SeqCst);
        if let Ok(mut status) = state.status.lock() {
            *status = "awaiting_command".to_string();
        }
        let _ = app.emit(
            "jarvis:voice-state",
            serde_json::json!({"state": "awaiting_command"}),
        );
        log_application(
            app,
            "INFO",
            "voice.recognition",
            "Voice recognition is waiting for a command",
        );
    }
}

fn handle_recognized_text(
    app: &tauri::AppHandle,
    status: &Arc<Mutex<String>>,
    speech_process: &Arc<Mutex<Option<Child>>>,
    awaiting_command: &AtomicBool,
    resume_after_speech: &AtomicBool,
    text: &str,
) {
    if let Some(command) = parse_wake_command(text) {
        resume_after_speech.store(false, Ordering::SeqCst);
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.set_focus();
        }
        if let Some(command) = command {
            log_application(
                app,
                "INFO",
                "voice.recognition",
                "Wake word and voice command received",
            );
            let _ = stop_child_process(speech_process);
            awaiting_command.store(false, Ordering::SeqCst);
            if let Ok(mut voice_status) = status.lock() {
                *voice_status = "capturing".to_string();
            }
            let _ = app.emit(
                "jarvis:voice-state",
                serde_json::json!({"state": "capturing"}),
            );
            let _ = app.emit(
                "jarvis:voice-command",
                serde_json::json!({"text": command, "recognized": text}),
            );
        } else {
            log_application(app, "INFO", "voice.recognition", "Wake word received");
            let _ = stop_child_process(speech_process);
            awaiting_command.store(true, Ordering::SeqCst);
            if let Ok(mut voice_status) = status.lock() {
                *voice_status = "awaiting_command".to_string();
            }
            let _ = app.emit("jarvis:wake-word", ());
            let _ = app.emit(
                "jarvis:voice-state",
                serde_json::json!({"state": "awaiting_command"}),
            );
        }
    } else if awaiting_command.swap(false, Ordering::SeqCst) {
        log_application(app, "INFO", "voice.recognition", "Voice command received");
        resume_after_speech.store(false, Ordering::SeqCst);
        let _ = stop_child_process(speech_process);
        if let Ok(mut voice_status) = status.lock() {
            *voice_status = "capturing".to_string();
        }
        let _ = app.emit(
            "jarvis:voice-state",
            serde_json::json!({"state": "capturing"}),
        );
        let _ = app.emit(
            "jarvis:voice-command",
            serde_json::json!({"text": text, "recognized": text}),
        );
    }
}

fn report_voice_process_exit(app: &tauri::AppHandle, status: &Arc<Mutex<String>>) {
    let stopping = status
        .lock()
        .map(|voice_status| voice_status.as_str() == "stopping")
        .unwrap_or(false);
    if !stopping {
        log_application(
            app,
            "ERROR",
            "voice.recognition",
            "Voice recognition process exited unexpectedly; inspect preceding stderr diagnostics",
        );
        if let Ok(mut voice_status) = status.lock() {
            *voice_status = "error".to_string();
        }
        let _ = app.emit("jarvis:voice-state", serde_json::json!({"state": "error"}));
    }
}

#[cfg(test)]
mod tests {
    use super::{groq_api_error_details, parse_wake_command, ApplicationLogger};
    use std::fs;
    use tipo_jarvis::config::GroqPreferences;

    #[test]
    fn detects_wake_word_and_optional_command() {
        assert_eq!(parse_wake_command("Jarvis"), Some(None));
        assert_eq!(
            parse_wake_command("JARVIS, que horas são?"),
            Some(Some("que horas são?"))
        );
        assert_eq!(parse_wake_command("Jarvises"), None);
        assert_eq!(parse_wake_command("abra Jarvis"), None);
    }

    #[test]
    fn older_settings_default_new_voice_options() {
        let settings: super::AppSettings = serde_json::from_str(
            r#"{
                "close_behavior": "tray",
                "start_minimized": false,
                "start_with_windows": false,
                "notifications_enabled": true,
                "theme": "dark"
            }"#,
        )
        .unwrap();

        assert!(!settings.voice_in_background);
        assert!(!settings.wake_word_enabled);
        assert_eq!(settings.wake_timeout_seconds, 4);
    }

    #[test]
    fn older_groq_settings_default_to_legacy_credentials() {
        let preferences: GroqPreferences =
            serde_json::from_str(r#"{"model":"llama-test"}"#).unwrap();

        assert_eq!(preferences.model, "llama-test");
        assert!(!preferences.credential_removed);
    }

    #[test]
    fn groq_authentication_errors_are_exposed_without_echoing_the_key() {
        let details = groq_api_error_details(
            r#"{"error":{"message":"Invalid API Key: gsk_sensitive_value"}}"#,
            "gsk_sensitive_value",
        );
        assert!(details.contains("Invalid API Key"));
        assert!(details.contains("[REDACTED]"));
        assert!(!details.contains("gsk_sensitive_value"));
    }

    #[test]
    fn diagnostic_logger_redacts_credentials_and_rotates_files() {
        let directory =
            std::env::temp_dir().join(format!("tipo-jarvis-log-test-{}", uuid::Uuid::new_v4()));
        let logger = ApplicationLogger::open(directory.clone()).unwrap();

        let entry = logger
            .write(
                "ERROR",
                "test",
                "api_key=example-secret Bearer token-value Authorization: Bearer header-value gsk_example",
            )
            .unwrap();
        assert!(entry.message.contains("[REDACTED]"));
        assert!(!entry.message.contains("example-secret"));
        assert!(!entry.message.contains("token-value"));
        let contents = fs::read_to_string(directory.join("jarvis.log")).unwrap();
        assert!(!contents.contains("example-secret"));
        assert!(!contents.contains("token-value"));
        assert!(!contents.contains("header-value"));
        assert!(!contents.contains("gsk_example"));
        assert!(contents.contains("[REDACTED]"));

        fs::write(directory.join("jarvis.log"), vec![b'x'; 1024 * 1024]).unwrap();
        logger.write("INFO", "test", "rotate").unwrap();
        assert!(directory.join("jarvis.log.1").is_file());
        assert!(fs::read_to_string(directory.join("jarvis.log"))
            .unwrap()
            .contains("rotate"));
        fs::remove_dir_all(directory).unwrap();
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum CloseBehavior {
    Tray,
    Taskbar,
    Exit,
}

impl Default for CloseBehavior {
    fn default() -> Self {
        Self::Tray
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[serde(default)]
struct AppSettings {
    close_behavior: CloseBehavior,
    start_minimized: bool,
    start_with_windows: bool,
    voice_in_background: bool,
    notifications_enabled: bool,
    wake_word_enabled: bool,
    #[serde(default = "default_wake_timeout_seconds")]
    wake_timeout_seconds: u8,
    theme: String,
}

fn default_wake_timeout_seconds() -> u8 {
    4
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            close_behavior: CloseBehavior::Tray,
            start_minimized: false,
            start_with_windows: false,
            voice_in_background: false,
            notifications_enabled: true,
            wake_word_enabled: false,
            wake_timeout_seconds: default_wake_timeout_seconds(),
            theme: "dark".to_string(),
        }
    }
}

struct AppSettingsState {
    settings: Arc<Mutex<AppSettings>>,
}

#[derive(serde::Serialize)]
struct GroqSettingsView {
    model: String,
    base_url: String,
    api_key_configured: bool,
}

struct VoiceState {
    status: Arc<Mutex<String>>,
    process: Arc<Mutex<Option<Child>>>,
    speech_process: Arc<Mutex<Option<Child>>>,
    awaiting_command: Arc<AtomicBool>,
    resume_after_speech: Arc<AtomicBool>,
}

#[derive(Default)]
struct PermissionWaiters {
    pending: AsyncMutex<HashMap<String, oneshot::Sender<bool>>>,
}

fn stop_child_process(process: &Arc<Mutex<Option<Child>>>) -> Result<(), String> {
    let mut process = process.lock().map_err(|_| "speech process lock failed")?;
    if let Some(mut child) = process.take() {
        match child.try_wait().map_err(|error| error.to_string())? {
            Some(_) => {}
            None => {
                child.kill().map_err(|error| error.to_string())?;
                child.wait().map_err(|error| error.to_string())?;
            }
        }
    }
    Ok(())
}

fn voice_listener_is_running(process: &Arc<Mutex<Option<Child>>>) -> bool {
    let Ok(mut process) = process.lock() else {
        return false;
    };
    match process.as_mut().map(Child::try_wait) {
        Some(Ok(None)) => true,
        Some(Ok(Some(_))) => {
            process.take();
            false
        }
        Some(Err(_)) | None => false,
    }
}

fn launch_speech(
    app: tauri::AppHandle,
    state: &VoiceState,
    mut command: Command,
) -> Result<(), String> {
    stop_child_process(&state.speech_process)?;
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("failed to start speech synthesis: {error}"))?;
    log_application(
        &app,
        "INFO",
        "voice.synthesis",
        "Speech synthesis process started",
    );
    *state
        .speech_process
        .lock()
        .map_err(|_| "speech process lock failed")? = Some(child);
    *state
        .status
        .lock()
        .map_err(|_| "voice status lock failed")? = "speaking".to_string();
    let _ = app.emit(
        "jarvis:voice-state",
        serde_json::json!({"state": "speaking"}),
    );

    let process = Arc::clone(&state.speech_process);
    let listener = Arc::clone(&state.process);
    let status = Arc::clone(&state.status);
    let awaiting_command = Arc::clone(&state.awaiting_command);
    let resume_after_speech = Arc::clone(&state.resume_after_speech);
    std::thread::spawn(move || loop {
        let finished = {
            let Ok(mut process_guard) = process.lock() else {
                return;
            };
            match process_guard.as_mut().map(Child::try_wait) {
                Some(Ok(Some(exit))) => {
                    process_guard.take();
                    log_application(
                        &app,
                        if exit.success() { "INFO" } else { "ERROR" },
                        "voice.synthesis",
                        &format!("Speech synthesis process exited with status {exit}"),
                    );
                    Some(Some(exit.success()))
                }
                Some(Err(_)) => {
                    process_guard.take();
                    log_application(
                        &app,
                        "ERROR",
                        "voice.synthesis",
                        "Could not read speech synthesis process status",
                    );
                    Some(Some(false))
                }
                Some(Ok(None)) => None,
                None => Some(None),
            }
        };
        if let Some(Some(success)) = finished {
            let listener_running = voice_listener_is_running(&listener);
            let resume = resume_after_speech.swap(false, Ordering::SeqCst);
            if listener_running && resume {
                awaiting_command.store(true, Ordering::SeqCst);
            }
            let next_state = match (listener_running, resume) {
                (false, _) if success => "paused",
                (false, _) => "error",
                (true, true) => "awaiting_command",
                (true, false) => "listening",
            };
            if !success {
                let _ = app.emit("jarvis:speech-state", serde_json::json!({"state": "error"}));
            }
            if let Ok(mut voice_status) = status.lock() {
                *voice_status = next_state.to_string();
            }
            let _ = app.emit(
                "jarvis:voice-state",
                serde_json::json!({"state": next_state}),
            );
            break;
        }
        if finished == Some(None) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    });
    Ok(())
}

fn stop_voice_processes(state: &VoiceState) {
    let _ = stop_child_process(&state.process);
    let _ = stop_child_process(&state.speech_process);
    state.awaiting_command.store(false, Ordering::SeqCst);
    state.resume_after_speech.store(false, Ordering::SeqCst);
    if let Ok(mut status) = state.status.lock() {
        *status = "paused".to_string();
    }
}
#[tauri::command]
async fn list_conversations(
    state: State<'_, StorageState>,
) -> Result<Vec<tipo_jarvis::storage::json::ConversationJson>, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let conversations = conversations::list(&storage)
        .await
        .map_err(|error| error.to_string())?;
    Ok(conversations)
}

#[tauri::command]
async fn create_conversation(
    title: Option<String>,
    state: State<'_, StorageState>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let conversation = conversations::create(&storage, title.as_deref())
        .await
        .map_err(|error| error.to_string())?;
    serde_json::to_value(conversation).map_err(|error| error.to_string())
}

#[tauri::command]
async fn get_security_state(
    state: State<'_, StorageState>,
    manager: State<'_, PermissionManager>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let mode = manager
        .mode(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let trusted_roots = manager
        .trusted_roots(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let permissions = manager
        .grants(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let pending_requests = manager
        .pending_requests(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let audit_history = manager
        .audit_history(&storage)
        .await
        .map_err(|error| error.to_string())?;
    Ok(serde_json::json!({
        "mode": mode,
        "trusted_roots": trusted_roots,
        "permissions": permissions,
        "pending_requests": pending_requests,
        "audit_history": audit_history
    }))
}

#[tauri::command]
async fn get_monitoring_state(
    state: State<'_, StorageState>,
    voice_state: State<'_, VoiceState>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let snapshot = monitor::snapshot(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let preferences = tipo_jarvis::config::load_groq_preferences(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let ai_status =
        match tipo_jarvis::config::Config::has_groq_api_key(preferences.credential_removed) {
            Ok(true) => ("configured", None),
            Ok(false) => ("not_configured", None),
            Err(error) => ("error", Some(error.to_string())),
        };
    let voice = voice_state
        .status
        .lock()
        .map_err(|_| "voice status lock failed")?
        .clone();
    let overall = if ai_status.0 == "error" || voice == "error" {
        "degraded"
    } else if ai_status.0 == "not_configured" {
        "needs_setup"
    } else {
        "online"
    };
    let mut snapshot = serde_json::to_value(snapshot).map_err(|error| error.to_string())?;
    snapshot["health"] = serde_json::json!({
        "backend": "online",
        "storage": "online",
        "ai": ai_status.0,
        "ai_error": ai_status.1,
        "voice": voice,
        "overall": overall
    });
    Ok(snapshot)
}

#[tauri::command]
async fn run_subagents(
    objective: String,
    state: State<'_, StorageState>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let preferences = tipo_jarvis::config::load_groq_preferences(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let runtime_settings = tipo_jarvis::config::load_runtime_settings(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let config =
        tipo_jarvis::config::Config::load_with_preferences(&preferences, &runtime_settings)
            .map_err(|error| error.to_string())?;
    let tasks = planner::plan(&config, &objective)
        .await
        .map_err(|error| error.to_string())?;
    let parent = monitor::start_task(
        &storage,
        None,
        "main_agent",
        "subagent_plan",
        Some(&objective),
    )
    .await
    .map_err(|error| error.to_string())?;

    let mut join_set = tokio::task::JoinSet::new();
    for task in tasks {
        let storage = storage.clone();
        let config = config.clone();
        let parent_id = parent.id.clone();
        join_set.spawn(async move {
            let subtask = monitor::start_task(
                &storage,
                Some(&parent_id),
                &task.role,
                "subagent",
                Some(&task.objective),
            )
            .await?;
            let result = executor::execute(&config, &task.role, &task.objective).await;
            match &result {
                Ok(_) => monitor::finish_task(&storage, &subtask.id, "completed", None).await?,
                Err(error) => {
                    monitor::finish_task(&storage, &subtask.id, "failed", Some(&error.to_string()))
                        .await?
                }
            }
            Ok::<serde_json::Value, anyhow::Error>(serde_json::json!({
                "role": task.role,
                "objective": task.objective,
                "result": result.as_ref().ok(),
                "error": result.err().map(|error| error.to_string())
            }))
        });
    }
    let mut results = Vec::new();
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(Ok(result)) => results.push(result),
            Ok(Err(error)) => results.push(serde_json::json!({
                "role": "unknown",
                "result": null,
                "error": error.to_string()
            })),
            Err(error) => results.push(serde_json::json!({
                "role": "unknown",
                "result": null,
                "error": error.to_string()
            })),
        }
    }
    let has_error = results.iter().any(|result| {
        result
            .get("error")
            .and_then(|error| error.as_str())
            .is_some()
    });
    monitor::finish_task(
        &storage,
        &parent.id,
        if has_error { "failed" } else { "completed" },
        None,
    )
    .await
    .map_err(|error| error.to_string())?;
    serde_json::to_value(results).map_err(|error| error.to_string())
}

#[tauri::command]
async fn list_memories(state: State<'_, StorageState>) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let entries = memory::list(&storage, 100)
        .await
        .map_err(|error| error.to_string())?;
    serde_json::to_value(entries).map_err(|error| error.to_string())
}

#[tauri::command]
async fn upsert_memory(
    category: String,
    key: Option<String>,
    content: String,
    importance: i64,
    state: State<'_, StorageState>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let entry = memory::upsert(
        &storage,
        &category,
        key.as_deref(),
        &content,
        importance,
        Some("user"),
    )
    .await
    .map_err(|error| error.to_string())?;
    serde_json::to_value(entry).map_err(|error| error.to_string())
}

#[tauri::command]
async fn remove_memory(memory_id: String, state: State<'_, StorageState>) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    memory::remove(&storage, &memory_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn cancel_running_tasks(state: State<'_, StorageState>) -> Result<u64, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let timestamp = tipo_jarvis::storage::json::local_timestamp();
    let result = sqlx::query(
        "UPDATE agent_tasks SET status='cancelled', completed_at=?1
         WHERE status='running'",
    )
    .bind(&timestamp)
    .execute(storage.pool())
    .await
    .map_err(|error| error.to_string())?;
    let tools = sqlx::query(
        "UPDATE tool_executions SET status='cancelled', completed_at=?1
         WHERE status='running'",
    )
    .bind(&timestamp)
    .execute(storage.pool())
    .await
    .map_err(|error| error.to_string())?;
    Ok(result.rows_affected().saturating_add(tools.rows_affected()))
}

#[tauri::command]
async fn set_security_mode(
    mode: SecurityMode,
    state: State<'_, StorageState>,
    manager: State<'_, PermissionManager>,
) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    manager
        .set_mode(&storage, mode)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn add_trusted_location(
    path: String,
    state: State<'_, StorageState>,
    manager: State<'_, PermissionManager>,
) -> Result<String, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    manager
        .add_trusted_root(&storage, std::path::Path::new(&path))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn remove_trusted_location(
    path: String,
    state: State<'_, StorageState>,
    manager: State<'_, PermissionManager>,
) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    manager
        .remove_trusted_root(&storage, &path)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn revoke_permission(
    permission_id: String,
    state: State<'_, StorageState>,
    manager: State<'_, PermissionManager>,
) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    manager
        .revoke(&storage, &permission_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn reset_security_permissions(
    state: State<'_, StorageState>,
    manager: State<'_, PermissionManager>,
    waiters: State<'_, PermissionWaiters>,
) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    manager
        .reset(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let pending = std::mem::take(&mut *waiters.pending.lock().await);
    for (_, sender) in pending {
        let _ = sender.send(false);
    }
    Ok(())
}

#[tauri::command]
async fn resolve_permission(
    request_id: String,
    allow: bool,
    scope: Option<PermissionScope>,
    state: State<'_, StorageState>,
    manager: State<'_, PermissionManager>,
    waiters: State<'_, PermissionWaiters>,
) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    manager
        .decide_request(&storage, &request_id, allow, scope)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(waiter) = waiters.pending.lock().await.remove(&request_id) {
        let _ = waiter.send(allow);
    }
    Ok(())
}

#[tauri::command]
async fn run_automation(
    app: tauri::AppHandle,
    tool: String,
    arguments: serde_json::Value,
    reason: String,
    task_id: Option<String>,
    conversation_id: Option<String>,
    state: State<'_, StorageState>,
    manager: State<'_, PermissionManager>,
    waiters: State<'_, PermissionWaiters>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    execute_authorized_automation(
        &app,
        &storage,
        &manager,
        &waiters,
        tool,
        arguments,
        reason,
        task_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        conversation_id,
    )
    .await
    .map_err(|error| error.to_string())
}

async fn execute_authorized_automation(
    app: &tauri::AppHandle,
    storage: &Storage,
    manager: &PermissionManager,
    waiters: &PermissionWaiters,
    tool: String,
    arguments: serde_json::Value,
    reason: String,
    task_id: String,
    conversation_id: Option<String>,
) -> anyhow::Result<serde_json::Value> {
    let started = std::time::Instant::now();
    let tool_execution = monitor::start_tool(
        storage,
        Some(&task_id),
        conversation_id.as_deref(),
        &tool,
        Some(&arguments),
    )
    .await?;
    log_application(
        app,
        "INFO",
        "tool.execution",
        &format!("Tool execution started: {tool}"),
    );
    let (operation, resource) = match python_tools::describe_operation(&tool, &arguments).await {
        Ok(descriptor) => descriptor,
        Err(error) => {
            monitor::finish_tool(
                storage,
                &tool_execution.id,
                "failed",
                None,
                Some(&error.to_string()),
            )
            .await?;
            return Err(error);
        }
    };
    let request = OperationRequest {
        agent_id: "main_agent".to_string(),
        task_id,
        conversation_id,
        operation,
        resource,
        reason,
        risk: Risk::Low,
    };

    let authorization = match manager.authorize(storage, &request).await {
        Ok(authorization) => authorization,
        Err(error) => {
            let message = error.to_string();
            monitor::finish_tool(storage, &tool_execution.id, "failed", None, Some(&message))
                .await?;
            log_application(
                app,
                "ERROR",
                "tool.permission",
                &format!("Authorization check failed for tool {tool}: {error:#}"),
            );
            return Err(error);
        }
    };
    let authorization = match authorization {
        Authorization::Granted { .. } => authorization,
        Authorization::Denied(message) => {
            monitor::finish_tool(
                storage,
                &tool_execution.id,
                "cancelled",
                None,
                Some(&message),
            )
            .await?;
            anyhow::bail!(message);
        }
        Authorization::RequiresApproval(prompt) => {
            monitor::set_tool_status(storage, &tool_execution.id, "waiting").await?;
            log_application(
                app,
                "INFO",
                "tool.permission",
                &format!("Waiting for user approval to run tool: {tool}"),
            );
            let (sender, receiver) = oneshot::channel();
            waiters
                .pending
                .lock()
                .await
                .insert(prompt.id.clone(), sender);
            if let Err(error) = app.emit("jarvis:permission-request", &prompt) {
                waiters.pending.lock().await.remove(&prompt.id);
                manager.cancel_request(storage, &prompt.id).await?;
                monitor::finish_tool(
                    storage,
                    &tool_execution.id,
                    "cancelled",
                    None,
                    Some(&error.to_string()),
                )
                .await?;
                return Err(error.into());
            }
            match tokio::time::timeout(std::time::Duration::from_secs(300), receiver).await {
                Err(_) => {
                    waiters.pending.lock().await.remove(&prompt.id);
                    manager.cancel_request(storage, &prompt.id).await?;
                    monitor::finish_tool(
                        storage,
                        &tool_execution.id,
                        "cancelled",
                        None,
                        Some("Permission request timed out."),
                    )
                    .await?;
                    anyhow::bail!("Permission request timed out.");
                }
                Ok(Err(_)) => {
                    monitor::finish_tool(
                        storage,
                        &tool_execution.id,
                        "cancelled",
                        None,
                        Some("Permission request was cancelled."),
                    )
                    .await?;
                    anyhow::bail!("Permission request was cancelled.");
                }
                Ok(Ok(false)) => {
                    monitor::finish_tool(
                        storage,
                        &tool_execution.id,
                        "cancelled",
                        None,
                        Some("Permission was denied."),
                    )
                    .await?;
                    anyhow::bail!("Permission was denied.");
                }
                Ok(Ok(true)) => {}
            }
            match manager.authorize(storage, &request).await {
                Ok(authorization) => authorization,
                Err(error) => {
                    let message = error.to_string();
                    monitor::finish_tool(
                        storage,
                        &tool_execution.id,
                        "failed",
                        None,
                        Some(&message),
                    )
                    .await?;
                    log_application(
                        app,
                        "ERROR",
                        "tool.permission",
                        &format!("Authorization failed after user response for {tool}: {error:#}"),
                    );
                    return Err(error);
                }
            }
        }
    };
    monitor::set_tool_status(storage, &tool_execution.id, "running").await?;
    let (permission_id, capability) = match authorization {
        Authorization::Granted {
            permission_id,
            capability,
        } => (permission_id, capability),
        Authorization::Denied(message) => {
            monitor::finish_tool(
                storage,
                &tool_execution.id,
                "cancelled",
                None,
                Some(&message),
            )
            .await?;
            anyhow::bail!(message);
        }
        Authorization::RequiresApproval(_) => {
            monitor::finish_tool(
                storage,
                &tool_execution.id,
                "cancelled",
                None,
                Some("Permission was not granted."),
            )
            .await?;
            anyhow::bail!("Permission was not granted.");
        }
    };

    let script = automation_script_path(app).map_err(anyhow::Error::msg)?;
    let result = python_tools::dispatch(
        &script,
        &tool,
        arguments,
        capability,
        &manager.capability_key_hex(),
    )
    .await;
    let audit_result = result
        .as_ref()
        .map(|_| ())
        .map_err(|error| anyhow::anyhow!(error.to_string()));
    manager
        .record_result(storage, &request, permission_id.as_deref(), audit_result)
        .await?;
    match &result {
        Ok(value) => {
            monitor::finish_tool(storage, &tool_execution.id, "completed", Some(value), None)
                .await?;
            log_application(
                app,
                "INFO",
                "tool.execution",
                &format!(
                    "Tool execution completed: {tool}; duration_ms={}",
                    started.elapsed().as_millis()
                ),
            );
        }
        Err(error) => {
            monitor::finish_tool(
                storage,
                &tool_execution.id,
                "failed",
                None,
                Some(&error.to_string()),
            )
            .await?;
            log_application(
                app,
                "ERROR",
                "tool.execution",
                &format!(
                    "Tool execution failed: {tool}; duration_ms={}; error={error:#}",
                    started.elapsed().as_millis()
                ),
            );
        }
    }
    result
}

fn automation_script_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let script = if cfg!(debug_assertions) {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../automations/main.py")
    } else {
        app.path()
            .resource_dir()
            .map_err(|error| error.to_string())?
            .join("automations")
            .join("main.py")
    };
    if !script.is_file() {
        return Err(format!(
            "Python automation script not found: {}",
            script.display()
        ));
    }
    Ok(script)
}

#[tauri::command]
async fn send_message(
    conversation_id: String,
    content: String,
    from_voice: bool,
    state: State<'_, StorageState>,
    app: tauri::AppHandle,
    voice_state: State<'_, VoiceState>,
    manager: State<'_, PermissionManager>,
    waiters: State<'_, PermissionWaiters>,
) -> Result<serde_json::Value, String> {
    let started = std::time::Instant::now();
    log_application(
        &app,
        "INFO",
        "interaction.request",
        &format!(
            "User request received; source={}, characters={}",
            if from_voice { "voice" } else { "text" },
            content.chars().count()
        ),
    );
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let _ = app.emit(
        "jarvis:interaction-state",
        serde_json::json!({"state": "thinking"}),
    );
    let tool_task_id = uuid::Uuid::new_v4().to_string();
    let tool_reason = format!(
        "Solicitado pelo usuário: {}",
        content.chars().take(400).collect::<String>()
    );
    let conversation_id_for_tools = conversation_id.clone();
    let app_for_tools = app.clone();
    let storage_for_tools = storage.clone();
    let manager = manager.inner();
    let waiters = waiters.inner();
    let execute_tool: tipo_jarvis::agent::brain::ToolExecutor<'_> =
        Box::new(move |tool, arguments| {
            let app = app_for_tools.clone();
            let storage = storage_for_tools.clone();
            let task_id = tool_task_id.clone();
            let conversation_id = conversation_id_for_tools.clone();
            let reason = format!("{tool_reason} (ferramenta: {tool})");
            Box::pin(async move {
                execute_authorized_automation(
                    &app,
                    &storage,
                    manager,
                    waiters,
                    tool,
                    arguments,
                    reason,
                    task_id,
                    Some(conversation_id),
                )
                .await
            })
        });
    let diagnostic_app = app.clone();
    let diagnostic_logger: tipo_jarvis::agent::brain::DiagnosticLogger =
        Arc::new(move |level, message| {
            log_application(&diagnostic_app, level, "api.groq", message);
        });
    let turn = match interaction::respond(
        &storage,
        &conversation_id,
        &content,
        execute_tool,
        diagnostic_logger,
    )
    .await
    {
        Ok(turn) => turn,
        Err(error) => {
            log_application(
                &app,
                "ERROR",
                "interaction.request",
                &format!(
                    "Request processing failed after {} ms: {error:#}\n{error:?}",
                    started.elapsed().as_millis()
                ),
            );
            let _ = app.emit(
                "jarvis:interaction-state",
                serde_json::json!({"state": "error"}),
            );
            if from_voice {
                await_voice_command(&app, &voice_state);
            }
            return Err(error.to_string());
        }
    };
    log_application(
        &app,
        "INFO",
        "interaction.response",
        &format!(
            "Assistant response received; characters={}, duration_ms={}",
            turn.assistant_message.content.chars().count(),
            started.elapsed().as_millis()
        ),
    );
    if from_voice && voice_listener_is_running(&voice_state.process) {
        voice_state
            .resume_after_speech
            .store(true, Ordering::SeqCst);
    }
    let _ = app.emit(
        "jarvis:interaction-state",
        serde_json::json!({"state": "completed"}),
    );
    serde_json::to_value(serde_json::json!({
        "user_message": turn.user_message,
        "assistant_message": turn.assistant_message
    }))
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn list_notes(
    search: Option<String>,
    state: State<'_, StorageState>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let notes = note_manager::list(&storage, search.as_deref())
        .await
        .map_err(|error| error.to_string())?;
    serde_json::to_value(notes).map_err(|error| error.to_string())
}

#[tauri::command]
async fn create_note(
    content: String,
    category: Option<String>,
    tags: Option<Vec<String>>,
    state: State<'_, StorageState>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let note = note_manager::create(
        &storage,
        &content,
        category.as_deref(),
        &tags.unwrap_or_default(),
    )
    .await
    .map_err(|error| error.to_string())?;
    serde_json::to_value(note).map_err(|error| error.to_string())
}

#[tauri::command]
async fn update_note(
    note_id: String,
    content: String,
    state: State<'_, StorageState>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let note = note_manager::update(&storage, &note_id, &content)
        .await
        .map_err(|error| error.to_string())?;
    serde_json::to_value(note).map_err(|error| error.to_string())
}

#[tauri::command]
async fn delete_note(note_id: String, state: State<'_, StorageState>) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    note_manager::delete(&storage, &note_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn get_conversation(
    conversation_id: String,
    state: State<'_, StorageState>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let conversation = conversations::get(&storage, &conversation_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or("conversation not found")?;
    serde_json::to_value(conversation).map_err(|error| error.to_string())
}

#[tauri::command]
async fn list_skills(state: State<'_, StorageState>) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let skills = skill_manager::list(&storage)
        .await
        .map_err(|error| error.to_string())?;
    serde_json::to_value(skills).map_err(|error| error.to_string())
}

#[tauri::command]
async fn install_skill(
    name: String,
    source_url: String,
    state: State<'_, StorageState>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let skill = skill_manager::install(&storage, &name, &source_url)
        .await
        .map_err(|error| error.to_string())?;
    serde_json::to_value(skill).map_err(|error| error.to_string())
}

#[tauri::command]
async fn set_skill_enabled(
    skill_id: String,
    enabled: bool,
    state: State<'_, StorageState>,
) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    skill_manager::set_enabled(&storage, &skill_id, enabled)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn update_skill(
    skill_id: String,
    state: State<'_, StorageState>,
) -> Result<serde_json::Value, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let skill = skill_manager::update(&storage, &skill_id)
        .await
        .map_err(|error| error.to_string())?;
    serde_json::to_value(skill).map_err(|error| error.to_string())
}

#[tauri::command]
async fn remove_skill(skill_id: String, state: State<'_, StorageState>) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    skill_manager::remove(&storage, &skill_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn load_skill_content(
    skill_id: String,
    state: State<'_, StorageState>,
) -> Result<String, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    skill_manager::load(&storage, &skill_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn get_app_settings(state: State<'_, AppSettingsState>) -> Result<AppSettings, String> {
    state
        .settings
        .lock()
        .map_err(|_| "settings lock failed".to_string())
        .map(|settings| settings.clone())
}

#[tauri::command]
async fn get_groq_settings(state: State<'_, StorageState>) -> Result<GroqSettingsView, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let preferences = tipo_jarvis::config::load_groq_preferences(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let api_key_configured =
        tipo_jarvis::config::Config::has_groq_api_key(preferences.credential_removed)
            .map_err(|error| error.to_string())?;
    Ok(GroqSettingsView {
        model: preferences.model,
        base_url: preferences.base_url,
        api_key_configured,
    })
}

#[tauri::command]
async fn get_runtime_settings(
    state: State<'_, StorageState>,
) -> Result<tipo_jarvis::config::RuntimeSettings, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    tipo_jarvis::config::load_runtime_settings(&storage)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn save_runtime_settings(
    app: tauri::AppHandle,
    settings: tipo_jarvis::config::RuntimeSettings,
    state: State<'_, StorageState>,
) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    tipo_jarvis::config::save_runtime_settings(&storage, &settings)
        .await
        .map_err(|error| error.to_string())?;
    log_application(
        &app,
        "INFO",
        "settings.runtime",
        "Application identity, language, and voice model settings were updated",
    );
    Ok(())
}

#[tauri::command]
async fn save_groq_settings(
    api_key: Option<String>,
    model: String,
    base_url: String,
    state: State<'_, StorageState>,
) -> Result<(), String> {
    let model = model.trim();
    if model.is_empty() || model.len() > 128 || model.chars().any(char::is_control) {
        return Err("O nome do modelo deve ter entre 1 e 128 caracteres válidos.".to_string());
    }
    let base_url = tipo_jarvis::config::Config::validate_groq_base_url(&base_url)
        .map_err(|error| error.to_string())?;
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let mut preferences = tipo_jarvis::config::load_groq_preferences(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let previous_preferences = preferences.clone();
    let api_key = api_key.filter(|key| !key.trim().is_empty());
    if api_key.is_some() {
        preferences.credential_removed = false;
    }
    preferences.model = model.to_string();
    preferences.base_url = base_url;
    tipo_jarvis::config::save_groq_preferences(&storage, &preferences)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(api_key) = api_key {
        if let Err(error) = tipo_jarvis::config::Config::save_groq_api_key(&api_key) {
            if let Err(restore_error) =
                tipo_jarvis::config::save_groq_preferences(&storage, &previous_preferences).await
            {
                return Err(format!(
                    "{error}; additionally, could not restore previous API settings: {restore_error}"
                ));
            }
            return Err(error.to_string());
        }
    }
    Ok(())
}

#[tauri::command]
async fn remove_groq_api_key(state: State<'_, StorageState>) -> Result<(), String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let mut preferences = tipo_jarvis::config::load_groq_preferences(&storage)
        .await
        .map_err(|error| error.to_string())?;
    let previous = preferences.credential_removed;
    preferences.credential_removed = true;
    tipo_jarvis::config::save_groq_preferences(&storage, &preferences)
        .await
        .map_err(|error| error.to_string())?;
    if let Err(error) = tipo_jarvis::config::Config::remove_groq_api_key() {
        preferences.credential_removed = previous;
        if let Err(restore_error) =
            tipo_jarvis::config::save_groq_preferences(&storage, &preferences).await
        {
            return Err(format!(
                "{error}; additionally, could not restore API settings: {restore_error}"
            ));
        }
        return Err(error.to_string());
    }
    Ok(())
}

async fn request_groq_models(config: &tipo_jarvis::config::Config) -> Result<Vec<String>, String> {
    let endpoint = format!("{}/models", config.groq_base_url().trim_end_matches('/'));
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| format!("Não foi possível iniciar a solicitação de modelos: {error}"))?;
    let response = client
        .get(endpoint)
        .bearer_auth(config.groq_api_key())
        .send()
        .await
        .map_err(|error| format!("Falha de comunicação com a API da Groq: {error}"))?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.map_err(|error| {
            format!("Groq retornou HTTP {status}; não foi possível ler o erro: {error}")
        })?;
        let details = groq_api_error_details(&body, config.groq_api_key());
        return Err(format!("A API da Groq retornou HTTP {status}: {details}"));
    }
    #[derive(serde::Deserialize)]
    struct ModelList {
        data: Vec<ModelEntry>,
    }
    #[derive(serde::Deserialize)]
    struct ModelEntry {
        id: String,
    }
    let models = response.json::<ModelList>().await.map_err(|error| {
        format!("A API respondeu, mas a lista de modelos não pôde ser validada: {error}")
    })?;
    let mut model_ids = models
        .data
        .into_iter()
        .map(|entry| entry.id)
        .collect::<Vec<_>>();
    model_ids.sort_unstable();
    model_ids.dedup();
    Ok(model_ids)
}

fn groq_api_error_details(body: &str, api_key: &str) -> String {
    let details = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .pointer("/error/message")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.to_string());
    details
        .chars()
        .take(1000)
        .collect::<String>()
        .replace(api_key, "[REDACTED]")
}

async fn configured_groq_client(storage: &Storage) -> Result<tipo_jarvis::config::Config, String> {
    let preferences = tipo_jarvis::config::load_groq_preferences(storage)
        .await
        .map_err(|error| error.to_string())?;
    let runtime_settings = tipo_jarvis::config::load_runtime_settings(storage)
        .await
        .map_err(|error| error.to_string())?;
    tipo_jarvis::config::Config::load_with_preferences(&preferences, &runtime_settings)
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn get_groq_models(state: State<'_, StorageState>) -> Result<Vec<String>, String> {
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let config = configured_groq_client(&storage).await?;
    request_groq_models(&config).await
}

#[tauri::command]
async fn test_groq_connection(
    app: tauri::AppHandle,
    state: State<'_, StorageState>,
) -> Result<String, String> {
    let started = std::time::Instant::now();
    log_application(&app, "INFO", "api.groq.test", "Testing Groq API connection");
    let storage = state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let result: Result<String, String> = async {
        let config = configured_groq_client(&storage).await?;
        let models = request_groq_models(&config).await?;
        if !models.iter().any(|model| model == config.groq_model()) {
            return Err(format!(
                "A chave é válida, mas o modelo “{}” não está disponível na conta.",
                config.groq_model()
            ));
        }
        Ok(format!(
            "Conexão validada. O modelo {} está disponível.",
            config.groq_model()
        ))
    }
    .await;
    match result {
        Ok(message) => {
            log_application(
                &app,
                "INFO",
                "api.groq.test",
                &format!(
                    "Groq connection test succeeded in {} ms",
                    started.elapsed().as_millis()
                ),
            );
            Ok(message)
        }
        Err(error) => {
            log_application(
                &app,
                "ERROR",
                "api.groq.test",
                &format!(
                    "Groq connection test failed in {} ms: {error}",
                    started.elapsed().as_millis()
                ),
            );
            Err(error)
        }
    }
}

#[tauri::command]
async fn save_app_settings(
    app: tauri::AppHandle,
    settings: AppSettings,
    state: State<'_, AppSettingsState>,
    storage_state: State<'_, StorageState>,
    voice_state: State<'_, VoiceState>,
) -> Result<(), String> {
    if !(2..=15).contains(&settings.wake_timeout_seconds) {
        return Err("Wake-word timeout must be between 2 and 15 seconds".to_string());
    }
    let storage = storage_state
        .storage
        .lock()
        .map_err(|_| "storage lock failed")?
        .clone()
        .ok_or("storage is not initialized")?;
    let timestamp = tipo_jarvis::storage::json::local_timestamp();
    let value = serde_json::to_string(&settings).map_err(|error| error.to_string())?;
    sqlx::query(
        "INSERT INTO settings (key, value, updated_at) VALUES ('app_behavior', ?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(value)
    .bind(timestamp)
    .execute(storage.pool())
    .await
    .map_err(|error| error.to_string())?;
    *state.settings.lock().map_err(|_| "settings lock failed")? = settings.clone();
    if !settings.wake_word_enabled {
        stop_voice_listener(app.clone(), voice_state).map_err(|error| error.to_string())?;
    } else if settings.voice_in_background {
        start_voice_listener(app.clone(), voice_state, state, storage_state)
            .await
            .map_err(|error| error.to_string())?;
    }
    if cfg!(target_os = "windows") {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let exe = exe.to_string_lossy().replace('\'', "''");
        let command = if settings.start_with_windows {
            format!(
                "$reg='HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'; New-ItemProperty -Path $reg -Name 'TipoJarvis' -PropertyType String -Value '{}' -Force | Out-Null",
                exe
            )
        } else {
            "$reg='HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'; Remove-ItemProperty -Path $reg -Name 'TipoJarvis' -ErrorAction SilentlyContinue".to_string()
        };
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &command])
            .status()
            .map_err(|error| error.to_string())?;
        if !status.success() {
            return Err("failed to update Windows startup registration".to_string());
        }
    } else if cfg!(target_os = "linux") {
        let autostart = dirs::home_dir()
            .ok_or_else(|| "could not locate home directory".to_string())?
            .join(".config")
            .join("autostart");
        if settings.start_with_windows {
            std::fs::create_dir_all(&autostart).map_err(|error| error.to_string())?;
            let exe = std::env::current_exe().map_err(|error| error.to_string())?;
            let desktop = format!(
                "[Desktop Entry]\nType=Application\nName=Tipo Jarvis\nComment=Assistente pessoal Tipo Jarvis\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\nTerminal=false\n",
                exe.display()
            );
            std::fs::write(autostart.join("tipo-jarvis.desktop"), desktop)
                .map_err(|error| error.to_string())?;
        } else {
            let _ = std::fs::remove_file(autostart.join("tipo-jarvis.desktop"));
        }
    }
    Ok(())
}

#[tauri::command]
async fn start_voice_listener(
    app: tauri::AppHandle,
    state: State<'_, VoiceState>,
    settings: State<'_, AppSettingsState>,
    storage_state: State<'_, StorageState>,
) -> Result<(), String> {
    log_application(
        &app,
        "INFO",
        "voice.recognition",
        "Starting voice recognition",
    );
    let wake_word_enabled = settings
        .settings
        .lock()
        .map_err(|_| "settings lock failed")?
        .wake_word_enabled;
    if !wake_word_enabled {
        return Err("Enable wake-word recognition in settings before listening".to_string());
    }
    let runtime_settings = if cfg!(target_os = "linux") {
        let storage = storage_state
            .storage
            .lock()
            .map_err(|_| "storage lock failed")?
            .clone()
            .ok_or("storage is not initialized")?;
        Some(
            tipo_jarvis::config::load_runtime_settings(&storage)
                .await
                .map_err(|error| error.to_string())?,
        )
    } else {
        None
    };
    let mut process = state
        .process
        .lock()
        .map_err(|_| "voice process lock failed")?;
    if let Some(mut child) = process.take() {
        match child.try_wait() {
            Ok(None) => {
                *process = Some(child);
                return Ok(());
            }
            Ok(Some(_)) => {}
            Err(error) => {
                *process = Some(child);
                return Err(format!("failed to check voice engine: {error}"));
            }
        }
    }

    if cfg!(target_os = "linux") {
        let runtime_settings = runtime_settings.ok_or("runtime settings are unavailable")?;
        let script = if cfg!(debug_assertions) {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../automations/voice.py")
        } else {
            app.path()
                .resource_dir()
                .map_err(|error| error.to_string())?
                .join("automations")
                .join("voice.py")
        };
        if !script.is_file() {
            return Err(format!(
                "Linux voice script was not found: {}",
                script.display()
            ));
        }
        let mut command = Command::new("python3");
        command
            .arg(script)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if !runtime_settings.vosk_model_path.trim().is_empty() {
            command.env("VOSK_MODEL_PATH", runtime_settings.vosk_model_path);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("failed to start Linux voice engine: {error}"))?;
        if let Some(stdout) = child.stdout.take() {
            let app_handle = app.clone();
            let status = state.status.clone();
            let awaiting_command = Arc::clone(&state.awaiting_command);
            let resume_after_speech = Arc::clone(&state.resume_after_speech);
            let speech_process = Arc::clone(&state.speech_process);
            if let Some(stderr) = child.stderr.take() {
                let app_handle = app.clone();
                std::thread::spawn(move || {
                    for line in BufReader::new(stderr).lines() {
                        match line {
                            Ok(line) if !line.trim().is_empty() => log_application(
                                &app_handle,
                                "ERROR",
                                "voice.recognition",
                                &line.chars().take(1000).collect::<String>(),
                            ),
                            Ok(_) => {}
                            Err(error) => {
                                log_application(
                                    &app_handle,
                                    "ERROR",
                                    "voice.recognition",
                                    &format!("Could not read voice engine stderr: {error}"),
                                );
                                break;
                            }
                        }
                    }
                });
            }
            std::thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines() {
                    let line = match line {
                        Ok(line) => line,
                        Err(error) => {
                            log_application(
                                &app_handle,
                                "ERROR",
                                "voice.recognition",
                                &format!("Could not read voice engine stdout: {error}"),
                            );
                            break;
                        }
                    };
                    let text = line.trim();
                    if text.is_empty() {
                        continue;
                    }
                    handle_recognized_text(
                        &app_handle,
                        &status,
                        &speech_process,
                        &awaiting_command,
                        &resume_after_speech,
                        text,
                    );
                }
                report_voice_process_exit(&app_handle, &status);
            });
        }
        *state
            .status
            .lock()
            .map_err(|_| "voice status lock failed")? = "listening".to_string();
        *process = Some(child);
        log_application(
            &app,
            "INFO",
            "voice.recognition",
            "Voice recognition started and is listening",
        );
        let _ = app.emit(
            "jarvis:voice-state",
            serde_json::json!({"state": "listening"}),
        );
        return Ok(());
    }

    if !cfg!(target_os = "windows") {
        return Err("Voice recognition is not supported on this operating system".to_string());
    }

    let script = r#"
Add-Type -AssemblyName System.Speech
$recognizer = New-Object System.Speech.Recognition.SpeechRecognitionEngine
$grammar = New-Object System.Speech.Recognition.DictationGrammar
$recognizer.LoadGrammar($grammar)
$recognizer.SetInputToDefaultAudioDevice()
Register-ObjectEvent -InputObject $recognizer -EventName SpeechRecognized -Action {
    [Console]::Out.WriteLine($EventArgs.Result.Text)
}
Register-ObjectEvent -InputObject ([Microsoft.Win32.SystemEvents]) -EventName SessionSwitch -Action {
    [Console]::Out.WriteLine("SESSION_SWITCH:$($Event.SourceEventArgs.Reason)")
}
Register-ObjectEvent -InputObject ([Microsoft.Win32.SystemEvents]) -EventName PowerModeChanged -Action {
    [Console]::Out.WriteLine("POWER_MODE:$($Event.SourceEventArgs.Mode)")
}
$recognizer.RecognizeAsync([System.Speech.Recognition.RecognizeMode]::Multiple)
while ($true) { Start-Sleep -Milliseconds 250 }
"#;
    let script_utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let encoded = STANDARD.encode(script_utf16);

    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-EncodedCommand", &encoded])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("failed to start Windows Speech Recognition: {error}"))?;

    if let Some(stdout) = child.stdout.take() {
        let app_handle = app.clone();
        let status = state.status.clone();
        let awaiting_command = Arc::clone(&state.awaiting_command);
        let resume_after_speech = Arc::clone(&state.resume_after_speech);
        let speech_process = Arc::clone(&state.speech_process);
        if let Some(stderr) = child.stderr.take() {
            let app_handle = app.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines() {
                    match line {
                        Ok(line) if !line.trim().is_empty() => log_application(
                            &app_handle,
                            "ERROR",
                            "voice.recognition",
                            &line.chars().take(1000).collect::<String>(),
                        ),
                        Ok(_) => {}
                        Err(error) => {
                            log_application(
                                &app_handle,
                                "ERROR",
                                "voice.recognition",
                                &format!("Could not read Windows voice engine stderr: {error}"),
                            );
                            break;
                        }
                    }
                }
            });
        }
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let line = match line {
                    Ok(line) => line,
                    Err(error) => {
                        log_application(
                            &app_handle,
                            "ERROR",
                            "voice.recognition",
                            &format!("Could not read Windows voice engine stdout: {error}"),
                        );
                        break;
                    }
                };
                let text = line.trim();
                if text.is_empty() {
                    continue;
                }
                if text.starts_with("SESSION_SWITCH:") {
                    let _ = app_handle.emit(
                        "jarvis:session-event",
                        serde_json::json!({"type": "session_switch", "detail": text}),
                    );
                    continue;
                }
                if text.starts_with("POWER_MODE:") {
                    let _ = app_handle.emit(
                        "jarvis:session-event",
                        serde_json::json!({"type": "power_mode", "detail": text}),
                    );
                    continue;
                }
                handle_recognized_text(
                    &app_handle,
                    &status,
                    &speech_process,
                    &awaiting_command,
                    &resume_after_speech,
                    text,
                );
            }
            report_voice_process_exit(&app_handle, &status);
        });
    }

    *state
        .status
        .lock()
        .map_err(|_| "voice status lock failed")? = "listening".to_string();
    *process = Some(child);
    log_application(
        &app,
        "INFO",
        "voice.recognition",
        "Voice recognition started and is listening",
    );
    let _ = app.emit(
        "jarvis:voice-state",
        serde_json::json!({"state": "listening"}),
    );
    Ok(())
}

#[tauri::command]
fn stop_voice_listener(app: tauri::AppHandle, state: State<'_, VoiceState>) -> Result<(), String> {
    log_application(
        &app,
        "INFO",
        "voice.recognition",
        "Stopping voice recognition",
    );
    let mut process = state
        .process
        .lock()
        .map_err(|_| "voice process lock failed")?;
    *state
        .status
        .lock()
        .map_err(|_| "voice status lock failed")? = "stopping".to_string();
    if let Some(mut child) = process.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    stop_child_process(&state.speech_process)?;
    state.awaiting_command.store(false, Ordering::SeqCst);
    *state
        .status
        .lock()
        .map_err(|_| "voice status lock failed")? = "paused".to_string();
    log_application(
        &app,
        "INFO",
        "voice.recognition",
        "Voice recognition stopped",
    );
    let _ = app.emit("jarvis:voice-state", serde_json::json!({"state": "paused"}));
    Ok(())
}

#[tauri::command]
fn resume_voice_listener(
    app: tauri::AppHandle,
    state: State<'_, VoiceState>,
) -> Result<(), String> {
    await_voice_command(&app, &state);
    Ok(())
}

#[tauri::command]
fn get_assistant_state(state: State<'_, VoiceState>) -> Result<serde_json::Value, String> {
    let status = state
        .status
        .lock()
        .map_err(|_| "voice status lock failed")?
        .clone();
    Ok(serde_json::json!({"voice": status}))
}

#[tauri::command]
fn list_audio_devices() -> Result<Vec<String>, String> {
    if cfg!(target_os = "linux") {
        let output = Command::new("sh")
            .arg("-c")
            .arg(
                "if command -v wpctl >/dev/null; then wpctl status -n 2>/dev/null | sed -n '/Sources:/,/Filters:/p'; elif command -v pactl >/dev/null; then pactl list short sources; elif command -v arecord >/dev/null; then arecord -l; else exit 3; fi",
            )
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(
                "No supported Linux audio device manager was found (PipeWire, PulseAudio or ALSA)"
                    .to_string(),
            );
        }
        let devices = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        return Ok(devices);
    }
    if !cfg!(target_os = "windows") {
        return Err("Audio device enumeration is only available on Windows".to_string());
    }
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_SoundDevice | Select-Object -ExpandProperty Name",
        ])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err("failed to enumerate Windows audio devices".to_string());
    }
    let devices = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    Ok(devices)
}

#[tauri::command]
fn speak_text(
    text: String,
    state: State<'_, VoiceState>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if state.awaiting_command.swap(false, Ordering::SeqCst) {
        state.resume_after_speech.store(true, Ordering::SeqCst);
    }
    let result = if cfg!(target_os = "linux") {
        let command = if Command::new("sh")
            .arg("-c")
            .arg("command -v spd-say")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
        {
            let mut command = Command::new("spd-say");
            command.arg(text);
            command
        } else if Command::new("sh")
            .arg("-c")
            .arg("command -v espeak-ng")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
        {
            let mut command = Command::new("espeak-ng");
            command.arg(text);
            command
        } else if Command::new("which")
            .arg("espeak")
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
        {
            let mut command = Command::new("espeak");
            command.arg(text);
            command
        } else {
            resume_voice_session(&app, &state);
            return Err("no Linux text-to-speech engine found".to_string());
        };
        launch_speech(app.clone(), &state, command)
    } else if cfg!(target_os = "windows") {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let encoded = STANDARD.encode(text.as_bytes());
        let script = format!(
            "$text=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{}')); $speaker=New-Object System.Speech.Synthesis.SpeechSynthesizer; $speaker.Speak($text)",
            encoded
        );
        let mut command = Command::new("powershell.exe");
        command.args(["-NoProfile", "-STA", "-Command", &script]);
        launch_speech(app.clone(), &state, command)
    } else {
        Err("Speech synthesis is not supported on this operating system".to_string())
    };
    if result.is_err() {
        resume_voice_session(&app, &state);
    }
    result
}

#[tauri::command]
fn stop_speaking(app: tauri::AppHandle, state: State<'_, VoiceState>) -> Result<(), String> {
    stop_child_process(&state.speech_process)?;
    resume_voice_session(&app, &state);
    let next_state = if state.awaiting_command.load(Ordering::SeqCst) {
        "awaiting_command"
    } else if voice_listener_is_running(&state.process) {
        "listening"
    } else {
        "paused"
    };
    *state
        .status
        .lock()
        .map_err(|_| "voice status lock failed")? = next_state.to_string();
    let _ = app.emit(
        "jarvis:voice-state",
        serde_json::json!({"state": next_state}),
    );
    Ok(())
}

#[tauri::command]
fn notify_native(title: String, body: String) -> Result<(), String> {
    if cfg!(target_os = "linux") {
        if Command::new("sh")
            .arg("-c")
            .arg("command -v notify-send")
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
        {
            let status = Command::new("notify-send")
                .args([title, body])
                .status()
                .map_err(|error| error.to_string());
            return match status {
                Ok(status) if status.success() => Ok(()),
                Ok(_) => Err("Linux notification command failed".to_string()),
                Err(error) => Err(error),
            };
        }
        return Err("No Linux notification service is available".to_string());
    }
    if cfg!(target_os = "windows") {
        let encoded_title = base64::engine::general_purpose::STANDARD.encode(title.as_bytes());
        let encoded_body = base64::engine::general_purpose::STANDARD.encode(body.as_bytes());
        let script = format!(
        "$t=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{}')); $b=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{}')); [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType=WindowsRuntime] | Out-Null; $xml=[Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); $texts=$xml.GetElementsByTagName('text'); $texts.Item(0).AppendChild($xml.CreateTextNode($t)) | Out-Null; $texts.Item(1).AppendChild($xml.CreateTextNode($b)) | Out-Null; $toast=[Windows.UI.Notifications.ToastNotification]::new($xml); [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Tipo Jarvis').Show($toast)",
            encoded_title, encoded_body
        );
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &script])
            .status()
            .map_err(|error| error.to_string());
        return match status {
            Ok(status) if status.success() => Ok(()),
            Ok(_) => Err("Windows notification command failed".to_string()),
            Err(error) => Err(error),
        };
    }
    Err("Native notifications are not supported on this platform".to_string())
}

fn main() {
    tauri::Builder::default()
        .manage(StorageState {
            storage: Mutex::new(None),
        })
        .manage(LogState {
            logger: Mutex::new(None),
        })
        .manage(PermissionManager::default())
        .manage(PermissionWaiters::default())
        .manage(AppSettingsState {
            settings: Arc::new(Mutex::new(AppSettings::default())),
        })
        .manage(VoiceState {
            status: Arc::new(Mutex::new("paused".to_string())),
            process: Arc::new(Mutex::new(None)),
            speech_process: Arc::new(Mutex::new(None)),
            awaiting_command: Arc::new(AtomicBool::new(false)),
            resume_after_speech: Arc::new(AtomicBool::new(false)),
        })
        .setup(|app| {
            let app_data = app.path().app_data_dir()?;
            let logger = ApplicationLogger::open(app_data.join("logs")).map_err(|error| {
                anyhow::anyhow!("failed to initialize application logs: {error}")
            })?;
            *app.state::<LogState>()
                .logger
                .lock()
                .map_err(|_| anyhow::anyhow!("logger state lock failed"))? = Some(logger);
            log_application(
                app.handle(),
                "INFO",
                "startup",
                &format!(
                    "Application startup; version={}",
                    app.package_info().version
                ),
            );
            log_application(
                app.handle(),
                "INFO",
                "startup",
                "Initializing local database and application modules",
            );
            let storage = match tauri::async_runtime::block_on(Storage::open(&app_data)) {
                Ok(storage) => storage,
                Err(error) => {
                    log_application(
                        app.handle(),
                        "ERROR",
                        "startup",
                        &format!("Storage initialization failed: {error:#}"),
                    );
                    return Err(error.into());
                }
            };
            let state = app.state::<StorageState>();
            *state
                .storage
                .lock()
                .map_err(|_| anyhow::anyhow!("storage lock failed"))? = Some(storage);
            log_application(
                app.handle(),
                "INFO",
                "startup.storage",
                "Local database initialized",
            );

            let security_manager = app.state::<PermissionManager>();
            let initialized_storage = state
                .storage
                .lock()
                .map_err(|_| anyhow::anyhow!("storage lock failed"))?
                .clone()
                .ok_or_else(|| anyhow::anyhow!("storage is not initialized"))?;
            if let Err(error) = tauri::async_runtime::block_on(
                security_manager.cancel_stale_requests(&initialized_storage),
            ) {
                log_application(
                    app.handle(),
                    "ERROR",
                    "startup.security",
                    &format!("Failed to clear stale permission requests: {error:#}"),
                );
                return Err(error.into());
            }
            log_application(
                app.handle(),
                "INFO",
                "startup.security",
                "Security and permission modules initialized",
            );

            let settings_state = app.state::<AppSettingsState>();
            let settings_row = tauri::async_runtime::block_on(async {
                sqlx::query("SELECT value FROM settings WHERE key = 'app_behavior'")
                    .fetch_optional(initialized_storage.pool())
                    .await
            });
            match settings_row {
                Ok(Some(row)) => {
                    use sqlx::Row;
                    let loaded_settings = row
                        .try_get::<String, _>("value")
                        .map_err(anyhow::Error::from)
                        .and_then(|value| {
                            serde_json::from_str::<AppSettings>(&value).map_err(anyhow::Error::from)
                        });
                    match loaded_settings {
                        Ok(settings) => {
                            *settings_state
                                .settings
                                .lock()
                                .map_err(|_| anyhow::anyhow!("settings lock failed"))? = settings;
                        }
                        Err(error) => log_application(
                            app.handle(),
                            "WARN",
                            "startup.settings",
                            &format!("Could not restore saved application settings: {error}"),
                        ),
                    }
                }
                Ok(None) => {}
                Err(error) => log_application(
                    app.handle(),
                    "WARN",
                    "startup.settings",
                    &format!("Could not query saved application settings: {error}"),
                ),
            }
            let start_minimized = settings_state
                .settings
                .lock()
                .map_err(|_| anyhow::anyhow!("settings lock failed"))?
                .start_minimized;
            if start_minimized {
                if let Some(window) = app.get_webview_window("main") {
                    if let Err(error) = window.hide() {
                        log_application(
                            app.handle(),
                            "WARN",
                            "startup.window",
                            &format!("Could not hide the startup window: {error}"),
                        );
                    }
                }
            }

            let tray_menu = MenuBuilder::new(app)
                .text("open", "Abrir Tipo Jarvis")
                .text("hide", "Ocultar janela")
                .text("voice", "Ativar/desativar escuta")
                .text("settings", "Abrir configurações")
                .separator()
                .text("quit", "Encerrar completamente")
                .build()?;

            let tray = TrayIconBuilder::new()
                .menu(&tray_menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "hide" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.hide();
                        }
                    }
                    "voice" => {
                        let _ = app.emit("jarvis:tray-toggle-voice", ());
                    }
                    "settings" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                            let _ = app.emit("jarvis:open-settings", ());
                        }
                    }
                    "quit" => {
                        if let Some(voice) = app.try_state::<VoiceState>() {
                            stop_voice_processes(&voice);
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } = event
                    {
                        if let Some(window) = tray.app_handle().get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                })
                .build(app)?;
            let _ = tray;
            log_application(
                app.handle(),
                "INFO",
                "startup",
                "Application initialization completed",
            );
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let settings = window
                    .state::<AppSettingsState>()
                    .settings
                    .lock()
                    .map(|settings| settings.clone())
                    .unwrap_or_default();
                if !settings.voice_in_background
                    || matches!(&settings.close_behavior, CloseBehavior::Exit)
                {
                    if let Some(voice) = window.app_handle().try_state::<VoiceState>() {
                        stop_voice_processes(&voice);
                    }
                }
                match settings.close_behavior {
                    CloseBehavior::Tray => {
                        let _ = window.hide();
                    }
                    CloseBehavior::Taskbar => {
                        let _ = window.minimize();
                    }
                    CloseBehavior::Exit => {
                        if let Some(voice) = window.app_handle().try_state::<VoiceState>() {
                            stop_voice_processes(&voice);
                        }
                        window.app_handle().exit(0);
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler!(
            log_frontend_event,
            get_application_logs,
            open_application_log_folder,
            list_conversations,
            create_conversation,
            get_security_state,
            get_monitoring_state,
            run_subagents,
            cancel_running_tasks,
            set_security_mode,
            add_trusted_location,
            remove_trusted_location,
            revoke_permission,
            reset_security_permissions,
            resolve_permission,
            run_automation,
            send_message,
            get_conversation,
            list_notes,
            create_note,
            update_note,
            delete_note,
            list_memories,
            upsert_memory,
            remove_memory,
            list_skills,
            install_skill,
            set_skill_enabled,
            update_skill,
            remove_skill,
            load_skill_content,
            get_app_settings,
            get_groq_settings,
            get_runtime_settings,
            save_groq_settings,
            save_runtime_settings,
            remove_groq_api_key,
            test_groq_connection,
            get_groq_models,
            save_app_settings,
            start_voice_listener,
            stop_voice_listener,
            resume_voice_listener,
            get_assistant_state,
            list_audio_devices,
            speak_text,
            stop_speaking,
            notify_native
        ))
        .run(tauri::generate_context!())
        .expect("error while running Tipo Jarvis");
}
