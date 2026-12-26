use super::*;
pub(super) fn resolve_bare_path(token: &str) -> Option<String> {
    let trimmed = token.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ';' | '?' | '!' | '.'));
    if trimmed.is_empty() || trimmed.contains("://") {
        return None;
    }
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok()?;
        format!("{home}\\{rest}")
    } else {
        let b = trimmed.as_bytes();
        let is_win_abs = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
        if !is_win_abs {
            return None;
        }
        trimmed.to_string()
    };
    let p = std::path::Path::new(&expanded);
    if p.exists() { Some(expanded) } else { None }
}

/// Expands `@file:<path>`, `@folder:<path>`, and bare local paths into actual text context.
pub(super) fn expand_context_tokens(prompt: &str) -> String {
    let mut extras = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for token in prompt.split_whitespace() {
        if let Some(p) = token.strip_prefix("@file:") {
            let p = p.trim();
            if seen.insert(p.to_ascii_lowercase()) && let Ok(content) = std::fs::read_to_string(p) {
                let snippet: String = content.chars().take(16_000).collect();
                extras.push(format!("\n\n--- FILE: {p} ---\n{snippet}"));
            }
        } else if let Some(p) = token.strip_prefix("@folder:") {
            let p = p.trim();
            if seen.insert(p.to_ascii_lowercase()) && let Ok(entries) = std::fs::read_dir(p) {
                let names: Vec<String> = entries
                    .filter_map(|e| e.ok())
                    .take(100)
                    .map(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { format!("[DIR] {name}") } else { name }
                    })
                    .collect();
                extras.push(format!("\n\n--- DIRECTORY LISTING: {p} ---\n{}", names.join("\n")));
            }
        } else if let Some(candidate) = resolve_bare_path(token) {
            if !seen.insert(candidate.to_ascii_lowercase()) {
                continue;
            }
            let path = std::path::Path::new(&candidate);
            if path.is_dir() {
                if let Ok(entries) = std::fs::read_dir(path) {
                    let names: Vec<String> = entries
                        .filter_map(|e| e.ok())
                        .take(100)
                        .map(|e| {
                            let name = e.file_name().to_string_lossy().into_owned();
                            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { format!("[DIR] {name}") } else { name }
                        })
                        .collect();
                    extras.push(format!("\n\n--- DIRECTORY LISTING: {candidate} ---\n{}", names.join("\n")));
                }
            } else if path.is_file() && let Ok(content) = std::fs::read_to_string(path) {
                let snippet: String = content.chars().take(16_000).collect();
                extras.push(format!("\n\n--- FILE: {candidate} ---\n{snippet}"));
            }
        }
    }
    if extras.is_empty() { prompt.to_string() } else { format!("{prompt}{}", extras.join("")) }
}

pub(super) fn is_known_file_ext(token: &str) -> bool {
    if token.is_empty() || token.contains('\n') || token.contains("://") {
        return false;
    }
    if std::path::Path::new(token).is_file() {
        return true;
    }
    let filename = token.rsplit(['/', '\\']).next().unwrap_or(token);
    let Some((stem, ext)) = filename.rsplit_once('.') else {
        return false;
    };
    if stem.is_empty() || stem.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    if ext.is_empty() || ext.len() > 6 {
        return false;
    }
    let first = ext.as_bytes()[0];
    if !first.is_ascii_alphabetic() || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    let lower = ext.to_ascii_lowercase();
    !matches!(lower.as_str(), "s" | "ms" | "m" | "k" | "x" | "v")
}

