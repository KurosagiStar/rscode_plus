//! Native GPUI Gemini chat panel inside Part::AuxiliaryBar (Secondary Side Bar).
//! Includes: dynamic Google API models, inline thinking effort, @file/@folder context injection,
//! Markdown fenced code blocks with Copy, conversation persistence, pin/delete/rename,
//! slash commands, inline !shell execution, and native GPUI file/folder pickers.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

fn hidden_cmd(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

use gpui::prelude::*;
use gpui::{ClipboardItem, Context, FocusHandle, FontWeight, KeyDownEvent, MouseButton, Window, div, img, px, rgba, svg};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Workbench;
use crate::commands::Outcome;

const GEMINI_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/gemini.png");
const CLAUDE_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/claude.svg");

const MODES: [(&str, &str); 3] = [
    ("Request Review", "Run commands in sandbox; ask before sensitive operations."),
    ("Auto", "Automatically decide if commands run."),
    ("Turbo", "Run all commands without restrictions."),
];

const TIERS: [&str; 4] = ["Low", "Medium", "High", "Extra High"];

const SLASH_COMMANDS: [(&str, &str); 14] = [
    ("/plan", "Explora el repo y escribe un plan revisable antes de editar"),
    ("/goal", "Trabaja de forma autónoma hasta terminar la tarea"),
    ("/grill-me", "Entrevista rápida para alinear decisiones de diseño"),
    ("/boost", "Análisis profundo con múltiples perspectivas"),
    ("/schedule", "Programa una tarea o recordatorio"),
    ("/swarm", "Coordina múltiples agentes en paralelo"),
    ("/teamwork", "Equipo autónomo para proyectos grandes"),
    ("/btw", "Consulta rápida en segundo plano"),
    ("/help", "Muestra comandos, prefijos y atajos"),
    ("/plugin", "Abre el gestor de extensiones/plugins"),
    ("/plugins", "Alias de /plugin"),
    ("/rename ", "Renombra la conversación actual"),
    ("/resume", "Abre el historial de conversaciones"),
    ("/keybindings", "Abre el editor de atajos de teclado"),
];

#[derive(Clone)]
pub(super) struct ModelEntry {
    pub id: String,
    pub name: String,
    pub brand: &'static str,
    pub provider: &'static str,
    pub enabled: bool,
    pub is_new: bool,
}

fn fallback_models() -> Vec<ModelEntry> {
    Vec::new()
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct ChatMessage {
    pub is_user: bool,
    pub text: String,
    pub worked_label: Option<String>,
    pub thought: Option<String>,
    pub thought_open: bool,
    pub timestamp: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Conversation {
    pub title: String,
    pub folder: String,
    pub pinned: bool,
    pub updated: String,
    pub messages: Vec<ChatMessage>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct ProviderConfig {
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub base_url: String,
}

fn providers_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".rscode").join("providers.json"))
}

fn load_provider_configs() -> HashMap<String, ProviderConfig> {
    if let Some(path) = providers_path()
        && let Ok(raw) = std::fs::read_to_string(path)
        && let Ok(map) = serde_json::from_str::<HashMap<String, ProviderConfig>>(&raw)
    {
        return map;
    }
    HashMap::new()
}

fn save_provider_configs(map: &HashMap<String, ProviderConfig>) {
    if let Some(path) = providers_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(map) {
            let _ = std::fs::write(path, json);
        }
    }
}

fn resolve_key(id: &str, env_key: &str, configs: &HashMap<String, ProviderConfig>) -> String {
    if let Some(cfg) = configs.get(id) {
        let k = cfg.api_key.trim();
        if !k.is_empty() {
            return k.to_string();
        }
    }
    std::env::var(env_key).unwrap_or_default().trim().to_string()
}

fn resolve_url(id: &str, default_url: &str, configs: &HashMap<String, ProviderConfig>) -> String {
    if let Some(cfg) = configs.get(id) {
        let u = cfg.base_url.trim().trim_end_matches('/');
        if !u.is_empty() {
            return u.to_string();
        }
    }
    default_url.to_string()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct AiPrefs {
    #[serde(default)]
    provider: String,
    #[serde(default)]
    model_id: String,
    #[serde(default)]
    tier_index: usize,
}

fn prefs_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".rscode").join("ai_prefs.json"))
}

fn load_ai_prefs() -> AiPrefs {
    if let Some(path) = prefs_path()
        && let Ok(raw) = std::fs::read_to_string(path)
        && let Ok(prefs) = serde_json::from_str::<AiPrefs>(&raw)
    {
        return prefs;
    }
    AiPrefs { provider: String::new(), model_id: String::new(), tier_index: 1 }
}

fn save_ai_prefs(prefs: &AiPrefs) {
    if let Some(path) = prefs_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(prefs) {
            let _ = std::fs::write(path, json);
        }
    }
}

pub(super) struct GeminiChatState {
    pub visible: bool,
    pub models: Vec<ModelEntry>,
    pub models_status: String,
    pub model_index: usize,
    pub mode_index: usize,
    pub model_menu_open: bool,
    pub mode_menu_open: bool,
    pub context_menu_open: bool,
    pub sidebar_open: bool,
    pub search_open: bool,
    pub account_open: bool,
    pub selected_provider: Option<&'static str>,
    pub provider_configs: HashMap<String, ProviderConfig>,
    pub provider_status: HashMap<String, bool>,
    pub auto_loaded: bool,
    pub saved_model_id: String,
    pub saved_tier: usize,
    pub editing_provider: Option<&'static str>,
    pub provider_field_focus: u8,
    pub provider_key_input: String,
    pub provider_url_input: String,
    pub search_query: String,
    pub hovered_model: Option<usize>,
    pub hovered_file_path: Option<String>,
    pub model_tiers: Vec<usize>,
    pub conversations: Vec<Conversation>,
    pub active_conv: usize,
    pub draft: String,
    pub attachments: Vec<PathBuf>,
    pub sending: bool,
    pub focus: Option<FocusHandle>,
}

fn storage_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".rscode").join("gemini_chats.json"))
}

fn load_conversations() -> Vec<Conversation> {
    if let Some(path) = storage_path()
        && let Ok(raw) = std::fs::read_to_string(path)
        && let Ok(list) = serde_json::from_str::<Vec<Conversation>>(&raw)
        && !list.is_empty()
    {
        return list;
    }
    vec![Conversation { title: "New conversation".into(), folder: String::new(), pinned: false, updated: "now".into(), messages: Vec::new() }]
}

fn save_conversations(list: &[Conversation]) {
    if let Some(path) = storage_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(list) {
            let _ = std::fs::write(path, json);
        }
    }
}

impl Default for GeminiChatState {
    fn default() -> Self {
        let models = fallback_models();
        let tiers = Vec::new();
        let prefs = load_ai_prefs();
        let selected_provider = ["gemini", "anthropic", "openai", "deepseek", "openrouter", "groq", "xai", "ollama"]
            .iter()
            .copied()
            .find(|id| *id == prefs.provider.as_str());
        Self {
            visible: true,
            models,
            models_status: "Elige un proveedor en Account para cargar modelos".into(),
            model_index: 0,
            mode_index: 2,
            model_menu_open: false,
            mode_menu_open: false,
            context_menu_open: false,
            sidebar_open: false,
            search_open: false,
            account_open: false,
            selected_provider,
            provider_configs: load_provider_configs(),
            provider_status: HashMap::new(),
            auto_loaded: false,
            saved_model_id: prefs.model_id,
            saved_tier: if prefs.tier_index < TIERS.len() { prefs.tier_index } else { 1 },
            editing_provider: None,
            provider_field_focus: 0,
            provider_key_input: String::new(),
            provider_url_input: String::new(),
            search_query: String::new(),
            hovered_model: None,
            hovered_file_path: None,
            model_tiers: tiers,
            conversations: load_conversations(),
            active_conv: 0,
            draft: String::new(),
            attachments: Vec::new(),
            sending: false,
            focus: None,
        }
    }
}

/// Expands `@file:<path>` and `@folder:<path>` tokens into actual text context for Gemini.
fn expand_context_tokens(prompt: &str) -> String {
    let mut extras = Vec::new();
    for token in prompt.split_whitespace() {
        if let Some(p) = token.strip_prefix("@file:") {
            let p = p.trim();
            if let Ok(content) = std::fs::read_to_string(p) {
                let snippet: String = content.chars().take(16_000).collect();
                extras.push(format!("\n\n--- FILE: {p} ---\n{snippet}"));
            }
        } else if let Some(p) = token.strip_prefix("@folder:") {
            let p = p.trim();
            if let Ok(entries) = std::fs::read_dir(p) {
                let names: Vec<String> = entries.filter_map(|e| e.ok()).take(60).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
                extras.push(format!("\n\n--- FOLDER: {p} ---\n{}", names.join("\n")));
            }
        }
    }
    if extras.is_empty() { prompt.to_string() } else { format!("{prompt}{}", extras.join("")) }
}

/// Splits a message into prose and fenced code blocks (` ```lang ... ``` `).
enum MdBlock {
    Text(String),
    Code { lang: String, content: String },
}

fn parse_markdown_blocks(input: &str) -> Vec<MdBlock> {
    let mut blocks = Vec::new();
    let mut rest = input;
    while let Some(start) = rest.find("```") {
        let before = rest[..start].trim();
        if !before.is_empty() {
            blocks.push(MdBlock::Text(before.to_string()));
        }
        let after_ticks = &rest[start + 3..];
        let (lang, body_start) = match after_ticks.find('\n') {
            Some(nl) => (after_ticks[..nl].trim().to_string(), &after_ticks[nl + 1..]),
            None => (String::new(), after_ticks),
        };
        if let Some(end) = body_start.find("```") {
            let code = body_start[..end].trim_end().to_string();
            blocks.push(MdBlock::Code { lang, content: code });
            rest = &body_start[end + 3..];
        } else {
            blocks.push(MdBlock::Code { lang, content: body_start.trim_end().to_string() });
            return blocks;
        }
    }
    let tail = rest.trim();
    if !tail.is_empty() {
        blocks.push(MdBlock::Text(tail.to_string()));
    }
    blocks
}

