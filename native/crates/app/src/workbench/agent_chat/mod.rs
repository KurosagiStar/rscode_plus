//! Native GPUI Gemini chat panel inside Part::AuxiliaryBar (Secondary Side Bar).
//! Includes: dynamic Google API models, inline thinking effort, @file/@folder context injection,
//! Markdown fenced code blocks with Copy, conversation persistence, pin/delete/rename,
//! slash commands, inline !shell execution, and native GPUI file/folder pickers.

mod actions;
mod format;
mod http;
mod panel_ui;
mod settings_ui;
mod tools;
use format::*;
use http::*;
use tools::*;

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

fn http_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
}

fn ureq_err_to_string(err: ureq::Error) -> String {
    match err {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            if body.is_empty() {
                format!("HTTP {code}")
            } else {
                body
            }
        }
        ureq::Error::Transport(t) => format!("HTTP error: {t}"),
    }
}

const COL_DIR: u32 = 0xE2C08DFF;
const COL_FILE: u32 = 0x6C8AE4FF;
const COL_TEXT: u32 = 0xE4E4E7FF;

use gpui::prelude::*;
use gpui::{ClipboardItem, Context, FocusHandle, FontWeight, KeyDownEvent, MouseButton, Window, div, img, px, rgba, svg};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Workbench;
use super::input_box_view::{InputId, InputLook, InputView};
use super::markdown_view::{MARKDOWN_TEXTS, MarkdownStyle};
use crate::commands::Outcome;
use crate::input_box::InputBox;

const GEMINI_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/gemini.png");
const CLAUDE_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/claude.svg");
const OPENAI_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/openai.svg");
const DEEPSEEK_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/deepseek.svg");
const OPENROUTER_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/openrouter.svg");
const GROQ_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/groq.svg");
const XAI_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/xai.svg");
const OLLAMA_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/ollama.svg");

const MODES: [(&str, &str); 3] = [
    ("Request Review", "Run commands in sandbox; ask before sensitive operations."),
    ("Auto", "Automatically decide if commands run."),
    ("Turbo", "Run all commands without restrictions."),
];

const TIERS: [&str; 4] = ["Low", "Medium", "High", "Extra High"];

const SLASH_COMMANDS: [(&str, &str); 14] = [
    ("/plan", "Explore the repo and write a reviewable plan before editing"),
    ("/goal", "Work autonomously until the task is complete"),
    ("/grill-me", "Quick interview to align on design decisions"),
    ("/boost", "Deep analysis with multiple perspectives"),
    ("/schedule", "Schedule a recurring task or reminder"),
    ("/swarm", "Coordinate multiple agents in parallel"),
    ("/teamwork", "Autonomous team for large projects"),
    ("/btw", "Quick background question"),
    ("/help", "Show commands, prefixes, and shortcuts"),
    ("/plugin", "Open the extensions and plugins manager"),
    ("/plugins", "Alias for /plugin"),
    ("/rename ", "Rename the current conversation"),
    ("/resume", "Open conversation history"),
    ("/keybindings", "Open the keyboard shortcuts editor"),
];

#[derive(Clone)]
pub(crate) struct ModelEntry {
    pub id: String,
    pub name: String,
    pub brand: &'static str,
    pub provider: &'static str,
    pub enabled: bool,
    pub is_new: bool,
    pub context_limit: u32,
}

fn default_context_limit(provider: &str, id: &str) -> u32 {
    match provider {
        "gemini" => 1_048_576,
        "deepseek" => 1_000_000,
        "anthropic" => {
            if id.contains("3-") || id.contains("3.") || id.contains("4") {
                200_000
            } else {
                1_000_000
            }
        }
        _ => 128_000,
    }
}

fn extract_context_limit(item: &Value, provider: &str, id: &str) -> u32 {
    for key in ["inputTokenLimit", "context_length", "context_window", "max_context_length", "input_token_limit"] {
        if let Some(v) = item.get(key).and_then(|v| v.as_u64())
            && v > 0
        {
            return v.min(u32::MAX as u64) as u32;
        }
    }
    default_context_limit(provider, id)
}