pub(super) fn is_dir_like_path(token: &str) -> bool {
    if token.contains("://") {
        return false;
    }
    let body = token.strip_prefix("~/").unwrap_or(token);
    if body.chars().any(|c| matches!(c, '*' | '~' | '=' | ',' | ';' | '?' | '!' | '\'' | '"')) {
        return false;
    }
    let has_drive = token.len() >= 3
        && token.as_bytes()[0].is_ascii_alphabetic()
        && token.as_bytes()[1] == b':'
        && (token.as_bytes()[2] == b'\\' || token.as_bytes()[2] == b'/');
    if has_drive {
        return !is_known_file_ext(token);
    }
    let has_sep = token.contains('/') || token.contains('\\');
    if !has_sep {
        return false;
    }
    let segs = token.split(['/', '\\']).filter(|s| !s.is_empty()).count();
    if segs < 2 {
        return false;
    }
    if token.contains('\\') {
        return token.ends_with('\\') || !is_known_file_ext(token);
    }
    let first_seg = token.split('/').next().unwrap_or("");
    let known_root = matches!(
        first_seg,
        "src" | "crates" | "native" | "upstream" | "port" | "docs" | "packages" | "apps"
            | "lib" | "bin" | "tests" | "target" | "node_modules" | ".git" | ".rscode"
            | "assets" | "config" | "scripts"
    );
    let looks_like_path = token.starts_with('/')
        || token.starts_with("./")
        || token.starts_with("../")
        || token.starts_with("~/")
        || token.ends_with('/')
        || known_root
        || std::path::Path::new(token).exists();
    looks_like_path && (token.ends_with('/') || !is_known_file_ext(token))
}

pub(super) fn codicon_for_file(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".rs")
        || lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".js")
        || lower.ends_with(".jsx")
        || lower.ends_with(".py")
        || lower.ends_with(".html")
        || lower.ends_with(".css")
        || lower.ends_with(".scss")
        || lower.ends_with(".c")
        || lower.ends_with(".cpp")
        || lower.ends_with(".h")
        || lower.ends_with(".hpp")
        || lower.ends_with(".go")
        || lower.ends_with(".java")
        || lower.ends_with(".ps1")
        || lower.ends_with(".sh")
        || lower.ends_with(".sql")
    {
        "file-code"
    } else if lower.ends_with(".json") || lower.ends_with(".toml") || lower.ends_with(".yml") || lower.ends_with(".yaml") {
        "json"
    } else if lower.ends_with(".md") {
        "markdown"
    } else if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".gif")
        || lower.ends_with(".webp")
        || lower.ends_with(".svg")
    {
        "file-media"
    } else if lower.ends_with(".zip")
        || lower.ends_with(".7z")
        || lower.ends_with(".rar")
        || lower.ends_with(".tar")
        || lower.ends_with(".gz")
    {
        "file-zip"
    } else if lower.ends_with(".exe") || lower.ends_with(".dll") || lower.ends_with(".msi") {
        "file-binary"
    } else {
        "file"
    }
}

