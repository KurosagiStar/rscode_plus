use super::*;
pub(super) fn fetch_openai_compat_models(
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
    let mut req = http_agent(8).get(&url);
    if !key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    let Ok(resp) = req.call() else { return Vec::new() };
    let Ok(text) = resp.into_string() else { return Vec::new() };
    let Ok(json) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    let mut list = Vec::new();
    if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
        for item in arr.iter().take(60) {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                let raw_name = item.get("name").and_then(|v| v.as_str()).unwrap_or(id);
                let name = if raw_name != id
                    && let Some(suffix) = id.rsplit(['-', '_']).next()
                    && suffix.len() >= 4
                    && suffix.chars().all(|c| c.is_ascii_digit())
                    && !raw_name.contains(suffix)
                {
                    format!("{raw_name} {suffix}")
                } else {
                    raw_name.to_string()
                };
                let ctx_limit = extract_context_limit(item, provider, id);
                list.push(ModelEntry { id: id.to_string(), name, brand, provider, enabled: true, is_new: false, context_limit: ctx_limit });
            }
        }
    }
    let mut name_counts: HashMap<String, usize> = HashMap::new();
    for m in &list {
        *name_counts.entry(m.name.clone()).or_insert(0) += 1;
    }
    for m in &mut list {
        if name_counts.get(&m.name).copied().unwrap_or(0) > 1 && m.name != m.id {
            m.name = format!("{} ({})", m.name, m.id);
        }
    }
    list
}

pub(super) fn fetch_anthropic_models(configs: &HashMap<String, ProviderConfig>) -> Vec<ModelEntry> {
    let key = resolve_key("anthropic", "ANTHROPIC_API_KEY", configs);
    if key.is_empty() {
        return Vec::new();
    }
    let Ok(resp) = http_agent(8)
        .get("https://api.anthropic.com/v1/models")
        .set("x-api-key", &key)
        .set("anthropic-version", "2023-06-01")
        .call()
    else {
        return Vec::new();
    };
    let Ok(text) = resp.into_string() else { return Vec::new() };
    let Ok(json) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    let mut list = Vec::new();
    if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
        for item in arr {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                let name = item.get("display_name").and_then(|v| v.as_str()).unwrap_or(id).to_string();
                let ctx_limit = extract_context_limit(item, "anthropic", id);
                list.push(ModelEntry { id: id.to_string(), name, brand: "claude", provider: "anthropic", enabled: true, is_new: false, context_limit: ctx_limit });
            }
        }
    }
    list
}

pub(super) fn is_provider_disabled(id: &str, configs: &HashMap<String, ProviderConfig>) -> bool {
    configs.get(id).is_some_and(|c| c.disabled)
}

pub(super) fn gemini_oauth_creds_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".gemini").join("oauth_creds.json"))
}

pub(super) fn gemini_oauth_token() -> Option<String> {
    let path = gemini_oauth_creds_path()?;
    let raw = std::fs::read_to_string(path).ok()?;
    let json: Value = serde_json::from_str(&raw).ok()?;
    let tok = json.get("access_token")?.as_str()?.trim();
    if tok.is_empty() { None } else { Some(tok.to_string()) }
}