fn estimate_tokens(s: &str) -> u32 {
    ((s.len() as u64 + 3) / 4) as u32
}

fn conversation_context_tokens(conv: &Conversation, draft: &str) -> u32 {
    let mut total = 0u32;
    if let Some(sum) = &conv.compacted_summary {
        total = total.saturating_add(estimate_tokens(sum));
    }
    let start = conv.compacted_up_to.min(conv.messages.len());
    for m in &conv.messages[start..] {
        total = total.saturating_add(estimate_tokens(&m.text));
    }
    total.saturating_add(estimate_tokens(draft))
}

fn format_tokens(n: u32) -> String {
    if n >= 1_000_000 {
        let m = n as f32 / 1_000_000.0;
        if (m - m.round()).abs() < 0.05 { format!("{}M", m.round() as u32) } else { format!("{m:.1}M") }
    } else if n >= 1_000 {
        format!("{}k", n / 1_000)
    } else {
        format!("{n}")
    }
}

fn fallback_models() -> Vec<ModelEntry> {
    Vec::new()
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn format_relative_time(epoch_secs: u64) -> String {
    if epoch_secs == 0 {
        return String::new();
    }
    let diff = now_unix_secs().saturating_sub(epoch_secs);
    if diff < 60 {
        "just now".into()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86_400)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct FileChange {
    pub path: String,
    pub added: usize,
    pub removed: usize,
    #[serde(default)]
    pub before: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct ChatMessage {
    pub is_user: bool,
    pub text: String,
    pub worked_label: Option<String>,
    pub thought: Option<String>,
    pub thought_open: bool,
    pub timestamp: Option<String>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub tok_per_sec: Option<u32>,
    #[serde(default)]
    pub changes: Vec<FileChange>,
    #[serde(default)]
    pub changes_open: bool,
    #[serde(default)]
    pub feedback: i8,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Conversation {
    pub title: String,
    pub folder: String,
    pub pinned: bool,
    pub updated: String,
    #[serde(default)]
    pub updated_at: u64,
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub compacted_summary: Option<String>,
    #[serde(default)]
    pub compacted_up_to: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct ProviderConfig {
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub disabled: bool,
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
    invalidate_provider_configs_cache();
}

thread_local! {
    static PROVIDER_CONFIGS_CACHE: std::cell::RefCell<Option<(std::time::Instant, HashMap<String, ProviderConfig>)>> =
        const { std::cell::RefCell::new(None) };
    static SKILLS_CACHE: std::cell::RefCell<Option<(std::time::Instant, Vec<(String, String, PathBuf)>)>> =
        const { std::cell::RefCell::new(None) };
    static TEXT_FILE_CACHE: std::cell::RefCell<HashMap<PathBuf, (std::time::Instant, Option<String>)>> =
        std::cell::RefCell::new(HashMap::new());
}

fn invalidate_provider_configs_cache() {
    PROVIDER_CONFIGS_CACHE.with(|c| *c.borrow_mut() = None);
}

fn cached_provider_configs() -> HashMap<String, ProviderConfig> {
    const TTL: std::time::Duration = std::time::Duration::from_secs(2);
    if let Some(hit) = PROVIDER_CONFIGS_CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(t, _)| t.elapsed() < TTL)
            .map(|(_, v)| v.clone())
    }) {
        return hit;
    }
    let fresh = load_provider_configs();
    PROVIDER_CONFIGS_CACHE.with(|c| *c.borrow_mut() = Some((std::time::Instant::now(), fresh.clone())));
    fresh
}

fn cached_skills() -> Vec<(String, String, PathBuf)> {
    const TTL: std::time::Duration = std::time::Duration::from_secs(2);
    if let Some(hit) = SKILLS_CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(t, _)| t.elapsed() < TTL)
            .map(|(_, v)| v.clone())
    }) {
        return hit;
    }
    let fresh = discover_skills();
    SKILLS_CACHE.with(|c| *c.borrow_mut() = Some((std::time::Instant::now(), fresh.clone())));
    fresh
}