pub(super) fn collect_conversation_file_paths(messages: &[ChatMessage]) -> (HashMap<String, String>, u64) {
    use std::hash::{Hash, Hasher};
    let mut map: HashMap<String, String> = HashMap::new();
    for msg in messages {
        let mut rest = msg.text.as_str();
        while let Some(pos) = rest.find("](file:///") {
            let after = &rest[pos + 10..];
            if let Some(end) = after.find(')') {
                let decoded = after[..end].replace("%20", " ").replace('\\', "/");
                if let Some(name) = decoded.rsplit('/').next() {
                    if !name.is_empty() {
                        map.insert(name.to_ascii_lowercase(), decoded);
                    }
                }
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
    }
    let mut keys: Vec<(&String, &String)> = map.iter().collect();
    keys.sort_by(|a, b| a.0.cmp(b.0));
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (k, v) in keys {
        k.hash(&mut hasher);
        v.hash(&mut hasher);
    }
    (map, hasher.finish())
}

pub(super) fn resolve_agent_file_uri(raw: &str, known_files: &HashMap<String, String>) -> String {
    let normalized = raw.replace('\\', "/");
    let is_abs = normalized.starts_with('/')
        || (normalized.len() >= 2 && normalized.as_bytes()[1] == b':');
    let full = if is_abs {
        normalized
    } else {
        let base = normalized
            .rsplit('/')
            .next()
            .unwrap_or(&normalized)
            .to_ascii_lowercase();
        if let Some(known) = known_files.get(&base) {
            known.clone()
        } else {
            let os_path = normalized.replace('/', "\\");
            let candidates = [
                std::env::current_dir().ok().map(|d| d.join(&os_path)),
                std::env::current_dir().ok().map(|d| d.join("crates/app/src/workbench").join(&os_path)),
                std::env::current_dir().ok().map(|d| d.join("target/debug").join(&os_path)),
                std::env::current_dir().ok().map(|d| d.join("native/crates/app/src/workbench").join(&os_path)),
                std::env::current_dir().ok().map(|d| d.join("native/target/debug").join(&os_path)),
            ];
            let mut found = None;
            for cand in candidates.into_iter().flatten() {
                if cand.exists() {
                    found = Some(cand.to_string_lossy().replace('\\', "/"));
                    break;
                }
            }
            found.unwrap_or(normalized)
        }
    };
    let encoded = full.replace(' ', "%20");
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

pub(super) fn linkify_agent_text(input: &str, known_files: &HashMap<String, String>, known_hash: u64) -> String {
    thread_local! {
        static LINKIFY_CACHE: std::cell::RefCell<HashMap<(String, u64), String>> = std::cell::RefCell::new(HashMap::new());
    }
    let key = (input.to_string(), known_hash);
    if let Some(hit) = LINKIFY_CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let out = linkify_agent_text_uncached(input, known_files);
    LINKIFY_CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() > 512 {
            map.clear();
        }
        map.insert(key, out.clone());
    });
    out
}

pub(super) fn linkify_agent_text_uncached(input: &str, known_files: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(input.len() + 32);
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        // Handle inline code spans: linkify file mentions, keep dirs/code yellow
        if ch == '`' {
            let start = i;
            i += 1;
            let inner_start = i;
            while i < chars.len() && chars[i] != '`' {
                i += 1;
            }
            if i < chars.len() && chars[i] == '`' {
                let inner: String = chars[inner_start..i].iter().collect();
                let trimmed = inner.trim();
                i += 1;
                if !trimmed.is_empty()
                    && !trimmed.contains("://")
                    && !trimmed.contains('\n')
                    && is_known_file_ext(trimmed)
                    && !is_dir_like_path(trimmed)
                {
                    let uri = resolve_agent_file_uri(trimmed, known_files);
                    let display = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
                    out.push_str(&format!("$(seti:{display}) [{display}]({uri})"));
                } else {
                    for c in &chars[start..i] {
                        out.push(*c);
                    }
                }
            } else {
                for c in &chars[start..i] {
                    out.push(*c);
                }
            }
            continue;
        }
        // Preserve existing markdown links [label](url), resolving non-absolute file:/// targets
        if ch == '[' {
            let start = i;
            let mut j = i + 1;
            while j < chars.len() && chars[j] != ']' { j += 1; }
            if j + 1 < chars.len() && chars[j] == ']' && chars[j + 1] == '(' {
                let mut k = j + 2;
                while k < chars.len() && chars[k] != ')' { k += 1; }
                if k < chars.len() && chars[k] == ')' {
                    let label: String = chars[start + 1..j].iter().collect();
                    let url: String = chars[j + 2..k].iter().collect();
                    if let Some(rest) = url.strip_prefix("file:///") {
                        let resolved_uri = resolve_agent_file_uri(rest, known_files);
                        out.push_str(&format!("[{label}]({resolved_uri})"));
                    } else {
                        for c in &chars[start..=k] { out.push(*c); }
                    }
                    i = k + 1;
                    continue;
                }
            }
        }
        if ch.is_whitespace() || matches!(ch, '(' | ')' | '[' | ']' | '{' | '}' | '"' | '<' | '>') {
            out.push(ch);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() && !matches!(chars[i], '`' | ')' | ']' | '}' | '"' | '>') {
            i += 1;
        }
        if i == start {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let raw: String = chars[start..i].iter().collect();
        let core = raw.trim_end_matches(|c: char| matches!(c, '.' | ',' | ':' | ';' | '!' | '?'));
        let trail = &raw[core.len()..];
        if !core.is_empty() && !core.contains("://") && is_known_file_ext(core) {
            let uri = resolve_agent_file_uri(core, known_files);
            let display = core.rsplit(['/', '\\']).next().unwrap_or(core);
            out.push_str(&format!("$(seti:{display}) [{core}]({uri}){trail}"));
        } else if !core.is_empty() && is_dir_like_path(core) {
            out.push('`');
            out.push_str(core);
            out.push('`');
            out.push_str(trail);
        } else {
            out.push_str(&raw);
        }
    }
    out
}

/// Splits a message into prose and fenced code blocks (` ```lang ... ``` `).
pub(super) enum MdBlock {
    Text(String),
    Code { lang: String, content: String },
}

pub(super) fn parse_markdown_blocks(input: &str) -> Vec<MdBlock> {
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