pub(super) fn fetch_gemini_models(configs: &HashMap<String, ProviderConfig>) -> Result<Vec<ModelEntry>, String> {
    let mut entries = Vec::new();
    let key = resolve_key("gemini", "GEMINI_API_KEY", configs);
    let oauth = if key.is_empty() { gemini_oauth_token() } else { None };
    if (!key.is_empty() || oauth.is_some()) && !is_provider_disabled("gemini", configs) {
        let resp = if !key.is_empty() {
            let url = format!("https://generativelanguage.googleapis.com/v1beta/models?key={key}");
            http_agent(10).get(&url).call()
        } else {
            let tok = oauth.unwrap_or_default();
            http_agent(10)
                .get("https://generativelanguage.googleapis.com/v1beta/models")
                .set("Authorization", &format!("Bearer {tok}"))
                .call()
        };
        if let Ok(resp) = resp
            && let Ok(text) = resp.into_string()
            && let Ok(json) = serde_json::from_str::<Value>(&text)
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
                    let ctx_limit = extract_context_limit(item, "gemini", &id);
                    entries.push(ModelEntry { id, name: display, brand: "gemini", provider: "gemini", enabled: true, is_new: false, context_limit: ctx_limit });
                }
            }
        }
    }
    if !is_provider_disabled("anthropic", configs) {
        entries.extend(fetch_anthropic_models(configs));
    }
    if !is_provider_disabled("openai", configs) {
        entries.extend(fetch_openai_compat_models("openai", "openai", "OPENAI_API_KEY", "https://api.openai.com/v1", true, configs));
    }
    if !is_provider_disabled("deepseek", configs) {
        entries.extend(fetch_openai_compat_models("deepseek", "deepseek", "DEEPSEEK_API_KEY", "https://api.deepseek.com/v1", true, configs));
    }
    if !is_provider_disabled("openrouter", configs) {
        entries.extend(fetch_openai_compat_models("openrouter", "openrouter", "OPENROUTER_API_KEY", "https://openrouter.ai/api/v1", true, configs));
    }
    if !is_provider_disabled("groq", configs) {
        entries.extend(fetch_openai_compat_models("groq", "groq", "GROQ_API_KEY", "https://api.groq.com/openai/v1", true, configs));
    }
    if !is_provider_disabled("xai", configs) {
        entries.extend(fetch_openai_compat_models("xai", "xai", "XAI_API_KEY", "https://api.x.ai/v1", true, configs));
    }
    if !is_provider_disabled("ollama", configs) {
        entries.extend(fetch_openai_compat_models("ollama", "ollama", "OLLAMA_API_KEY", "http://localhost:11434/v1", false, configs));
    }
    if configs.contains_key("custom") && !is_provider_disabled("custom", configs) {
        entries.extend(fetch_openai_compat_models("custom", "custom", "CUSTOM_API_KEY", "http://localhost:8000/v1", false, configs));
    }
    if entries.is_empty() {
        return Err("Configure a provider in Account or start Ollama".into());
    }
    entries.push(ModelEntry { id: "orchestrator".into(), name: "Orchestrator".into(), brand: "none", provider: "gemini", enabled: true, is_new: true, context_limit: 1_048_576 });
    Ok(entries)
}

pub(super) fn discover_skills() -> Vec<(String, String, PathBuf)> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from) else {
        return out;
    };
    let roots = [
        home.join(".rscode").join("skills"),
        home.join(".gemini").join("config").join("skills"),
        home.join(".agents").join("skills"),
    ];
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for entry in entries.filter_map(|e| e.ok()) {
            let dir = entry.path();
            let skill_md = dir.join("SKILL.md");
            if !skill_md.is_file() {
                continue;
            }
            let slug = dir.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            if slug.is_empty() || !seen.insert(slug.clone()) {
                continue;
            }
            let raw = std::fs::read_to_string(&skill_md).unwrap_or_default();
            let desc = raw
                .lines()
                .find_map(|l| l.trim().strip_prefix("description:").map(|s| s.trim().trim_matches('"').to_string()))
                .or_else(|| raw.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("---")).map(String::from))
                .unwrap_or_else(|| "Custom skill".into());
            let short_desc: String = desc.chars().take(120).collect();
            out.push((slug, short_desc, skill_md));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub(super) fn call_openai_compat_stream(
    provider: &str,
    model_id: &str,
    prompt: &str,
    configs: &HashMap<String, ProviderConfig>,
    cancel: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    progress: &std::sync::Arc<std::sync::Mutex<LiveAgentProgress>>,
) -> Result<String, String> {
    let (env_key, default_url, require_key) = match provider {
        "openai" => ("OPENAI_API_KEY", "https://api.openai.com/v1", true),
        "deepseek" => ("DEEPSEEK_API_KEY", "https://api.deepseek.com/v1", true),
        "openrouter" => ("OPENROUTER_API_KEY", "https://openrouter.ai/api/v1", true),
        "groq" => ("GROQ_API_KEY", "https://api.groq.com/openai/v1", true),
        "xai" => ("XAI_API_KEY", "https://api.x.ai/v1", true),
        "ollama" => ("OLLAMA_API_KEY", "http://localhost:11434/v1", false),
        "custom" => ("CUSTOM_API_KEY", "http://localhost:8000/v1", false),
        _ => return call_provider_generate(provider, model_id, prompt, configs),
    };
    let key = resolve_key(provider, env_key, configs);
    if require_key && key.is_empty() {
        return Err(format!("Configure {env_key} in Agent Settings"));
    }
    let base = resolve_url(provider, default_url, configs);
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    let body = json!({
        "model": model_id,
        "stream": true,
        "messages": [{ "role": "user", "content": prompt }],
    })
    .to_string();
    let mut req = http_agent(120)
        .post(&url)
        .set("Content-Type", "application/json");
    if !key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    let resp = req.send_string(&body).map_err(ureq_err_to_string)?;
    let mut full = String::new();
    {
        use std::io::BufRead;
        let reader = std::io::BufReader::new(resp.into_reader());
        for line in reader.lines().map_while(Result::ok) {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("Cancelled by user.".into());
            }
            let Some(data) = line.strip_prefix("data: ") else { continue };
            let trimmed = data.trim();
            if trimmed == "[DONE]" {
                break;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed)
                && let Some(delta) = val.pointer("/choices/0/delta/content").and_then(|v| v.as_str())
            {
                full.push_str(delta);
                if !full.trim_start().starts_with('<')
                    && let Ok(mut pg) = progress.lock()
                {
                    pg.streaming_text = full.clone();
                }
            }
        }
    }
    if full.is_empty() {
        call_provider_generate(provider, model_id, prompt, configs)
    } else {
        Ok(full)
    }
}