fn cached_text_file(path: &std::path::Path) -> Option<String> {
    const TTL: std::time::Duration = std::time::Duration::from_secs(2);
    if let Some(hit) = TEXT_FILE_CACHE.with(|c| {
        c.borrow()
            .get(path)
            .filter(|(t, _)| t.elapsed() < TTL)
            .map(|(_, v)| v.clone())
    }) {
        return hit;
    }
    let fresh = std::fs::read_to_string(path).ok();
    TEXT_FILE_CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() > 64 {
            map.clear();
        }
        map.insert(path.to_path_buf(), (std::time::Instant::now(), fresh.clone()));
    });
    fresh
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

fn default_true() -> bool {
    true
}

fn default_mode() -> usize {
    2
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct UsageEntry {
    pub provider: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub ts: u64,
}

fn usage_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".rscode").join("usage.json"))
}

fn load_usage() -> Vec<UsageEntry> {
    usage_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_usage(entries: &[UsageEntry]) {
    if let Some(path) = usage_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(entries) {
            let _ = std::fs::write(path, json);
        }
    }
}

fn usage_summary(entries: &[UsageEntry], provider: &str) -> (u64, u64, u64, u64) {
    let now = now_unix_secs();
    let (mut h5, mut d1, mut d7, mut d30) = (0u64, 0u64, 0u64, 0u64);
    for e in entries {
        if !provider.is_empty() && e.provider != provider {
            continue;
        }
        let total = e.input_tokens + e.output_tokens;
        let age = now.saturating_sub(e.ts);
        if age <= 5 * 3600 { h5 += total; }
        if age <= 86400 { d1 += total; }
        if age <= 7 * 86400 { d7 += total; }
        if age <= 30 * 86400 { d30 += total; }
    }
    (h5, d1, d7, d30)
}

fn is_provider_configured(provider: &str, configs: &HashMap<String, ProviderConfig>) -> bool {
    match provider {
        "ollama" => true,
        "gemini" => !resolve_key("gemini", "GEMINI_API_KEY", configs).is_empty() || gemini_oauth_token().is_some(),
        "anthropic" => !resolve_key("anthropic", "ANTHROPIC_API_KEY", configs).is_empty(),
        "openai" => !resolve_key("openai", "OPENAI_API_KEY", configs).is_empty(),
        "deepseek" => !resolve_key("deepseek", "DEEPSEEK_API_KEY", configs).is_empty(),
        "openrouter" => !resolve_key("openrouter", "OPENROUTER_API_KEY", configs).is_empty(),
        "groq" => !resolve_key("groq", "GROQ_API_KEY", configs).is_empty(),
        "xai" => !resolve_key("xai", "XAI_API_KEY", configs).is_empty(),
        _ => false,
    }
}

fn provider_billing_url(provider: &str) -> Option<(&'static str, &'static str)> {
    match provider {
        "openai" => Some(("OpenAI Billing", "https://platform.openai.com/settings/organization/billing/overview")),
        "anthropic" => Some(("Anthropic Console", "https://console.anthropic.com/settings/billing")),
        "gemini" => Some(("Google AI Studio", "https://aistudio.google.com/usage")),
        "groq" => Some(("Groq Console", "https://console.groq.com/settings/billing")),
        "xai" => Some(("xAI Console", "https://console.x.ai")),
        "deepseek" => Some(("DeepSeek Platform", "https://platform.deepseek.com/usage")),
        "openrouter" => Some(("OpenRouter Credits", "https://openrouter.ai/credits")),
        _ => None,
    }
}