fn fetch_openai_compat_models(
    provider: &'static str,
    brand: &'static str,
    env_key: &str,
    default_url: &str,
    require_key: bool,
    configs: &HashMap<String, ProviderConfig>,
) -> Vec<ModelEntry> {
    let key = resolve_key(provider, env_key, configs);
    if require_key && key.is_empty() {
        return Vec::new();
    }
    let base_url = resolve_url(provider, default_url, configs);
    let url = format!("{base_url}/models");
    let mut cmd = hidden_cmd("curl");
    cmd.args(["-sS", "--max-time", "8"]);
    if !key.is_empty() {
        cmd.args(["-H", &format!("Authorization: Bearer {key}")]);
    }
    cmd.arg(&url);
    let Ok(out) = cmd.output() else { return Vec::new() };
    if !out.status.success() {
        return Vec::new();
    }
    let Ok(json) = serde_json::from_slice::<Value>(&out.stdout) else { return Vec::new() };
    let mut list = Vec::new();
    if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
        for item in arr.iter().take(20) {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                let name = item.get("name").and_then(|v| v.as_str()).unwrap_or(id).to_string();
                list.push(ModelEntry { id: id.to_string(), name, brand, provider, enabled: true, is_new: false });
            }
        }
    }
    list
}

fn fetch_anthropic_models(configs: &HashMap<String, ProviderConfig>) -> Vec<ModelEntry> {
    let key = resolve_key("anthropic", "ANTHROPIC_API_KEY", configs);
    if key.is_empty() {
        return Vec::new();
    }
    let Ok(out) = hidden_cmd("curl")
        .args(["-sS", "--max-time", "8", "-H", &format!("x-api-key: {key}"), "-H", "anthropic-version: 2023-06-01", "https://api.anthropic.com/v1/models"])
        .output()
    else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_slice::<Value>(&out.stdout) else { return Vec::new() };
    let mut list = Vec::new();
    if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
        for item in arr {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                let name = item.get("display_name").and_then(|v| v.as_str()).unwrap_or(id).to_string();
                list.push(ModelEntry { id: id.to_string(), name, brand: "claude", provider: "anthropic", enabled: true, is_new: false });
            }
        }
    }
    list
}

fn fetch_gemini_models(configs: &HashMap<String, ProviderConfig>) -> Result<Vec<ModelEntry>, String> {
    let mut entries = Vec::new();
    let key = resolve_key("gemini", "GEMINI_API_KEY", configs);
    if !key.is_empty() {
        let url = format!("https://generativelanguage.googleapis.com/v1beta/models?key={key}");
        if let Ok(out) = hidden_cmd("curl").args(["-sS", "--max-time", "10", &url]).output()
            && out.status.success()
            && let Ok(json) = serde_json::from_slice::<Value>(&out.stdout)
            && let Some(arr) = json.get("models").and_then(|m| m.as_array())
        {
            for item in arr {
                let supports_gen = item
                    .get("supportedGenerationMethods")
                    .and_then(|m| m.as_array())
                    .is_some_and(|methods| methods.iter().any(|v| v.as_str() == Some("generateContent")));
                if !supports_gen {
                    continue;
                }
                let raw_name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let id = raw_name.strip_prefix("models/").unwrap_or(raw_name).to_string();
                let display = item.get("displayName").and_then(|v| v.as_str()).unwrap_or(&id).to_string();
                if !id.is_empty() {
                    entries.push(ModelEntry { id, name: display, brand: "gemini", provider: "gemini", enabled: true, is_new: false });
                }
            }
        }
    }
    entries.extend(fetch_anthropic_models(configs));
    entries.extend(fetch_openai_compat_models("openai", "openai", "OPENAI_API_KEY", "https://api.openai.com/v1", true, configs));
    entries.extend(fetch_openai_compat_models("deepseek", "deepseek", "DEEPSEEK_API_KEY", "https://api.deepseek.com/v1", true, configs));
    entries.extend(fetch_openai_compat_models("openrouter", "openrouter", "OPENROUTER_API_KEY", "https://openrouter.ai/api/v1", true, configs));
    entries.extend(fetch_openai_compat_models("groq", "groq", "GROQ_API_KEY", "https://api.groq.com/openai/v1", true, configs));
    entries.extend(fetch_openai_compat_models("xai", "xai", "XAI_API_KEY", "https://api.x.ai/v1", true, configs));
    entries.extend(fetch_openai_compat_models("ollama", "ollama", "OLLAMA_API_KEY", "http://localhost:11434/v1", false, configs));
    if entries.is_empty() {
        return Err("Configura un proveedor en Account o inicia Ollama".into());
    }
    entries.push(ModelEntry { id: "orchestrator".into(), name: "Orchestrator".into(), brand: "none", provider: "gemini", enabled: true, is_new: true });
    Ok(entries)
}

fn call_provider_generate(provider: &str, model_id: &str, prompt: &str) -> Result<String, String> {
    if provider == "gemini" {
        return call_gemini_generate(model_id, prompt);
    }
    if provider == "anthropic" {
        let key = std::env::var("ANTHROPIC_API_KEY").map_err(|_| "Define ANTHROPIC_API_KEY".to_string())?;
        let body = json!({ "model": model_id, "max_tokens": 2048, "messages": [{ "role": "user", "content": prompt }] }).to_string();
        let out = hidden_cmd("curl")
            .args(["-sS", "--max-time", "45", "-H", &format!("x-api-key: {}", key.trim()), "-H", "anthropic-version: 2023-06-01", "-H", "Content-Type: application/json", "-d", &body, "https://api.anthropic.com/v1/messages"])
            .output()
            .map_err(|e| format!("curl error: {e}"))?;
        let json: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("JSON inválido: {e}"))?;
        return json.pointer("/content/0/text").and_then(|v| v.as_str()).map(|s| s.to_string()).ok_or_else(|| json.to_string());
    }
    let (env_key, base_url, require_key) = match provider {
        "openai" => ("OPENAI_API_KEY", "https://api.openai.com/v1", true),
        "deepseek" => ("DEEPSEEK_API_KEY", "https://api.deepseek.com/v1", true),
        "openrouter" => ("OPENROUTER_API_KEY", "https://openrouter.ai/api/v1", true),
        "groq" => ("GROQ_API_KEY", "https://api.groq.com/openai/v1", true),
        "xai" => ("XAI_API_KEY", "https://api.x.ai/v1", true),
        _ => ("OLLAMA_API_KEY", "http://localhost:11434/v1", false),
    };
    let key = std::env::var(env_key).unwrap_or_default().trim().to_string();
    if require_key && key.is_empty() {
        return Err(format!("Define {env_key} para usar {provider}"));
    }
    let url = format!("{base_url}/chat/completions");
    let body = json!({ "model": model_id, "messages": [{ "role": "user", "content": prompt }] }).to_string();
    let mut cmd = hidden_cmd("curl");
    cmd.args(["-sS", "--max-time", "45", "-H", "Content-Type: application/json"]);
    if !key.is_empty() {
        cmd.args(["-H", &format!("Authorization: Bearer {key}")]);
    }
    let out = cmd.args(["-d", &body, &url]).output().map_err(|e| format!("curl error: {e}"))?;
    let json: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("JSON inválido: {e}"))?;
    json.pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| json.pointer("/error/message").and_then(|v| v.as_str()).unwrap_or("Respuesta sin texto").to_string())
}