pub(super) fn call_provider_generate(provider: &str, model_id: &str, prompt: &str, configs: &HashMap<String, ProviderConfig>) -> Result<String, String> {
    if provider == "gemini" {
        return call_gemini_generate(model_id, prompt, configs);
    }
    if provider == "anthropic" {
        let key = resolve_key("anthropic", "ANTHROPIC_API_KEY", configs);
        if key.is_empty() {
            return Err("Configure ANTHROPIC_API_KEY in Agent Settings or environment".to_string());
        }
        let body = json!({ "model": model_id, "max_tokens": 2048, "messages": [{ "role": "user", "content": prompt }] }).to_string();
        let text = http_agent(45)
            .post("https://api.anthropic.com/v1/messages")
            .set("x-api-key", &key)
            .set("anthropic-version", "2023-06-01")
            .set("Content-Type", "application/json")
            .send_string(&body)
            .map_err(ureq_err_to_string)?
            .into_string()
            .map_err(|e| format!("read error: {e}"))?;
        let json: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid JSON: {e}"))?;
        return json.pointer("/content/0/text").and_then(|v| v.as_str()).map(|s| s.to_string()).ok_or_else(|| json.to_string());
    }
    let (env_key, default_url, require_key) = match provider {
        "openai" => ("OPENAI_API_KEY", "https://api.openai.com/v1", true),
        "deepseek" => ("DEEPSEEK_API_KEY", "https://api.deepseek.com/v1", true),
        "openrouter" => ("OPENROUTER_API_KEY", "https://openrouter.ai/api/v1", true),
        "groq" => ("GROQ_API_KEY", "https://api.groq.com/openai/v1", true),
        "xai" => ("XAI_API_KEY", "https://api.x.ai/v1", true),
        "custom" => ("CUSTOM_API_KEY", "http://localhost:8000/v1", false),
        _ => ("OLLAMA_API_KEY", "http://localhost:11434/v1", false),
    };
    let key = resolve_key(provider, env_key, configs);
    if require_key && key.is_empty() {
        return Err(format!("Configure {provider} in Account ({env_key})"));
    }
    let base_url = resolve_url(provider, default_url, configs);
    let url = format!("{base_url}/chat/completions");
    let body = json!({ "model": model_id, "messages": [{ "role": "user", "content": prompt }] }).to_string();
    let mut req = http_agent(45)
        .post(&url)
        .set("Content-Type", "application/json");
    if !key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    let text = req
        .send_string(&body)
        .map_err(ureq_err_to_string)?
        .into_string()
        .map_err(|e| format!("read error: {e}"))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid JSON: {e}"))?;
    json.pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| json.pointer("/error/message").and_then(|v| v.as_str()).unwrap_or("Empty response").to_string())
}

pub(super) fn call_gemini_generate(model_id: &str, prompt: &str, configs: &HashMap<String, ProviderConfig>) -> Result<String, String> {
    let key = resolve_key("gemini", "GEMINI_API_KEY", configs);
    let oauth = if key.is_empty() { gemini_oauth_token() } else { None };
    if key.is_empty() && oauth.is_none() {
        return Err("Configure Gemini in Account (API key or Sign in with Google).".into());
    }
    let body = json!({ "contents": [{ "parts": [{ "text": prompt }] }] }).to_string();
    let resp = if !key.is_empty() {
        let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{model_id}:generateContent?key={key}");
        http_agent(45)
            .post(&url)
            .set("Content-Type", "application/json")
            .send_string(&body)
    } else {
        let tok = oauth.unwrap_or_default();
        let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{model_id}:generateContent");
        http_agent(45)
            .post(&url)
            .set("Content-Type", "application/json")
            .set("Authorization", &format!("Bearer {tok}"))
            .send_string(&body)
    }
    .map_err(ureq_err_to_string)?;
    let text = resp.into_string().map_err(|e| format!("read error: {e}"))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid JSON: {e}"))?;
    if let Some(err) = json.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()) {
        return Err(err.to_string());
    }
    let text = json
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Empty response from Gemini.".to_string())?;
    Ok(text.to_string())
}