fn fetch_provider_balance(provider: &str, configs: &HashMap<String, ProviderConfig>) -> Result<String, String> {
    match provider {
        "deepseek" => {
            let key = resolve_key("deepseek", "DEEPSEEK_API_KEY", configs);
            if key.is_empty() {
                return Err("No API key configured".into());
            }
            let text = http_agent(8)
                .get("https://api.deepseek.com/user/balance")
                .set("Authorization", &format!("Bearer {key}"))
                .call()
                .map_err(ureq_err_to_string)?
                .into_string()
                .map_err(|e| e.to_string())?;
            let json: Value = serde_json::from_str(&text).map_err(|_| "Invalid response".to_string())?;
            let info = json
                .get("balance_infos")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .ok_or_else(|| "Balance info unavailable".to_string())?;
            let total = info.get("total_balance").and_then(|v| v.as_str()).unwrap_or("0.00");
            let currency = info.get("currency").and_then(|v| v.as_str()).unwrap_or("USD");
            Ok(format!("{total} {currency}"))
        }
        "openrouter" => {
            let key = resolve_key("openrouter", "OPENROUTER_API_KEY", configs);
            if key.is_empty() {
                return Err("No API key configured".into());
            }
            let text = http_agent(8)
                .get("https://openrouter.ai/api/v1/credits")
                .set("Authorization", &format!("Bearer {key}"))
                .call()
                .map_err(ureq_err_to_string)?
                .into_string()
                .map_err(|e| e.to_string())?;
            let json: Value = serde_json::from_str(&text).map_err(|_| "Invalid response".to_string())?;
            let data = json.get("data").ok_or_else(|| "Credits info unavailable".to_string())?;
            let total = data.get("total_credits").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let used = data.get("total_usage").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let rem = (total - used).max(0.0);
            Ok(format!("${rem:.2} left (${used:.2} / ${total:.2})"))
        }
        _ => Err("Unsupported provider".into()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResolvedUsageMode {
    Local,
    LiveCredits,
    ApiCredits,
    QuotaLimits,
}

fn resolve_usage_mode(provider: &str, pref_mode: u8, configs: &HashMap<String, ProviderConfig>) -> ResolvedUsageMode {
    if provider == "ollama" {
        return ResolvedUsageMode::Local;
    }
    match pref_mode {
        1 => ResolvedUsageMode::QuotaLimits,
        2 => {
            if provider == "deepseek" || provider == "openrouter" {
                ResolvedUsageMode::LiveCredits
            } else {
                ResolvedUsageMode::ApiCredits
            }
        }
        _ => {
            let has_key = configs.get(provider).is_some_and(|c| !c.api_key.trim().is_empty());
            match provider {
                "deepseek" | "openrouter" => ResolvedUsageMode::LiveCredits,
                "xai" | "groq" => ResolvedUsageMode::ApiCredits,
                "openai" | "anthropic" if has_key => ResolvedUsageMode::ApiCredits,
                "gemini" if has_key => ResolvedUsageMode::ApiCredits,
                "gemini" => ResolvedUsageMode::QuotaLimits,
                _ if has_key => ResolvedUsageMode::ApiCredits,
                _ => ResolvedUsageMode::QuotaLimits,
            }
        }
    }
}

fn default_budget() -> u32 {
    20
}

fn estimate_cost_usd(entries: &[UsageEntry], provider: &str) -> (f64, f64, f64, f64) {
    let now = now_unix_secs();
    let (mut h5, mut d1, mut d7, mut d30) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for e in entries {
        if !provider.is_empty() && e.provider != provider {
            continue;
        }
        let (in_rate, out_rate) = match e.provider.as_str() {
            "deepseek" => (0.27, 1.10),
            "gemini" => (0.15, 0.60),
            "anthropic" => (3.0, 15.0),
            "openai" => (2.5, 10.0),
            "openrouter" | "xai" => (2.0, 8.0),
            "groq" => (0.10, 0.10),
            "ollama" => (0.0, 0.0),
            _ => (1.0, 4.0),
        };
        let cost = (e.input_tokens as f64 * in_rate + e.output_tokens as f64 * out_rate) / 1_000_000.0;
        let age = now.saturating_sub(e.ts);
        if age <= 5 * 3600 { h5 += cost; }
        if age <= 86400 { d1 += cost; }
        if age <= 7 * 86400 { d7 += cost; }
        if age <= 30 * 86400 { d30 += cost; }
    }
    (h5, d1, d7, d30)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct AiPrefs {
    #[serde(default)]
    provider: String,
    #[serde(default)]
    model_id: String,
    #[serde(default)]
    tier_index: usize,
    #[serde(default = "default_mode")]
    mode_index: usize,
    #[serde(default = "default_true")]
    show_tok_per_sec: bool,
    #[serde(default = "default_true")]
    memory_enabled: bool,
    #[serde(default = "default_true")]
    auto_compact: bool,
    #[serde(default = "default_true")]
    notify_on_complete: bool,
    #[serde(default = "default_true")]
    notify_on_approval: bool,
    #[serde(default = "default_true")]
    include_active_file: bool,
    #[serde(default)]
    include_workspace_tree: bool,
    #[serde(default = "default_true")]
    rules_enabled: bool,
    #[serde(default)]
    disabled_skills: Vec<String>,
    #[serde(default)]
    usage_billing_mode: u8,
    #[serde(default = "default_budget")]
    usage_monthly_budget_usd: u32,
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
    AiPrefs {
        provider: String::new(),
        model_id: String::new(),
        tier_index: 1,
        mode_index: 2,
        show_tok_per_sec: true,
        memory_enabled: true,
        auto_compact: true,
        notify_on_complete: true,
        notify_on_approval: true,
        include_active_file: true,
        include_workspace_tree: false,
        rules_enabled: true,
        disabled_skills: Vec::new(),
        usage_billing_mode: 0,
        usage_monthly_budget_usd: default_budget(),
    }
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

#[derive(Clone)]
pub(crate) struct ApprovalRequest {
    #[allow(dead_code)]
    pub tool_name: String,
    pub title: String,
    pub detail: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApprovalDecision {
    AllowOnce,
    AlwaysTurbo,
    Deny,
}

pub(crate) struct ApprovalGate {
    state: std::sync::Mutex<(Option<ApprovalRequest>, Option<ApprovalDecision>)>,
    cvar: std::sync::Condvar,
}

impl ApprovalGate {
    pub(crate) fn new() -> Self {
        Self { state: std::sync::Mutex::new((None, None)), cvar: std::sync::Condvar::new() }
    }

    pub(crate) fn current(&self) -> Option<ApprovalRequest> {
        self.state.lock().ok().and_then(|g| g.0.clone())
    }

    pub(crate) fn respond(&self, decision: ApprovalDecision) {
        if let Ok(mut g) = self.state.lock() {
            g.0 = None;
            g.1 = Some(decision);
            self.cvar.notify_all();
        }
    }

    pub(crate) fn cancel(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.0 = None;
            g.1 = Some(ApprovalDecision::Deny);
            self.cvar.notify_all();
        }
    }

    pub(crate) fn request(&self, req: ApprovalRequest, cancel_flag: &std::sync::atomic::AtomicBool) -> ApprovalDecision {
        let mut g = match self.state.lock() {
            Ok(g) => g,
            Err(_) => return ApprovalDecision::Deny,
        };
        g.0 = Some(req);
        g.1 = None;
        loop {
            if let Some(d) = g.1.take() {
                g.0 = None;
                return d;
            }
            if cancel_flag.load(std::sync::atomic::Ordering::Relaxed) {
                g.0 = None;
                return ApprovalDecision::Deny;
            }
            let (next, _) = match self.cvar.wait_timeout(g, std::time::Duration::from_millis(200)) {
                Ok(pair) => pair,
                Err(_) => return ApprovalDecision::Deny,
            };
            g = next;
        }
    }
}

fn needs_approval(mode: usize, tool: &str, is_mutating_cmd: bool) -> bool {
    match mode {
        2 => false, // Turbo
        1 => tool == "write_file" || tool == "edit_file" || (tool == "run_command" && is_mutating_cmd), // Auto
        _ => tool == "write_file" || tool == "edit_file" || tool == "run_command", // Request Review
    }
}

struct LiveAgentProgress {
    status: String,
    tool_steps: Vec<String>,
    plan_steps: Vec<(String, u8)>,
    streaming_text: String,
}

pub(crate) struct AgentChatState {
    pub visible: bool,
    pub models: Vec<ModelEntry>,
    pub models_status: String,
    pub model_index: usize,
    pub mode_index: usize,
    pub model_menu_open: bool,
    pub effort_menu_open: bool,
    pub mode_menu_open: bool,
    pub context_menu_open: bool,
    pub sidebar_open: bool,
    pub search_open: bool,
    pub conv_menu_open: bool,
    pub conv_menu_target: Option<usize>,
    pub renaming_title: bool,
    pub renaming_conv: Option<usize>,
    pub renaming_in_sidebar: bool,
    pub rename_box: InputBox,
    pub rename_view: InputView,
    pub rename_focus: FocusHandle,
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
    pub provider_key_box: InputBox,
    pub provider_key_view: InputView,
    pub provider_key_focus: FocusHandle,
    pub provider_url_box: InputBox,
    pub provider_url_view: InputView,
    pub provider_url_focus: FocusHandle,
    pub search_query: String,
    pub hovered_model: Option<usize>,
    pub usage_entries: Vec<UsageEntry>,
    pub model_tiers: Vec<usize>,
    pub conversations: Vec<Conversation>,
    pub active_conv: usize,
    pub draft: String,
    pub attachments: Vec<PathBuf>,
    pub dropped_paths: HashMap<String, PathBuf>,
    pub sending: bool,
    pub activity_status: Option<String>,
    pub activity_steps: Vec<String>,
    pub activity_steps_open: bool,
    pub plan_steps: Vec<(String, u8)>,
    pub queued_messages: Vec<String>,
    pub queue_collapsed: bool,
    pub elapsed_secs: u64,
    pub streaming_reply: String,
    pub initial_scrolled: bool,
    pub scrollbar_hovered: bool,
    pub scrollbar_dragging: bool,
    pub settings_open: bool,
    pub settings_tab: u8,
    pub show_tok_per_sec: bool,
    pub memory_enabled: bool,
    pub auto_compact: bool,
    pub notify_on_complete: bool,
    pub notify_on_approval: bool,
    pub include_active_file: bool,
    pub include_workspace_tree: bool,
    pub rules_enabled: bool,
    pub disabled_skills: Vec<String>,
    pub usage_billing_mode: u8,
    pub usage_monthly_budget_usd: u32,
    pub live_balance: Option<String>,
    pub live_balance_loading: bool,
    pub live_balance_ts: u64,
    pub usage_view_provider: Option<String>,
    #[allow(dead_code)]
    pub show_all_messages: bool,
    pub quoted_text: Option<String>,
    pub prompt_history: Vec<String>,
    pub history_cursor: Option<usize>,
    #[allow(dead_code)]
    pub planner_model_idx: usize,
    #[allow(dead_code)]
    pub executor_model_idx: usize,
    pub request_gen: u64,
    pub cancel_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub approval_gate: std::sync::Arc<ApprovalGate>,
    pub pending_approval: Option<ApprovalRequest>,
    pub focus: Option<FocusHandle>,
    pub input: InputBox,
    pub input_view: InputView,
    pub input_focus: FocusHandle,
    pub scroll_handle: gpui::ScrollHandle,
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
    vec![Conversation { title: "New conversation".into(), folder: String::new(), pinned: false, updated: "now".into(), updated_at: now_unix_secs(), messages: Vec::new(), compacted_summary: None, compacted_up_to: 0 }]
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

impl AgentChatState {
    pub(crate) fn persist_prefs(&self) {
        save_ai_prefs(&AiPrefs {
            provider: self.selected_provider.unwrap_or("").to_string(),
            model_id: self.saved_model_id.clone(),
            tier_index: self.saved_tier,
            mode_index: self.mode_index,
            show_tok_per_sec: self.show_tok_per_sec,
            memory_enabled: self.memory_enabled,
            auto_compact: self.auto_compact,
            notify_on_complete: self.notify_on_complete,
            notify_on_approval: self.notify_on_approval,
            include_active_file: self.include_active_file,
            include_workspace_tree: self.include_workspace_tree,
            rules_enabled: self.rules_enabled,
            disabled_skills: self.disabled_skills.clone(),
            usage_billing_mode: self.usage_billing_mode,
            usage_monthly_budget_usd: self.usage_monthly_budget_usd,
        });
    }
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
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
            models_status: "Select a provider in Account to load models".into(),
            model_index: 0,
            mode_index: prefs.mode_index.min(MODES.len().saturating_sub(1)),
            model_menu_open: false,
            effort_menu_open: false,
            mode_menu_open: false,
            context_menu_open: false,
            sidebar_open: false,
            search_open: false,
            conv_menu_open: false,
            conv_menu_target: None,
            renaming_title: false,
            renaming_conv: None,
            renaming_in_sidebar: false,
            rename_box: InputBox::default(),
            rename_view: InputView::default(),
            rename_focus: cx.focus_handle().tab_stop(true),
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
            provider_key_box: InputBox::default(),
            provider_key_view: InputView::default(),
            provider_key_focus: cx.focus_handle().tab_stop(true),
            provider_url_box: InputBox::default(),
            provider_url_view: InputView::default(),
            provider_url_focus: cx.focus_handle().tab_stop(true),
            search_query: String::new(),
            hovered_model: None,
            usage_entries: load_usage(),
            model_tiers: tiers,
            conversations: load_conversations(),
            active_conv: 0,
            draft: String::new(),
            attachments: Vec::new(),
            dropped_paths: HashMap::new(),
            sending: false,
            activity_status: None,
            activity_steps: Vec::new(),
            activity_steps_open: true,
            plan_steps: Vec::new(),
            queued_messages: Vec::new(),
            queue_collapsed: false,
            elapsed_secs: 0,
            streaming_reply: String::new(),
            initial_scrolled: false,
            scrollbar_hovered: false,
            scrollbar_dragging: false,
            settings_open: false,
            settings_tab: 0,
            show_tok_per_sec: prefs.show_tok_per_sec,
            memory_enabled: prefs.memory_enabled,
            auto_compact: prefs.auto_compact,
            notify_on_complete: prefs.notify_on_complete,
            notify_on_approval: prefs.notify_on_approval,
            include_active_file: prefs.include_active_file,
            include_workspace_tree: prefs.include_workspace_tree,
            rules_enabled: prefs.rules_enabled,
            disabled_skills: prefs.disabled_skills,
            usage_billing_mode: prefs.usage_billing_mode,
            usage_monthly_budget_usd: prefs.usage_monthly_budget_usd.max(1),
            live_balance: None,
            live_balance_loading: false,
            live_balance_ts: 0,
            usage_view_provider: None,
            show_all_messages: false,
            quoted_text: None,
            prompt_history: Vec::new(),
            history_cursor: None,
            planner_model_idx: 0,
            executor_model_idx: 1,
            request_gen: 0,
            cancel_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            approval_gate: std::sync::Arc::new(ApprovalGate::new()),
            pending_approval: None,
            focus: None,
            input: InputBox::default(),
            input_view: InputView::default(),
            input_focus: cx.focus_handle().tab_stop(true),
            scroll_handle: gpui::ScrollHandle::new(),
        }
    }
}