fn call_gemini_generate(model_id: &str, prompt: &str) -> Result<String, String> {
    let key = std::env::var("GEMINI_API_KEY").map_err(|_| "Define GEMINI_API_KEY para enviar mensajes reales.".to_string())?;
    let key = key.trim();
    if key.is_empty() {
        return Err("GEMINI_API_KEY está vacía.".into());
    }
    let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{model_id}:generateContent?key={key}");
    let body = json!({ "contents": [{ "parts": [{ "text": prompt }] }] }).to_string();
    let out = hidden_cmd("curl")
        .args(["-sS", "--max-time", "45", "-H", "Content-Type: application/json", "-d", &body, &url])
        .output()
        .map_err(|e| format!("curl error: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let json: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("JSON inválido: {e}"))?;
    if let Some(err) = json.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()) {
        return Err(err.to_string());
    }
    let text = json
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Respuesta sin texto de Gemini.".to_string())?;
    Ok(text.to_string())
}

impl Workbench {
    pub(super) fn register_gemini_chat_commands(&mut self) {
        self.commands.register("workbench.action.toggleGeminiChat", |workbench, _, _, cx| {
            workbench.gemini_chat.visible = !workbench.gemini_chat.visible;
            cx.notify();
            Outcome::done()
        });
    }

    fn send_gemini_prompt(&mut self, cx: &mut Context<Self>) {
        if self.gemini_chat.sending {
            return;
        }
        let prompt = self.gemini_chat.draft.trim().to_string();
        if prompt.is_empty() && self.gemini_chat.attachments.is_empty() {
            return;
        }
        let attached = std::mem::take(&mut self.gemini_chat.attachments);
        self.gemini_chat.draft.clear();
        let conv_idx = self.gemini_chat.active_conv.min(self.gemini_chat.conversations.len().saturating_sub(1));

        // Local slash commands
        if prompt == "/help" {
            let help_text = SLASH_COMMANDS.iter().map(|(c, d)| format!("{c}: {d}")).collect::<Vec<_>>().join("\n");
            if let Some(conv) = self.gemini_chat.conversations.get_mut(conv_idx) {
                conv.messages.push(ChatMessage {
                    is_user: false,
                    text: format!("Comandos:\n{help_text}\n\nPrefijos:\n/ comandos  @file:/@folder: contexto  ! shell"),
                    worked_label: Some("/help".into()),
                    thought: None,
                    thought_open: false,
                    timestamp: Some("now".into()),
                });
            }
            save_conversations(&self.gemini_chat.conversations);
            cx.notify();
            return;
        }
        if let Some(new_name) = prompt.strip_prefix("/rename ").map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(conv) = self.gemini_chat.conversations.get_mut(conv_idx) {
                conv.title = new_name.to_string();
            }
            save_conversations(&self.gemini_chat.conversations);
            cx.notify();
            return;
        }
        if prompt == "/resume" {
            self.gemini_chat.sidebar_open = true;
            cx.notify();
            return;
        }
        if prompt == "/plugin" || prompt == "/plugins" {
            if let Some(conv) = self.gemini_chat.conversations.get_mut(conv_idx) {
                conv.messages.push(ChatMessage {
                    is_user: false,
                    text: "Usa Extensiones (Ctrl+Shift+X) para gestionar plugins.".into(),
                    worked_label: Some("/plugin".into()),
                    thought: None,
                    thought_open: false,
                    timestamp: Some("now".into()),
                });
            }
            cx.notify();
            return;
        }
        if prompt == "/keybindings" {
            if let Some(conv) = self.gemini_chat.conversations.get_mut(conv_idx) {
                conv.messages.push(ChatMessage {
                    is_user: false,
                    text: "Usa Ctrl+K Ctrl+S para abrir y reasignar atajos de teclado.".into(),
                    worked_label: Some("/keybindings".into()),
                    thought: None,
                    thought_open: false,
                    timestamp: Some("now".into()),
                });
            }
            cx.notify();
            return;
        }

        // Inline shell command: !<cmd>
        if let Some(shell_cmd) = prompt.strip_prefix('!').map(str::trim).filter(|s| !s.is_empty()) {
            let shell_cmd = shell_cmd.to_string();
            self.gemini_chat.sending = true;
            if let Some(conv) = self.gemini_chat.conversations.get_mut(conv_idx) {
                conv.messages.push(ChatMessage { is_user: true, text: prompt.clone(), worked_label: None, thought: None, thought_open: false, timestamp: None });
            }
            cx.notify();
            cx.spawn(async move |this, cx| {
                let output = cx
                    .background_executor()
                    .spawn(async move {
                        match hidden_cmd("powershell").args(["-NoProfile", "-Command", &shell_cmd]).output() {
                            Ok(out) => {
                                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                                let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
                                if !s.is_empty() { s } else if !e.is_empty() { e } else { "(sin salida)".into() }
                            }
                            Err(err) => format!("Error: {err}"),
                        }
                    })
                    .await;
                let _ = this.update(cx, |wb, cx| {
                    wb.gemini_chat.sending = false;
                    if let Some(conv) = wb.gemini_chat.conversations.get_mut(conv_idx) {
                        conv.messages.push(ChatMessage {
                            is_user: false,
                            text: format!("```text\n{output}\n```"),
                            worked_label: Some("Shell".into()),
                            thought: None,
                            thought_open: false,
                            timestamp: Some("now".into()),
                        });
                    }
                    save_conversations(&wb.gemini_chat.conversations);
                    cx.notify();
                });
            })
            .detach();
            return;
        }

        let model_idx = self.gemini_chat.model_index % self.gemini_chat.models.len().max(1);
        let model = self.gemini_chat.models[model_idx].clone();
        let model_id = if model.id == "orchestrator" { "gemini-2.5-flash".to_string() } else { model.id.clone() };
        self.gemini_chat.sending = true;
        if let Some(conv) = self.gemini_chat.conversations.get_mut(conv_idx) {
            if conv.title == "New conversation" && conv.messages.is_empty() {
                let short: String = prompt.chars().take(28).collect();
                conv.title = short;
            }
            conv.updated = "now".into();
            conv.messages.push(ChatMessage { is_user: true, text: prompt.clone(), worked_label: None, thought: None, thought_open: false, timestamp: None });
        }
        save_conversations(&self.gemini_chat.conversations);
        cx.notify();
        let provider_name = model.provider;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut full_prompt = expand_context_tokens(&prompt);
                    for p in &attached {
                        full_prompt.push_str(&format!("\n@file:{}", p.display()));
                    }
                    let expanded = expand_context_tokens(&full_prompt);
                    call_provider_generate(provider_name, &model_id, &expanded)
                })
                .await;
            let _ = this.update(cx, |wb, cx| {
                wb.gemini_chat.sending = false;
                let (text, status) = match result {
                    Ok(reply) => (reply, Some("Gemini API".into())),
                    Err(err) => (err, Some("Error".into())),
                };
                if let Some(conv) = wb.gemini_chat.conversations.get_mut(conv_idx) {
                    conv.messages.push(ChatMessage {
                        is_user: false,
                        text,
                        worked_label: Some(model.name.clone()),
                        thought: status,
                        thought_open: false,
                        timestamp: Some("just now".into()),
                    });
                }
                save_conversations(&wb.gemini_chat.conversations);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn gemini_chat_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.gemini_chat.auto_loaded {
            self.gemini_chat.auto_loaded = true;
            if !self.gemini_chat.provider_configs.is_empty() {
                let ids: [&'static str; 8] = ["gemini", "anthropic", "openai", "deepseek", "openrouter", "groq", "xai", "ollama"];
                let preferred = self.gemini_chat.selected_provider.filter(|id| self.gemini_chat.provider_configs.contains_key(*id));
                if let Some(first_id) = preferred.or_else(|| ids.iter().copied().find(|id| self.gemini_chat.provider_configs.contains_key(*id))) {
                    let cfgs = self.gemini_chat.provider_configs.clone();
                    self.gemini_chat.selected_provider = Some(first_id);
                    self.gemini_chat.models_status = format!("Consultando {first_id}…");
                    cx.spawn(async move |this, cx| {
                        let result = cx.background_executor().spawn(async move { fetch_gemini_models(&cfgs) }).await;
                        let _ = this.update(cx, |wb, cx| {
                            match result {
                                Ok(list) => {
                                    for id in ["gemini", "anthropic", "openai", "deepseek", "openrouter", "groq", "xai", "ollama"] {
                                        if wb.gemini_chat.provider_configs.contains_key(id) {
                                            let has_any = list.iter().any(|m| m.provider == id);
                                            wb.gemini_chat.provider_status.insert(id.to_string(), has_any);
                                        }
                                    }
                                    let filtered: Vec<ModelEntry> = list.into_iter().filter(|m| m.provider == first_id).collect();
                                    let count = filtered.len();
                                    let mut tiers = vec![1; count];
                                    let restored_idx = filtered.iter().position(|m| m.id == wb.gemini_chat.saved_model_id).unwrap_or(0);
                                    if let Some(slot) = tiers.get_mut(restored_idx) {
                                        *slot = wb.gemini_chat.saved_tier;
                                    }
                                    wb.gemini_chat.model_tiers = tiers;
                                    wb.gemini_chat.models = filtered;
                                    wb.gemini_chat.model_index = restored_idx;
                                    wb.gemini_chat.models_status = if count == 0 {
                                        format!("Sin modelos en {first_id} (revisa key/URL)")
                                    } else {
                                        format!("{count} modelos de {first_id}")
                                    };
                                }
                                Err(err) => {
                                    wb.gemini_chat.provider_status.insert(first_id.to_string(), false);
                                    wb.gemini_chat.models_status = err;
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
        }
        let focus = self.gemini_chat.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        let is_focused = focus.is_focused(window);
        let bg_panel = self.color("sideBar.background");
        let bg_surface = self.color("editor.background");
        let bg_input = self.color("input.background");
        let bg_hover = self.color("list.hoverBackground");
        let border = self.color("sideBar.border");
        let border_input = self.color("input.border");
        let fg_primary = self.color("foreground");
        let fg_muted = self.color("descriptionForeground");
        let btn_bg = self.color("button.background");
        let btn_fg = self.color("button.foreground");

        let has_key = std::env::var("GEMINI_API_KEY").is_ok_and(|k| !k.trim().is_empty());
        let models_len = self.gemini_chat.models.len();
        let active_idx = if models_len == 0 { 0 } else { self.gemini_chat.model_index % models_len };
        let active_model = self.gemini_chat.models.get(active_idx).cloned().unwrap_or_else(|| ModelEntry {
            id: String::new(),
            name: self.gemini_chat.selected_provider.unwrap_or("Select provider").to_string(),
            brand: "none",
            provider: "",
            enabled: false,
            is_new: false,
        });
        let active_tier_idx = *self.gemini_chat.model_tiers.get(active_idx).unwrap_or(&1);
        let model_tier = TIERS[active_tier_idx % TIERS.len()];
        let (mode_label, _) = MODES[self.gemini_chat.mode_index % MODES.len()];
        let active_conv_idx = self.gemini_chat.active_conv.min(self.gemini_chat.conversations.len().saturating_sub(1));
        let active_title = self.gemini_chat.conversations.get(active_conv_idx).map(|c| c.title.clone()).unwrap_or_else(|| "RSCode".into());
        let model_menu_open = self.gemini_chat.model_menu_open;
        let mode_menu_open = self.gemini_chat.mode_menu_open;
        let context_menu_open = self.gemini_chat.context_menu_open;
        let sidebar_open = self.gemini_chat.sidebar_open;
        let search_open = self.gemini_chat.search_open;
        let account_open = self.gemini_chat.account_open;
        let hovered_model = self.gemini_chat.hovered_model;
        let active_icon_color = if active_model.brand == "claude" { rgba(0xd97757ff) } else { rgba(0x6ea8feff) };
        let models_status = self.gemini_chat.models_status.clone();
        let sending = self.gemini_chat.sending;
        let draft_text = self.gemini_chat.draft.clone();
        let search_query = self.gemini_chat.search_query.clone();

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px_2()
            .py_1p5()
            .border_b_1()
            .border_color(border)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("gemini-toggle-sidebar")
                            .p_1()
                            .rounded(px(6.))
                            .when(sidebar_open, |el| el.bg(bg_hover))
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .on_click(cx.listener(|wb, _, _, cx| {
                                wb.gemini_chat.sidebar_open = !wb.gemini_chat.sidebar_open;
                                wb.gemini_chat.search_open = false;
                                cx.notify();
                            }))
                            .child(self.icon("layout-sidebar-left", 14., 14., fg_muted)),
                    )
                    .child(
                        div()
                            .id("gemini-search-toggle")
                            .p_1()
                            .rounded(px(6.))
                            .when(search_open, |el| el.bg(bg_hover))
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .on_click(cx.listener(|wb, _, window, cx| {
                                wb.gemini_chat.search_open = !wb.gemini_chat.search_open;
                                wb.gemini_chat.sidebar_open = false;
                                if wb.gemini_chat.search_open
                                    && let Some(fh) = wb.gemini_chat.focus.clone()
                                {
                                    window.focus(&fh, cx);
                                }
                                cx.notify();
                            }))
                            .child(self.icon("search", 14., 14., fg_muted)),
                    )
                    .child(div().pl_1().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).whitespace_nowrap().overflow_hidden().child(active_title)),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("gemini-account-btn")
                            .p_1()
                            .rounded(px(6.))
                            .when(account_open, |el| el.bg(bg_hover))
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .on_click(cx.listener(|wb, _, _, cx| {
                                wb.gemini_chat.account_open = !wb.gemini_chat.account_open;
                                cx.notify();
                            }))
                            .child(self.icon("account", 14., 14., if has_key { rgba(0x4ec970ff) } else { fg_muted })),
                    )
                    .child(
                        div()
                            .id("gemini-new-chat")
                            .p_1()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .on_click(cx.listener(|wb, _, _, cx| {
                                wb.gemini_chat.conversations.insert(
                                    0,
                                    Conversation { title: "New conversation".into(), folder: String::new(), pinned: false, updated: "now".into(), messages: Vec::new() },
                                );
                                wb.gemini_chat.active_conv = 0;
                                wb.gemini_chat.sidebar_open = false;
                                save_conversations(&wb.gemini_chat.conversations);
                                cx.notify();
                            }))
                            .child(self.icon("add", 14., 14., fg_muted)),
                    )
                    .child(
                        div()
                            .id("gemini-close-chat")
                            .p_1()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .on_click(cx.listener(|wb, _, _, cx| {
                                wb.set_part_hidden(super::layout::Part::AuxiliaryBar, true, cx);
                            }))
                            .child(self.icon("close", 14., 14., fg_muted)),
                    ),
            );

        let messages = self.gemini_chat.conversations.get(active_conv_idx).map(|c| c.messages.clone()).unwrap_or_default();
        let mut body = div().id("gemini-chat-scroll").flex_1().flex().flex_col().gap_3().px_3().py_3().overflow_y_scroll();
        if messages.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .py_12()
                    .gap_1()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(if active_model.brand != "none" { active_model.name.clone() } else { "AI Assistant".to_string() }))
                    .child(div().text_size(px(11.5)).text_color(fg_muted).child(models_status.clone())),
            );
        } else {
            for (idx, msg) in messages.iter().enumerate() {
                if msg.is_user {
                    body = body.child(
                        div().flex().justify_end().w_full().min_w_0().child(
                            div()
                                .max_w_full()
                                .min_w_0()
                                .px_3()
                                .py_2()
                                .rounded(px(10.))
                                .bg(bg_surface)
                                .border_1()
                                .border_color(border)
                                .text_size(px(12.5))
                                .text_color(fg_primary)
                                .child(msg.text.clone()),
                        ),
                    );
                } else {
                    let mut card = div().flex().flex_col().gap_2().w_full();
                    if let Some(worked) = &msg.worked_label {
                        let open = msg.thought_open;
                        let chevron = if open { "chevron-down" } else { "chevron-right" };
                        card = card.child(
                            div()
                                .id(("gemini-thought", idx))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .px_1()
                                .py_0p5()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .hover(move |s| s.bg(bg_hover))
                                .on_click(cx.listener(move |wb, _, _, cx| {
                                    if let Some(m) = wb.gemini_chat.conversations.get_mut(active_conv_idx).and_then(|c| c.messages.get_mut(idx)) {
                                        m.thought_open = !m.thought_open;
                                        cx.notify();
                                    }
                                }))
                                .child(div().flex().items_center().gap_1().text_size(px(11.5)).text_color(fg_muted).child(worked.clone()).child(self.icon(chevron, 12., 12., fg_muted)))
                                .when(open, |el| {
                                    if let Some(thought) = &msg.thought {
                                        el.child(div().pl_2().border_l_2().border_color(border).text_size(px(11.5)).text_color(fg_muted).child(thought.clone()))
                                    } else {
                                        el
                                    }
                                }),
                        );
                    }
                    for (b_idx, block) in parse_markdown_blocks(&msg.text).into_iter().enumerate() {
                        match block {
                            MdBlock::Text(t) => {
                                let fg_link = self.color("textLink.foreground");
                                let mut row = div().flex().flex_wrap().items_center().gap_1().text_size(px(12.5)).text_color(fg_primary);
                                for (w_idx, word) in t.split_whitespace().enumerate() {
                                    let clean = word.trim_matches(|c: char| matches!(c, '`' | ',' | ':' | ';' | '(' | ')' | '[' | ']' | '"'));
                                    let looks_like_file = clean.starts_with("@file:")
                                        || clean.ends_with(".rs")
                                        || clean.ends_with(".ts")
                                        || clean.ends_with(".js")
                                        || clean.ends_with(".json")
                                        || clean.ends_with(".toml")
                                        || clean.ends_with(".md")
                                        || clean.ends_with(".py");
                                    if looks_like_file {
                                        let full_path = clean.strip_prefix("@file:").unwrap_or(clean).to_string();
                                        let base = PathBuf::from(&full_path).file_name().and_then(|n| n.to_str()).unwrap_or(clean).to_string();
                                        let tip_path = full_path.clone();
                                        row = row.child(
                                            div()
                                                .id(("gemini-file-chip", idx * 1000 + b_idx * 100 + w_idx))
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .px_1()
                                                .rounded(px(4.))
                                                .text_color(fg_link)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(bg_hover))
                                                .on_hover(cx.listener(move |wb, hovered: &bool, _, cx| {
                                                    if *hovered {
                                                        wb.gemini_chat.hovered_file_path = Some(tip_path.clone());
                                                    } else if wb.gemini_chat.hovered_file_path.as_deref() == Some(tip_path.as_str()) {
                                                        wb.gemini_chat.hovered_file_path = None;
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(self.icon("file", 12., 12., fg_link))
                                                .child(base),
                                        );
                                    } else {
                                        row = row.child(word.to_string());
                                    }
                                }
                                card = card.child(row);
                            }
                            MdBlock::Code { lang, content } => {
                                let copy_text = content.clone();
                                card = card.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .rounded(px(8.))
                                        .bg(bg_surface)
                                        .border_1()
                                        .border_color(border)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .px_2p5()
                                                .py_1()
                                                .border_b_1()
                                                .border_color(border)
                                                .child(div().text_size(px(10.5)).text_color(fg_muted).child(if lang.is_empty() { "code".into() } else { lang }))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .id(("gemini-review-code", idx * 100 + b_idx))
                                                                .px_1p5()
                                                                .py_0p5()
                                                                .rounded(px(4.))
                                                                .text_size(px(10.5))
                                                                .text_color(fg_muted)
                                                                .cursor_pointer()
                                                                .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                                                                .on_click(cx.listener(move |wb, _, _, cx| {
                                                                    wb.gemini_chat.draft = "!git diff --stat".into();
                                                                    wb.send_gemini_prompt(cx);
                                                                }))
                                                                .child("Review"),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("gemini-accept-code", idx * 100 + b_idx))
                                                                .px_1p5()
                                                                .py_0p5()
                                                                .rounded(px(4.))
                                                                .text_size(px(10.5))
                                                                .text_color(rgba(0x4ec970ff))
                                                                .cursor_pointer()
                                                                .hover(move |s| s.bg(bg_hover))
                                                                .on_click(cx.listener({
                                                                    let apply_text = copy_text.clone();
                                                                    move |_, _, _, cx| {
                                                                        cx.write_to_clipboard(ClipboardItem::new_string(apply_text.clone()));
                                                                    }
                                                                }))
                                                                .child("Accept"),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("gemini-reject-code", idx * 100 + b_idx))
                                                                .px_1p5()
                                                                .py_0p5()
                                                                .rounded(px(4.))
                                                                .text_size(px(10.5))
                                                                .text_color(rgba(0xe06c75ff))
                                                                .cursor_pointer()
                                                                .hover(move |s| s.bg(bg_hover))
                                                                .on_click(cx.listener(move |wb, _, _, cx| {
                                                                    wb.gemini_chat.draft = "!git status --short".into();
                                                                    wb.send_gemini_prompt(cx);
                                                                }))
                                                                .child("Reject"),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("gemini-copy-code", idx * 100 + b_idx))
                                                                .px_1p5()
                                                                .py_0p5()
                                                                .rounded(px(4.))
                                                                .text_size(px(10.5))
                                                                .text_color(fg_muted)
                                                                .cursor_pointer()
                                                                .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                                                                .on_click(cx.listener(move |_, _, _, cx| {
                                                                    cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                                                                }))
                                                                .child("Copy"),
                                                        ),
                                                ),
                                        )
                                        .child(div().p_2p5().text_size(px(11.5)).text_color(fg_primary).child(content)),
                                );
                            }
                        }
                    }
                    if let Some(ts) = &msg.timestamp {
                        card = card.child(div().text_size(px(10.5)).text_color(fg_muted).child(ts.clone()));
                    }
                    body = body.child(card);
                }
            }
        }

        let composer_display = if draft_text.is_empty() {
            if is_focused {
                div().flex().items_center().text_size(px(12.5)).child(div().text_color(fg_primary).child("|")).child(div().text_color(fg_muted).child("Ask anything… (/ commands, @ context, ! shell)"))
            } else {
                div().text_size(px(12.5)).text_color(fg_muted).child("Ask anything… (/ commands, @ context, ! shell)")
            }
        } else {
            div().text_size(px(12.5)).text_color(fg_primary).child(format!("{draft_text}|"))
        };
        let attached_preview = self.gemini_chat.attachments.clone();
        let attachments_strip = (!attached_preview.is_empty()).then(|| {
            let mut row = div().flex().flex_wrap().items_center().gap_2().pb_1();
            for (a_idx, path) in attached_preview.into_iter().enumerate() {
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                let is_image = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif");
                let close_btn = div()
                    .id(("gemini-rm-att", a_idx))
                    .absolute()
                    .top(px(-5.))
                    .right(px(-5.))
                    .w(px(16.))
                    .h(px(16.))
                    .rounded(px(8.))
                    .bg(bg_panel)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(bg_hover))
                    .on_click(cx.listener(move |wb, _, _, cx| {
                        if a_idx < wb.gemini_chat.attachments.len() {
                            wb.gemini_chat.attachments.remove(a_idx);
                        }
                        cx.notify();
                    }))
                    .child(self.icon("close", 10., 10., fg_primary));
                if is_image {
                    row = row.child(
                        div()
                            .relative()
                            .w(px(48.))
                            .h(px(48.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(border)
                            .child(img(path).size(px(46.)).rounded(px(7.)))
                            .child(close_btn),
                    );
                } else {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
                    row = row.child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .pr_4()
                            .rounded(px(6.))
                            .bg(bg_surface)
                            .border_1()
                            .border_color(border)
                            .text_size(px(11.))
                            .text_color(fg_primary)
                            .child(self.icon("file", 12., 12., fg_muted))
                            .child(name)
                            .child(close_btn),
                    );
                }
            }
            row
        });

        let footer = div().px_3().pb_3().pt_1().on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
            if let Some(fh) = wb.gemini_chat.focus.clone() {
                window.focus(&fh, cx);
            }
            cx.stop_propagation();
            cx.notify();
        })).child(
            div()
                .p_2p5()
                .rounded(px(12.))
                .bg(bg_input)
                .border_1()
                .border_color(if is_focused { rgba(0x4d9effff) } else { border_input })
                .flex()
                .flex_col()
                .gap_2p5()
                .children(attachments_strip)
                .child(div().w_full().min_w_0().min_h(px(32.)).py_0p5().cursor_text().overflow_hidden().child(composer_display))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_1p5()
                        .w_full()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .id("gemini-add-context-btn")
                                        .flex_shrink_0()
                                        .p_1()
                                        .rounded(px(6.))
                                        .when(context_menu_open, |el| el.bg(bg_hover))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(bg_hover))
                                        .on_click(cx.listener(|wb, _, _, cx| {
                                            wb.gemini_chat.context_menu_open = !wb.gemini_chat.context_menu_open;
                                            wb.gemini_chat.model_menu_open = false;
                                            wb.gemini_chat.mode_menu_open = false;
                                            cx.notify();
                                        }))
                                        .child(self.icon("add", 14., 14., fg_muted)),
                                )
                                .child(
                                    div()
                                        .id("gemini-model-pill")
                                        .flex()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .items_center()
                                        .gap_1p5()
                                        .px_2()
                                        .py_1()
                                        .rounded(px(8.))
                                        .when(model_menu_open, |el| el.bg(bg_hover))
                                        .text_size(px(11.5))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(bg_hover))
                                        .on_click(cx.listener(|wb, _, _, cx| {
                                            wb.gemini_chat.model_menu_open = !wb.gemini_chat.model_menu_open;
                                            wb.gemini_chat.mode_menu_open = false;
                                            wb.gemini_chat.context_menu_open = false;
                                            wb.gemini_chat.hovered_model = None;
                                            cx.notify();
                                        }))
                                        .child(match active_model.brand {
                                            "gemini" => img(PathBuf::from(GEMINI_ICON_PATH)).size(px(14.)).flex_shrink_0().into_any_element(),
                                            "claude" => svg().external_path(CLAUDE_ICON_PATH).size(px(14.)).flex_shrink_0().text_color(active_icon_color).into_any_element(),
                                            "openai" => self.icon("sparkle", 14., 14., rgba(0x10a37fff)).into_any_element(),
                                            "deepseek" => self.icon("hubot", 14., 14., rgba(0x4d6bfeff)).into_any_element(),
                                            "openrouter" => self.icon("globe", 14., 14., rgba(0x9b72cbff)).into_any_element(),
                                            "groq" => self.icon("zap", 14., 14., rgba(0xf55036ff)).into_any_element(),
                                            "xai" => self.icon("flame", 14., 14., fg_primary).into_any_element(),
                                            "ollama" => self.icon("server", 14., 14., fg_muted).into_any_element(),
                                            _ => self.icon("account", 14., 14., fg_muted).into_any_element(),
                                        })
                                        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_color(fg_primary).child(active_model.name.clone()))
                                        .when(active_model.brand != "none", |el| el.child(div().flex_shrink_0().text_color(fg_muted).child(model_tier)))
                                        .child(self.icon("chevron-down", 12., 12., fg_muted)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .id("gemini-mode-pill")
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_2()
                                        .py_1()
                                        .rounded(px(8.))
                                        .when(mode_menu_open, |el| el.bg(bg_hover))
                                        .text_size(px(11.5))
                                        .text_color(fg_muted)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                                        .on_click(cx.listener(|wb, _, _, cx| {
                                            wb.gemini_chat.mode_menu_open = !wb.gemini_chat.mode_menu_open;
                                            wb.gemini_chat.model_menu_open = false;
                                            cx.notify();
                                        }))
                                        .child(mode_label)
                                        .child(self.icon("chevron-down", 12., 12., fg_muted)),
                                )
                                .child(
                                    div()
                                        .id("gemini-send-btn")
                                        .w(px(28.))
                                        .h(px(28.))
                                        .rounded(px(14.))
                                        .bg(btn_bg)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .when(sending, |el| el.opacity(0.5))
                                        .when(!sending, |el| el.cursor_pointer().hover(|s| s.opacity(0.88)).on_click(cx.listener(|wb, _, _, cx| wb.send_gemini_prompt(cx))))
                                        .child(if sending { self.icon("loading", 14., 14., btn_fg) } else { self.icon("arrow-up", 14., 14., btn_fg) }),
                                ),
                        ),
                ),
        );

        let conv_sidebar = sidebar_open.then(|| {
            let sb = div()
                .id("gemini-conv-sidebar")
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(250.))
                .bg(bg_panel)
                .border_r_1()
                .border_color(border)
                .flex()
                .flex_col()
                .p_2()
                .gap_2()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id("gemini-sb-close")
                        .p_1()
                        .w(px(26.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover))
                        .on_click(cx.listener(|wb, _, _, cx| {
                            wb.gemini_chat.sidebar_open = false;
                            cx.notify();
                        }))
                        .child(self.icon("close", 14., 14., fg_muted)),
                )
                .child(
                    div()
                        .id("gemini-sb-new")
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2p5()
                        .py_1p5()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(border)
                        .bg(bg_surface)
                        .text_size(px(12.))
                        .text_color(fg_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover))
                        .on_click(cx.listener(|wb, _, _, cx| {
                            wb.gemini_chat.conversations.insert(
                                0,
                                Conversation { title: "New conversation".into(), folder: String::new(), pinned: false, updated: "now".into(), messages: Vec::new() },
                            );
                            wb.gemini_chat.active_conv = 0;
                            wb.gemini_chat.sidebar_open = false;
                            save_conversations(&wb.gemini_chat.conversations);
                            cx.notify();
                        }))
                        .child(self.icon("add", 13., 13., fg_muted))
                        .child("New Conversation"),
                );

            let mut list = div().id("gemini-sb-list").flex_1().flex().flex_col().gap_1().overflow_y_scroll();
            for section_pinned in [true, false] {
                let any = self.gemini_chat.conversations.iter().any(|c| c.pinned == section_pinned);
                if !any {
                    continue;
                }
                list = list.child(
                    div()
                        .px_2()
                        .pt_2()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg_muted)
                        .child(if section_pinned { "Pinned" } else { "Conversations" }),
                );
                for (i, c) in self.gemini_chat.conversations.iter().enumerate().filter(|(_, c)| c.pinned == section_pinned) {
                    let sel = i == active_conv_idx;
                    let is_pinned = c.pinned;
                    list = list.child(
                        div()
                            .id(("gemini-sb-conv", i))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .px_2()
                            .py_1p5()
                            .rounded(px(6.))
                            .when(sel, |el| el.bg(bg_surface))
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .on_click(cx.listener(move |wb, _, _, cx| {
                                wb.gemini_chat.active_conv = i;
                                wb.gemini_chat.sidebar_open = false;
                                cx.notify();
                            }))
                            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_size(px(12.)).text_color(if sel { fg_primary } else { fg_muted }).child(c.title.clone()))
                            .child(
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .id(("gemini-pin-conv", i))
                                            .p_0p5()
                                            .rounded(px(4.))
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(bg_panel))
                                            .on_click(cx.listener(move |wb, _, _, cx| {
                                                if let Some(conv) = wb.gemini_chat.conversations.get_mut(i) {
                                                    conv.pinned = !conv.pinned;
                                                }
                                                save_conversations(&wb.gemini_chat.conversations);
                                                cx.notify();
                                            }))
                                            .child(self.icon(if is_pinned { "pinned" } else { "pin" }, 11., 11., fg_muted)),
                                    )
                                    .child(
                                        div()
                                            .id(("gemini-del-conv", i))
                                            .p_0p5()
                                            .rounded(px(4.))
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(bg_panel))
                                            .on_click(cx.listener(move |wb, _, _, cx| {
                                                if wb.gemini_chat.conversations.len() > 1 {
                                                    wb.gemini_chat.conversations.remove(i);
                                                    wb.gemini_chat.active_conv = wb.gemini_chat.active_conv.min(wb.gemini_chat.conversations.len() - 1);
                                                } else {
                                                    wb.gemini_chat.conversations[0].messages.clear();
                                                    wb.gemini_chat.conversations[0].title = "New conversation".into();
                                                }
                                                save_conversations(&wb.gemini_chat.conversations);
                                                cx.notify();
                                            }))
                                            .child(self.icon("trash", 11., 11., fg_muted)),
                                    ),
                            ),
                    );
                }
            }
            sb.child(list).child(
                div()
                    .id("gemini-sb-settings")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .rounded(px(6.))
                    .border_t_1()
                    .border_color(border)
                    .text_size(px(12.))
                    .text_color(fg_muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                    .on_click(cx.listener(|wb, _, _, cx| {
                        wb.gemini_chat.sidebar_open = false;
                        wb.gemini_chat.account_open = true;
                        cx.notify();
                    }))
                    .child(self.icon("settings-gear", 14., 14., fg_muted))
                    .child("Settings"),
            )
        });

        let search_popup = search_open.then(|| {
            let q = search_query.to_lowercase();
            let mut pop = div()
                .id("gemini-search-popup")
                .absolute()
                .left(px(8.))
                .right(px(8.))
                .top(px(44.))
                .rounded(px(10.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .p_2()
                .flex()
                .flex_col()
                .gap_1p5()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1p5()
                        .rounded(px(6.))
                        .bg(bg_input)
                        .border_1()
                        .border_color(border_input)
                        .child(div().px_1p5().py_0p5().rounded(px(4.)).bg(bg_panel).text_size(px(10.5)).text_color(fg_muted).child("Conversations"))
                        .child(div().text_size(px(12.)).text_color(if search_query.is_empty() { fg_muted } else { fg_primary }).child(if search_query.is_empty() { "Search for conversations…".into() } else { format!("{search_query}|") })),
                );
            for (i, c) in self.gemini_chat.conversations.iter().enumerate() {
                if !q.is_empty() && !c.title.to_lowercase().contains(&q) {
                    continue;
                }
                pop = pop.child(
                    div()
                        .id(("gemini-search-item", i))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_2()
                        .py_1p5()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover))
                        .on_click(cx.listener(move |wb, _, _, cx| {
                            wb.gemini_chat.active_conv = i;
                            wb.gemini_chat.search_open = false;
                            wb.gemini_chat.search_query.clear();
                            cx.notify();
                        }))
                        .child(div().flex().items_center().gap_2().child(self.icon("comment", 13., 13., fg_muted)).child(div().text_size(px(12.)).text_color(fg_primary).child(c.title.clone())))
                        .child(div().text_size(px(10.5)).text_color(fg_muted).child(c.updated.clone())),
                );
            }
            pop
        });

        let account_popup = account_open.then(|| {
            let providers: [(&str, &str, &str, &str); 8] = [
                ("gemini", "Gemini", "GEMINI_API_KEY", "https://generativelanguage.googleapis.com/v1beta"),
                ("anthropic", "Claude", "ANTHROPIC_API_KEY", "https://api.anthropic.com/v1"),
                ("openai", "OpenAI", "OPENAI_API_KEY", "https://api.openai.com/v1"),
                ("deepseek", "DeepSeek", "DEEPSEEK_API_KEY", "https://api.deepseek.com/v1"),
                ("openrouter", "OpenRouter", "OPENROUTER_API_KEY", "https://openrouter.ai/api/v1"),
                ("groq", "Groq", "GROQ_API_KEY", "https://api.groq.com/openai/v1"),
                ("xai", "xAI (Grok)", "XAI_API_KEY", "https://api.x.ai/v1"),
                ("ollama", "Ollama (local)", "OLLAMA_API_KEY", "http://localhost:11434/v1"),
            ];
            let mut pop = div()
                .id("gemini-account-popup")
                .absolute()
                .left(px(10.))
                .right(px(10.))
                .top(px(44.))
                .p_4()
                .rounded(px(10.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .flex()
                .flex_col()
                .gap_2()
                .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                    if let Some(fh) = wb.gemini_chat.focus.clone() {
                        window.focus(&fh, cx);
                    }
                    cx.stop_propagation();
                }));

            if let Some(edit_id) = self.gemini_chat.editing_provider {
                let (_, label_s, env_key_s, default_url) = providers.iter().copied().find(|(id, _, _, _)| *id == edit_id).unwrap_or(("gemini", "Gemini", "GEMINI_API_KEY", ""));
                let needs_key = edit_id != "ollama";
                let focus_field = self.gemini_chat.provider_field_focus;
                let key_display = if self.gemini_chat.provider_key_input.is_empty() {
                    if focus_field == 0 { "|".to_string() } else { format!("Pega {env_key_s}…") }
                } else {
                    let masked = "*".repeat(self.gemini_chat.provider_key_input.len().min(28));
                    if focus_field == 0 { format!("{masked}|") } else { masked }
                };
                let url_display = if self.gemini_chat.provider_url_input.is_empty() {
                    if focus_field == 1 { format!("{default_url}|") } else { default_url.to_string() }
                } else if focus_field == 1 {
                    format!("{}|", self.gemini_chat.provider_url_input)
                } else {
                    self.gemini_chat.provider_url_input.clone()
                };
                pop = pop
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child(format!("Configurar {label_s}")))
                    .when(needs_key, |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(10.5)).text_color(fg_muted).child("API Key"))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .id("gemini-prov-key-paste")
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(px(4.))
                                                .bg(bg_panel)
                                                .border_1()
                                                .border_color(border)
                                                .text_size(px(10.))
                                                .text_color(fg_primary)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(bg_hover))
                                                .on_click(cx.listener(|wb, _, _, cx| {
                                                    if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                                                        wb.gemini_chat.provider_key_input = text.trim().to_string();
                                                        wb.gemini_chat.provider_field_focus = 0;
                                                        cx.notify();
                                                    }
                                                }))
                                                .child("Pegar"),
                                        )
                                        .when(!self.gemini_chat.provider_key_input.is_empty(), |row| {
                                            row.child(
                                                div()
                                                    .id("gemini-prov-key-clear")
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded(px(4.))
                                                    .text_size(px(10.))
                                                    .text_color(fg_muted)
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(bg_hover))
                                                    .on_click(cx.listener(|wb, _, _, cx| {
                                                        wb.gemini_chat.provider_key_input.clear();
                                                        cx.notify();
                                                    }))
                                                    .child("Limpiar"),
                                            )
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id("gemini-prov-key-input")
                                .px_2p5()
                                .py_1p5()
                                .rounded(px(6.))
                                .bg(bg_panel)
                                .border_1()
                                .border_color(if focus_field == 0 { rgba(0x4d9effff) } else { border })
                                .text_size(px(11.5))
                                .text_color(if self.gemini_chat.provider_key_input.is_empty() { fg_muted } else { fg_primary })
                                .cursor_text()
                                .on_click(cx.listener(|wb, _, window, cx| {
                                    wb.gemini_chat.provider_field_focus = 0;
                                    if let Some(fh) = wb.gemini_chat.focus.clone() {
                                        window.focus(&fh, cx);
                                    }
                                    cx.notify();
                                }))
                                .child(key_display),
                        )
                    })
                    .child(div().text_size(px(10.5)).text_color(fg_muted).child("Base URL"))
                    .child(
                        div()
                            .id("gemini-prov-url-input")
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(6.))
                            .bg(bg_panel)
                            .border_1()
                            .border_color(if focus_field == 1 { rgba(0x4d9effff) } else { border })
                            .text_size(px(11.5))
                            .text_color(if self.gemini_chat.provider_url_input.is_empty() { fg_muted } else { fg_primary })
                            .cursor_text()
                            .on_click(cx.listener(|wb, _, window, cx| {
                                wb.gemini_chat.provider_field_focus = 1;
                                if let Some(fh) = wb.gemini_chat.focus.clone() {
                                    window.focus(&fh, cx);
                                }
                                cx.notify();
                            }))
                            .child(url_display),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pt_1()
                            .child(
                                div()
                                    .id("gemini-prov-back")
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(6.))
                                    .text_size(px(11.5))
                                    .text_color(fg_muted)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(bg_hover))
                                    .on_click(cx.listener(|wb, _, _, cx| {
                                        wb.gemini_chat.editing_provider = None;
                                        cx.notify();
                                    }))
                                    .child("Atrás"),
                            )
                            .child(
                                div()
                                    .id("gemini-prov-save")
                                    .px_3()
                                    .py_1()
                                    .rounded(px(6.))
                                    .bg(btn_bg)
                                    .text_size(px(11.5))
                                    .text_color(btn_fg)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |wb, _, _, cx| {
                                        let cfg = ProviderConfig {
                                            api_key: wb.gemini_chat.provider_key_input.trim().to_string(),
                                            base_url: wb.gemini_chat.provider_url_input.trim().to_string(),
                                        };
                                        wb.gemini_chat.provider_configs.insert(edit_id.to_string(), cfg);
                                        save_provider_configs(&wb.gemini_chat.provider_configs);
                                        let cfgs = wb.gemini_chat.provider_configs.clone();
                                        wb.gemini_chat.selected_provider = Some(edit_id);
                                        wb.gemini_chat.editing_provider = None;
                                        wb.gemini_chat.account_open = false;
                                        wb.gemini_chat.model_menu_open = true;
                                        wb.gemini_chat.models_status = format!("Consultando {label_s}…");
                                        wb.gemini_chat.models.clear();
                                        cx.notify();
                                        cx.spawn(async move |this, cx| {
                                            let result = cx.background_executor().spawn(async move {
                                                fetch_gemini_models(&cfgs)
                                            }).await;
                                            let _ = this.update(cx, |wb, cx| {
                                                match result {
                                                    Ok(list) => {
                                                        let filtered: Vec<ModelEntry> = list.into_iter().filter(|m| m.provider == edit_id).collect();
                                                        let count = filtered.len();
                                                        wb.gemini_chat.provider_status.insert(edit_id.to_string(), count > 0);
                                                        wb.gemini_chat.model_tiers = vec![1; count];
                                                        wb.gemini_chat.models = filtered;
                                                        wb.gemini_chat.model_index = 0;
                                                        wb.gemini_chat.models_status = if count == 0 {
                                                            format!("Sin modelos en {label_s} (revisa key/URL)")
                                                        } else {
                                                            format!("{count} modelos de {label_s}")
                                                        };
                                                    }
                                                    Err(err) => {
                                                        wb.gemini_chat.provider_status.insert(edit_id.to_string(), false);
                                                        wb.gemini_chat.models_status = err;
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                    }))
                                    .child("Guardar"),
                            ),
                    );
                return pop;
            }

            pop = pop
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("Proveedores"))
                .child(div().text_size(px(10.5)).text_color(fg_muted).pb_1().child("Configura API keys y endpoints (~/.rscode/providers.json)"));
            for (i, (id, label, env_key, default_url)) in providers.iter().enumerate() {
                let id_s = *id;
                let label_s = *label;
                let env_key_s = *env_key;
                let default_url_s = *default_url;
                let selected = self.gemini_chat.selected_provider == Some(id_s);
                let has_key = id_s == "ollama" || !resolve_key(id_s, env_key_s, &self.gemini_chat.provider_configs).is_empty();
                pop = pop.child(
                    div()
                        .id(("gemini-prov-opt", i))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_2p5()
                        .py_1p5()
                        .rounded(px(6.))
                        .when(selected, |el| el.bg(bg_panel).border_1().border_color(border))
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover))
                        .on_click(cx.listener(move |wb, _, _, cx| {
                            if !has_key {
                                let existing = wb.gemini_chat.provider_configs.get(id_s).cloned().unwrap_or_default();
                                wb.gemini_chat.provider_key_input = existing.api_key;
                                wb.gemini_chat.provider_url_input = if existing.base_url.is_empty() { default_url_s.to_string() } else { existing.base_url };
                                wb.gemini_chat.provider_field_focus = if id_s == "ollama" { 1 } else { 0 };
                                wb.gemini_chat.editing_provider = Some(id_s);
                                cx.notify();
                                return;
                            }
                            let cfgs = wb.gemini_chat.provider_configs.clone();
                            wb.gemini_chat.selected_provider = Some(id_s);
                            wb.gemini_chat.account_open = false;
                            wb.gemini_chat.model_menu_open = true;
                            wb.gemini_chat.models_status = format!("Consultando {label_s}…");
                            wb.gemini_chat.models.clear();
                            cx.notify();
                            cx.spawn(async move |this, cx| {
                                let result = cx.background_executor().spawn(async move {
                                    fetch_gemini_models(&cfgs)
                                }).await;
                                let _ = this.update(cx, |wb, cx| {
                                    match result {
                                        Ok(list) => {
                                            let filtered: Vec<ModelEntry> = list.into_iter().filter(|m| m.provider == id_s).collect();
                                            let count = filtered.len();
                                            wb.gemini_chat.provider_status.insert(id_s.to_string(), count > 0);
                                            wb.gemini_chat.model_tiers = vec![1; count];
                                            wb.gemini_chat.models = filtered;
                                            wb.gemini_chat.model_index = 0;
                                            wb.gemini_chat.models_status = if count == 0 {
                                                format!("Sin modelos en {label_s} (revisa {env_key_s})")
                                            } else {
                                                format!("{count} modelos de {label_s}")
                                            };
                                        }
                                        Err(err) => {
                                            wb.gemini_chat.provider_status.insert(id_s.to_string(), false);
                                            wb.gemini_chat.models_status = err;
                                        }
                                    }
                                    cx.notify();
                                });
                            })
                            .detach();
                        }))
                        .child(div().text_size(px(12.)).text_color(if selected { fg_primary } else { fg_muted }).child(*label))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child({
                                    let (badge_text, badge_color) = if !has_key {
                                        ("Configurar", fg_muted)
                                    } else {
                                        match self.gemini_chat.provider_status.get(id_s) {
                                            Some(true) => ("Conectado", rgba(0x4ec970ff)),
                                            Some(false) => ("Error", rgba(0xf14c4cff)),
                                            None => ("Guardada", rgba(0xcca700ff)),
                                        }
                                    };
                                    div().text_size(px(10.)).text_color(badge_color).child(badge_text)
                                })
                                .child(
                                    div()
                                        .id(("gemini-prov-edit", i))
                                        .p_1()
                                        .rounded(px(4.))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(bg_panel))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                        .on_click(cx.listener(move |wb, _, _, cx| {
                                            let existing = wb.gemini_chat.provider_configs.get(id_s).cloned().unwrap_or_default();
                                            wb.gemini_chat.provider_key_input = existing.api_key;
                                            wb.gemini_chat.provider_url_input = if existing.base_url.is_empty() { default_url_s.to_string() } else { existing.base_url };
                                            wb.gemini_chat.provider_field_focus = if id_s == "ollama" { 1 } else { 0 };
                                            wb.gemini_chat.editing_provider = Some(id_s);
                                            cx.stop_propagation();
                                            cx.notify();
                                        }))
                                        .child(self.icon("edit", 12., 12., fg_muted)),
                                ),
                        ),
                );
            }
            pop
        });

        let model_dropdown = model_menu_open.then(|| {
            let mut menu = div()
                .id("gemini-model-menu")
                .absolute()
                .left(px(12.))
                .right(px(12.))
                .bottom(px(94.))
                .max_h(px(340.))
                .overflow_y_scroll()
                .rounded(px(10.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .flex()
                .flex_col()
                .py_2()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .pb_1p5()
                        .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(fg_muted).child("Model"))
                        .child(
                            div()
                                .id("gemini-refresh-models")
                                .p_1()
                                .rounded(px(4.))
                                .cursor_pointer()
                                .hover(move |s| s.bg(bg_hover))
                                .on_click(cx.listener(|wb, _, _, cx| {
                                    let cfgs = wb.gemini_chat.provider_configs.clone();
                                    wb.gemini_chat.models_status = "Consultando modelos…".into();
                                    cx.notify();
                                    cx.spawn(async move |this, cx| {
                                        let result = cx.background_executor().spawn(async move { fetch_gemini_models(&cfgs) }).await;
                                        let _ = this.update(cx, |wb, cx| {
                                            match result {
                                                Ok(list) => {
                                                    let count = list.len();
                                                    wb.gemini_chat.model_tiers = vec![1; count];
                                                    wb.gemini_chat.models = list;
                                                    wb.gemini_chat.model_index = 0;
                                                    wb.gemini_chat.models_status = format!("{count} modelos cargados");
                                                }
                                                Err(err) => wb.gemini_chat.models_status = format!("Error: {err}"),
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .detach();
                                }))
                                .child(self.icon("refresh", 13., 13., fg_muted)),
                        ),
                )
                .child(div().px_3().pb_1p5().text_size(px(10.)).text_color(fg_muted).child(models_status.clone()));

            for (idx, m) in self.gemini_chat.models.iter().enumerate() {
                let selected = idx == active_idx;
                let t_idx = *self.gemini_chat.model_tiers.get(idx).unwrap_or(&1);
                let tier_label = TIERS[t_idx % TIERS.len()];
                let icon_el = match m.brand {
                    "gemini" => img(PathBuf::from(GEMINI_ICON_PATH)).size(px(14.)).flex_shrink_0().into_any_element(),
                    "claude" => svg().external_path(CLAUDE_ICON_PATH).size(px(14.)).flex_shrink_0().text_color(rgba(0xd97757ff)).into_any_element(),
                    "openai" => self.icon("sparkle", 14., 14., rgba(0x10a37fff)).into_any_element(),
                    "deepseek" => self.icon("hubot", 14., 14., rgba(0x4d6bfeff)).into_any_element(),
                    "openrouter" => self.icon("globe", 14., 14., rgba(0x9b72cbff)).into_any_element(),
                    "groq" => self.icon("zap", 14., 14., rgba(0xf55036ff)).into_any_element(),
                    "xai" => self.icon("flame", 14., 14., fg_primary).into_any_element(),
                    "ollama" => self.icon("server", 14., 14., fg_muted).into_any_element(),
                    _ => div().w(px(14.)).into_any_element(),
                };
                let is_orch = m.id == "orchestrator";
                let is_expanded = hovered_model == Some(idx) && m.enabled && !is_orch;
                let mut row_wrap = div().id(("gemini-model-opt", idx)).flex().flex_col().on_hover(cx.listener(move |wb, hovered: &bool, _, cx| {
                    if *hovered {
                        wb.gemini_chat.hovered_model = Some(idx);
                        cx.notify();
                    }
                }));
                row_wrap = row_wrap.child(
                    div()
                        .id(("gemini-model-row", idx))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_1p5()
                        .when(m.enabled, |el| {
                            el.cursor_pointer().hover(move |s| s.bg(bg_hover)).on_click(cx.listener(move |wb, _, _, cx| {
                                wb.gemini_chat.model_index = idx;
                                if let Some(sel) = wb.gemini_chat.models.get(idx) {
                                    wb.gemini_chat.saved_model_id = sel.id.clone();
                                    wb.gemini_chat.saved_tier = *wb.gemini_chat.model_tiers.get(idx).unwrap_or(&1);
                                    save_ai_prefs(&AiPrefs {
                                        provider: wb.gemini_chat.selected_provider.unwrap_or("").to_string(),
                                        model_id: wb.gemini_chat.saved_model_id.clone(),
                                        tier_index: wb.gemini_chat.saved_tier,
                                    });
                                }
                                wb.gemini_chat.model_menu_open = false;
                                wb.gemini_chat.hovered_model = None;
                                cx.notify();
                            }))
                        })
                        .when(!m.enabled, |el| el.opacity(0.45))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(icon_el)
                                .child(div().text_size(px(12.)).text_color(if selected { fg_primary } else { fg_muted }).child(m.name.clone()))
                                .when(!is_orch, |el| el.child(div().text_size(px(11.)).text_color(fg_muted).child(tier_label)))
                                .when(m.is_new, |el| el.child(div().px_1p5().rounded(px(8.)).bg(bg_panel).border_1().border_color(border).text_size(px(10.)).text_color(fg_muted).child("New"))),
                        )
                        .child(if selected { self.icon("check", 12., 12., fg_primary) } else { self.icon(if is_expanded { "chevron-down" } else { "chevron-right" }, 12., 12., fg_muted) }),
                );
                if is_expanded {
                    let mut tier_bar = div().flex().items_center().gap_1().px_3().pb_2().pt_0p5();
                    for (tier_i, tier_name) in TIERS.iter().enumerate() {
                        let tier_sel = tier_i == t_idx;
                        tier_bar = tier_bar.child(
                            div()
                                .id(("gemini-inline-tier", idx * 10 + tier_i))
                                .flex_1()
                                .py_1()
                                .rounded(px(5.))
                                .bg(if tier_sel { bg_panel } else { bg_surface })
                                .border_1()
                                .border_color(border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.5))
                                .text_color(if tier_sel { fg_primary } else { fg_muted })
                                .cursor_pointer()
                                .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                                .on_click(cx.listener(move |wb, _, _, cx| {
                                    wb.gemini_chat.model_index = idx;
                                    if let Some(slot) = wb.gemini_chat.model_tiers.get_mut(idx) {
                                        *slot = tier_i;
                                    }
                                    if let Some(sel) = wb.gemini_chat.models.get(idx) {
                                        wb.gemini_chat.saved_model_id = sel.id.clone();
                                    }
                                    wb.gemini_chat.saved_tier = tier_i;
                                    save_ai_prefs(&AiPrefs {
                                        provider: wb.gemini_chat.selected_provider.unwrap_or("").to_string(),
                                        model_id: wb.gemini_chat.saved_model_id.clone(),
                                        tier_index: tier_i,
                                    });
                                    wb.gemini_chat.model_menu_open = false;
                                    wb.gemini_chat.hovered_model = None;
                                    cx.notify();
                                }))
                                .child(*tier_name),
                        );
                    }
                    row_wrap = row_wrap.child(tier_bar);
                }
                menu = menu.child(row_wrap);
            }
            menu
        });

        let mode_dropdown = mode_menu_open.then(|| {
            let mut menu = div()
                .id("gemini-mode-menu")
                .absolute()
                .right(px(12.))
                .bottom(px(94.))
                .w(px(290.))
                .rounded(px(10.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .flex()
                .flex_col()
                .py_2()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().px_3().pb_2().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(fg_muted).child("Local Permissions"));
            for (idx, (label, desc)) in MODES.iter().enumerate() {
                let selected = idx == self.gemini_chat.mode_index;
                menu = menu.child(
                    div()
                        .id(("gemini-mode-opt", idx))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_2()
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover))
                        .on_click(cx.listener(move |wb, _, _, cx| {
                            wb.gemini_chat.mode_index = idx;
                            wb.gemini_chat.mode_menu_open = false;
                            cx.notify();
                        }))
                        .child(div().flex().flex_col().gap_0p5().child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(*label)).child(div().text_size(px(10.5)).text_color(fg_muted).child(*desc)))
                        .when(selected, |el| el.child(self.icon("check", 12., 12., fg_primary))),
                );
            }
            menu
        });

        let context_dropdown = context_menu_open.then(|| {
            let items: [(&str, &str, &str, Option<&str>); 6] = [
                ("paperclip", "Files", "@file:", None),
                ("folder", "Folder", "@folder:", None),
                ("mention", "Mentions", "@", None),
                ("edit", "Actions", "/", None),
                ("globe", "Browser", "@browser ", None),
                ("cloud", "Drive", "", Some("Set up")),
            ];
            let mut menu = div()
                .id("gemini-context-menu")
                .absolute()
                .left(px(12.))
                .bottom(px(94.))
                .w(px(230.))
                .rounded(px(10.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .flex()
                .flex_col()
                .py_1p5()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().px_3().py_1().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(fg_muted).child("Add Context"));
            for (idx, (icon_name, label, insert, badge)) in items.iter().enumerate() {
                let insert_str = *insert;
                let is_drive = *label == "Drive";
                let is_files = *label == "Files";
                let is_folder = *label == "Folder";
                menu = menu.child(
                    div()
                        .id(("gemini-ctx-item", idx))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_1p5()
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover))
                        .on_click(cx.listener(move |wb, _, _, cx| {
                            wb.gemini_chat.context_menu_open = false;
                            if is_drive {
                                let _ = hidden_cmd("cmd").args(["/C", "start", "", "https://drive.google.com"]).spawn();
                            } else if is_files {
                                let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Select file".into()) });
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = rx.await
                                        && let Some(path) = paths.into_iter().next()
                                    {
                                        let _ = this.update(cx, |wb, cx| {
                                            wb.gemini_chat.attachments.push(path);
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                            } else if is_folder {
                                let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Select folder".into()) });
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = rx.await
                                        && let Some(path) = paths.into_iter().next()
                                    {
                                        let _ = this.update(cx, |wb, cx| {
                                            wb.gemini_chat.attachments.push(path);
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                            } else {
                                wb.gemini_chat.draft.push_str(insert_str);
                            }
                            cx.notify();
                        }))
                        .child(div().flex().items_center().gap_2().child(self.icon(icon_name, 13., 13., fg_muted)).child(div().text_size(px(12.)).text_color(fg_primary).child(*label)))
                        .when_some(*badge, |el, b| el.child(div().text_size(px(11.)).text_color(rgba(0x9b72cbff)).child(b))),
                );
            }
            menu
        });

        let slash_popup = (draft_text.starts_with('/') && !draft_text.contains(' ')).then(|| {
            let q = draft_text.to_lowercase();
            let mut pop = div()
                .id("gemini-slash-popup")
                .absolute()
                .left(px(12.))
                .right(px(12.))
                .bottom(px(94.))
                .max_h(px(260.))
                .overflow_y_scroll()
                .rounded(px(10.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .py_1p5()
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                    if let Some(fh) = wb.gemini_chat.focus.clone() {
                        window.focus(&fh, cx);
                    }
                    cx.stop_propagation();
                }));
            for (idx, (cmd, desc)) in SLASH_COMMANDS.iter().enumerate() {
                if !cmd.to_lowercase().starts_with(&q) {
                    continue;
                }
                let cmd_str = *cmd;
                pop = pop.child(
                    div()
                        .id(("gemini-slash-item", idx))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_1p5()
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover))
                        .on_click(cx.listener(move |wb, _, _, cx| {
                            wb.gemini_chat.draft = cmd_str.to_string();
                            cx.notify();
                        }))
                        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(*cmd))
                        .child(div().text_size(px(10.5)).text_color(fg_muted).child(*desc)),
                );
            }
            pop
        });

        let file_tooltip = self.gemini_chat.hovered_file_path.clone().map(|p| {
            div()
                .id("gemini-file-tooltip")
                .absolute()
                .left(px(12.))
                .right(px(12.))
                .bottom(px(94.))
                .px_2p5()
                .py_1p5()
                .rounded(px(6.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .text_size(px(11.))
                .text_color(fg_primary)
                .overflow_hidden()
                .child(p)
        });

        let backdrop = (model_menu_open || mode_menu_open || context_menu_open || sidebar_open || search_open || account_open).then(|| {
            div().id("gemini-menu-backdrop").absolute().inset_0().on_mouse_down(MouseButton::Left, cx.listener(|wb, _, _, cx| {
                wb.gemini_chat.model_menu_open = false;
                wb.gemini_chat.mode_menu_open = false;
                wb.gemini_chat.context_menu_open = false;
                wb.gemini_chat.sidebar_open = false;
                wb.gemini_chat.search_open = false;
                wb.gemini_chat.account_open = false;
                wb.gemini_chat.hovered_model = None;
                cx.notify();
            }))
        });

        div()
            .id("gemini-chat-panel")
            .track_focus(&focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(bg_panel)
            .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                if let Some(fh) = wb.gemini_chat.focus.clone() {
                    window.focus(&fh, cx);
                }
            }))
            .capture_key_down(cx.listener(|wb, event: &KeyDownEvent, _, cx| {
                let key = event.keystroke.key.as_str();
                let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                if wb.gemini_chat.account_open && let Some(edit_id) = wb.gemini_chat.editing_provider {
                    let target = if wb.gemini_chat.provider_field_focus == 0 {
                        &mut wb.gemini_chat.provider_key_input
                    } else {
                        &mut wb.gemini_chat.provider_url_input
                    };
                    if ctrl && key == "v" {
                        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                            target.push_str(text.trim_end_matches(&['\r', '\n'][..]));
                        }
                    } else if ctrl && key == "c" {
                        cx.write_to_clipboard(ClipboardItem::new_string(target.clone()));
                    } else if ctrl && (key == "x" || key == "a") {
                        if key == "x" {
                            cx.write_to_clipboard(ClipboardItem::new_string(target.clone()));
                            target.clear();
                        }
                    } else if ctrl && key == "backspace" {
                        target.clear();
                    } else if key == "tab" {
                        wb.gemini_chat.provider_field_focus = if wb.gemini_chat.provider_field_focus == 0 { 1 } else { 0 };
                    } else if key == "backspace" {
                        target.pop();
                    } else if key == "escape" {
                        wb.gemini_chat.editing_provider = None;
                    } else if key == "enter" {
                        let cfg = ProviderConfig {
                            api_key: wb.gemini_chat.provider_key_input.trim().to_string(),
                            base_url: wb.gemini_chat.provider_url_input.trim().to_string(),
                        };
                        wb.gemini_chat.provider_configs.insert(edit_id.to_string(), cfg);
                        save_provider_configs(&wb.gemini_chat.provider_configs);
                        wb.gemini_chat.selected_provider = Some(edit_id);
                        wb.gemini_chat.editing_provider = None;
                        wb.gemini_chat.account_open = false;
                        wb.gemini_chat.model_menu_open = true;
                        wb.gemini_chat.models_status = format!("Consultando {edit_id}…");
                        wb.gemini_chat.models.clear();
                    } else if let Some(ch) = &event.keystroke.key_char {
                        target.push_str(ch);
                    }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if wb.gemini_chat.search_open {
                    if ctrl && key == "v" {
                        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                            wb.gemini_chat.search_query.push_str(text.trim_end_matches(&['\r', '\n'][..]));
                        }
                    } else if ctrl && key == "backspace" {
                        wb.gemini_chat.search_query.clear();
                    } else if key == "backspace" {
                        wb.gemini_chat.search_query.pop();
                    } else if key == "escape" {
                        wb.gemini_chat.search_open = false;
                    } else if let Some(ch) = &event.keystroke.key_char {
                        wb.gemini_chat.search_query.push_str(ch);
                    }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if ctrl && key == "v" {
                    if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        wb.gemini_chat.draft.push_str(&text);
                    }
                    cx.stop_propagation();
                    cx.notify();
                } else if ctrl && key == "backspace" {
                    wb.gemini_chat.draft.clear();
                    cx.stop_propagation();
                    cx.notify();
                } else if key == "enter" {
                    wb.send_gemini_prompt(cx);
                    cx.stop_propagation();
                } else if key == "backspace" {
                    wb.gemini_chat.draft.pop();
                    cx.stop_propagation();
                    cx.notify();
                } else if key == "escape" {
                    wb.gemini_chat.model_menu_open = false;
                    wb.gemini_chat.mode_menu_open = false;
                    wb.gemini_chat.context_menu_open = false;
                    wb.gemini_chat.sidebar_open = false;
                    wb.gemini_chat.account_open = false;
                    cx.stop_propagation();
                    cx.notify();
                } else if let Some(ch) = &event.keystroke.key_char {
                    wb.gemini_chat.draft.push_str(ch);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .children(backdrop)
            .child(header)
            .child(body)
            .child(footer)
            .children(conv_sidebar)
            .children(search_popup)
            .children(account_popup)
            .children(context_dropdown)
            .children(model_dropdown)
            .children(slash_popup)
            .children(file_tooltip)
            .children(mode_dropdown)
    }
}
