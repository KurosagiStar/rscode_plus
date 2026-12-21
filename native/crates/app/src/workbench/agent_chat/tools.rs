use super::*;
pub(super) fn expand_tilde(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"))
        && let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
    {
        return format!("{home}\\{rest}");
    }
    path.to_string()
}

pub(super) fn extract_tag<'a>(reply: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = reply.find(&open)? + open.len();
    let end = reply[start..].find(&close)?;
    Some(reply[start..start + end].trim())
}

pub(super) fn parse_tool_call(reply: &str) -> Option<(String, Value)> {
    if let Some(open) = reply.find("<mcp_call ")
        && let Some(gt) = reply[open..].find('>')
        && let Some(close) = reply[open + gt + 1..].find("</mcp_call>")
    {
        let attrs = &reply[open + 10..open + gt];
        let body = reply[open + gt + 1..open + gt + 1 + close].trim();
        let attr = |key: &str| {
            let needle = format!("{key}=\"");
            let start = attrs.find(&needle)? + needle.len();
            let end = attrs[start..].find('"')?;
            Some(attrs[start..start + end].to_string())
        };
        if let (Some(server), Some(tool)) = (attr("server"), attr("tool")) {
            let parsed_args = serde_json::from_str::<Value>(body).unwrap_or_else(|_| json!({}));
            return Some(("mcp_call".into(), json!({ "server": server, "tool": tool, "args": parsed_args })));
        }
    }
    if let Some(body) = extract_tag(reply, "list_dir") {
        return Some(("list_dir".into(), json!({ "path": body })));
    }
    if let Some(body) = extract_tag(reply, "read_file") {
        return Some(("read_file".into(), json!({ "path": body })));
    }
    if let Some(body) = extract_tag(reply, "spawn_bg") {
        return Some(("spawn_bg".into(), json!({ "command": body })));
    }
    if let Some(start) = reply.find("<spawn_bg cwd=\"") {
        let after = &reply[start + 15..];
        let cwd_end = after.find("\">")?;
        let cwd = after[..cwd_end].trim().to_string();
        let body_start = start + 15 + cwd_end + 2;
        let body_end = reply[body_start..].find("</spawn_bg>")?;
        let command = reply[body_start..body_start + body_end].trim().to_string();
        return Some(("spawn_bg".into(), json!({ "cwd": cwd, "command": command })));
    }
    if reply.contains("<list_bg/>") || reply.contains("<list_bg />") || extract_tag(reply, "list_bg").is_some() {
        return Some(("list_bg".into(), json!({})));
    }
    if let Some(body) = extract_tag(reply, "read_bg") {
        return Some(("read_bg".into(), json!({ "id": body })));
    }
    if let Some(body) = extract_tag(reply, "kill_bg") {
        return Some(("kill_bg".into(), json!({ "id": body })));
    }
    if let Some(start) = reply.find("<search_files path=\"") {
        let after = &reply[start + 20..];
        let path_end = after.find("\">")?;
        let path = after[..path_end].trim().to_string();
        let body_start = start + 20 + path_end + 2;
        let body_end = reply[body_start..].find("</search_files>")?;
        let query = reply[body_start..body_start + body_end].trim().to_string();
        return Some(("search_files".into(), json!({ "path": path, "query": query })));
    }
    if let Some(body) = extract_tag(reply, "run_command") {
        return Some(("run_command".into(), json!({ "command": body })));
    }
    if let Some(start) = reply.find("<run_command ") {
        let after = &reply[start + 13..];
        let gt = after.find('>')?;
        let attrs = &after[..gt];
        let body_start = start + 13 + gt + 1;
        let body_end = reply[body_start..].find("</run_command>")?;
        let command = reply[body_start..body_start + body_end].trim().to_string();
        let read_attr = |name: &str| -> String {
            let pat = format!("{name}=\"");
            attrs.find(&pat).and_then(|i| {
                let rest = &attrs[i + pat.len()..];
                rest.find('"').map(|e| rest[..e].trim().to_string())
            }).unwrap_or_default()
        };
        let cwd = read_attr("cwd");
        let desc = read_attr("desc");
        return Some(("run_command".into(), json!({ "cwd": cwd, "desc": desc, "command": command })));
    }
    if let Some(start) = reply.find("<edit_file path=\"") {
        let after = &reply[start + 17..];
        let path_end = after.find("\">")?;
        let path = after[..path_end].trim().to_string();
        let body_start = start + 17 + path_end + 2;
        let body_end = reply[body_start..].find("</edit_file>")?;
        let body = &reply[body_start..body_start + body_end];
        let find = extract_tag(body, "find")?;
        let replace = extract_tag(body, "replace")?;
        return Some(("edit_file".into(), json!({ "path": path, "find": find, "replace": replace })));
    }
    if let Some(start) = reply.find("<write_file path=\"") {
        let after = &reply[start + 18..];
        let path_end = after.find("\">")?;
        let path = after[..path_end].trim().to_string();
        let body_start = start + 18 + path_end + 2;
        let body_end = reply[body_start..].find("</write_file>")?;
        let content = reply[body_start..body_start + body_end].to_string();
        return Some(("write_file".into(), json!({ "path": path, "content": content })));
    }
    if reply.contains("DSML")
        && let Some(inv) = reply.find("invoke name=\"")
    {
        let after = &reply[inv + 13..];
        let name_end = after.find('"')?;
        let name = after[..name_end].trim().to_string();
        let gt = after[name_end..].find('>')?;
        let payload_start = inv + 13 + name_end + gt + 1;
        let payload_end = reply[payload_start..].find("</")?;
        let mut body = reply[payload_start..payload_start + payload_end].trim();
        if let Some(last_gt) = body.rfind('>') && body.contains("parameter") {
            body = body[last_gt + 1..].trim();
        }
        return match name.as_str() {
            "list_dir" => Some(("list_dir".into(), json!({ "path": body }))),
            "read_file" => Some(("read_file".into(), json!({ "path": body }))),
            "run_command" => Some(("run_command".into(), json!({ "command": body }))),
            "search_files" => Some(("search_files".into(), json!({ "path": ".", "query": body }))),
            _ => None,
        };
    }
    let start = reply.find("<tool name=\"")?;
    let after_name = &reply[start + 12..];
    let name_end = after_name.find("\">")?;
    let name = after_name[..name_end].trim().to_string();
    let body_start = start + 12 + name_end + 2;
    let body_end = reply[body_start..].find("</tool>")?;
    let json_str = reply[body_start..body_start + body_end].trim();
    let args = serde_json::from_str::<Value>(json_str).ok()?;
    Some((name, args))
}

pub(super) fn count_line_diff(before: &str, after: &str) -> (usize, usize) {
    let old_lines: Vec<&str> = before.lines().collect();
    let new_lines: Vec<&str> = after.lines().collect();
    let mut old_counts: HashMap<&str, usize> = HashMap::new();
    for l in &old_lines { *old_counts.entry(*l).or_insert(0) += 1; }
    let mut added = 0usize;
    for l in &new_lines {
        if let Some(c) = old_counts.get_mut(*l) && *c > 0 {
            *c -= 1;
        } else {
            added += 1;
        }
    }
    let removed: usize = old_counts.values().sum();
    (added, removed)
}

pub(super) struct BgTask {
    pid: u32,
    cmd: String,
    child: std::process::Child,
    log_path: PathBuf,
}

pub(super) fn bg_tasks() -> &'static std::sync::Mutex<HashMap<u32, BgTask>> {
    static TASKS: std::sync::OnceLock<std::sync::Mutex<HashMap<u32, BgTask>>> = std::sync::OnceLock::new();
    TASKS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

static NEXT_BG_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

pub(super) fn search_files_recursive(dir: &std::path::Path, query_lc: &str, visited: &mut usize, hits: &mut Vec<String>) {
    if *visited >= 400 || hits.len() >= 60 { return; }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.filter_map(|e| e.ok()) {
        if *visited >= 400 || hits.len() >= 60 { return; }
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if matches!(name.as_str(), ".git" | "target" | "node_modules" | "dist" | "build") { continue; }
            search_files_recursive(&p, query_lc, visited, hits);
        } else if p.is_file() {
            *visited += 1;
            if let Ok(content) = std::fs::read_to_string(&p) {
                for (ln, line) in content.lines().enumerate() {
                    if line.to_ascii_lowercase().contains(query_lc) {
                        let snippet: String = line.trim().chars().take(120).collect();
                        hits.push(format!("{}:{}: {}", p.display(), ln + 1, snippet));
                        if hits.len() >= 60 { return; }
                    }
                }
            }
        }
    }
}

pub(super) fn collapse_consecutive_steps(steps: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in steps {
        if let Some(last) = out.last_mut() {
            if last == s {
                *last = format!("{s} (x2)");
                continue;
            } else if let Some(prefix) = last.strip_prefix(&format!("{s} (x"))
                && let Some(num) = prefix.strip_suffix(')')
                && let Ok(n) = num.parse::<usize>()
            {
                *last = format!("{s} (x{})", n + 1);
                continue;
            }
        }
        out.push(s.clone());
    }
    out
}

pub(super) fn format_unix_timestamp_tooltip(ts: u64) -> String {
    let days = (ts / 86400) as i64;
    let tod = ts % 86400;
    let hh = tod / 3600;
    let mm = (tod % 3600) / 60;
    let ss = tod % 60;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm)
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02} UTC")
}

pub(super) fn describe_shell_command(cmd: &str) -> (String, String) {
    let lower = cmd.to_ascii_lowercase();
    let target = cmd
        .split([' ', '"', '\'', ';', ',', '|', '(', ')'])
        .filter_map(|tok| {
            if tok.contains('[') || tok.contains(']') || tok.contains('$') {
                return None;
            }
            let trimmed = tok.trim_end_matches(['\\', '/', ':']);
            let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
            let bl = base.to_ascii_lowercase();
            let is_dotnet_or_prop = bl.starts_with("system.")
                || bl.starts_with("io.")
                || bl.ends_with(".file")
                || bl.ends_with(".length")
                || bl.ends_with(".fullname")
                || bl.ends_with(".name")
                || bl.ends_with(".count")
                || bl.ends_with(".tostring")
                || bl.ends_with(".exists")
                || bl.ends_with(".value")
                || bl.ends_with(".hash");
            if base.contains('.')
                && base.len() >= 3
                && base.len() <= 32
                && !base.starts_with('.')
                && !base.ends_with('.')
                && !bl.starts_with("http")
                && !is_dotnet_or_prop
            {
                Some(base.to_string())
            } else {
                None
            }
        })
        .next();
    let with_target = |verb_ing: &str, verb_ed: &str, fallback_ing: &str, fallback_ed: &str| {
        if let Some(t) = &target {
            (format!("{verb_ing} {t}"), format!("{verb_ed} {t}"))
        } else {
            (fallback_ing.to_string(), fallback_ed.to_string())
        }
    };
    if lower.contains("get-filehash") || lower.contains("sha256") || lower.contains("certutil") {
        with_target("Hashing", "Hashed", "Hashing files", "Hashed files")
    } else if lower.contains("get-content") || lower.contains("readallbytes") || lower.contains("readalltext") || lower.contains("filestream") || lower.starts_with("cat ") || lower.starts_with("type ") {
        with_target("Reading", "Read", "Reading file", "Read file")
    } else if lower.contains("get-item") {
        with_target("Inspecting", "Inspected", "Inspecting file", "Inspected file")
    } else if lower.contains("get-childitem") || lower.starts_with("dir ") || lower.starts_with("ls ") {
        ("Listing directory".into(), "Listed directory".into())
    } else if lower.contains("select-string") || lower.starts_with("rg ") || lower.starts_with("grep ") || lower.contains("findstr") {
        ("Searching files".into(), "Searched files".into())
    } else if lower.contains("cargo build") || lower.contains("cargo check") {
        ("Compiling project".into(), "Compiled project".into())
    } else if lower.contains("cargo test") || lower.contains("npm test") || lower.contains("pytest") {
        ("Running tests".into(), "Ran tests".into())
    } else if lower.contains("git status") {
        ("Checking git status".into(), "Checked git status".into())
    } else if lower.contains("git diff") {
        ("Inspecting git diff".into(), "Inspected git diff".into())
    } else if lower.contains("git commit") {
        ("Committing changes".into(), "Committed changes".into())
    } else if lower.contains("git push") {
        ("Pushing to remote".into(), "Pushed to remote".into())
    } else if lower.contains("npm install") || lower.contains("pnpm install") || lower.contains("pip install") {
        ("Installing dependencies".into(), "Installed dependencies".into())
    } else if lower.contains("[system.io.file]") || lower.contains("[io.file]") || lower.contains("test-path") || lower.contains("measure-object") || lower.contains(".length") || lower.contains("select-object") || lower.contains("foreach") {
        with_target("Inspecting", "Inspected", "Inspecting files", "Inspected files")
    } else if lower.contains("get-date") {
        ("Checking system time".into(), "Checked system time".into())
    } else if lower.contains("psversiontable") {
        ("Checking PowerShell version".into(), "Checked PowerShell version".into())
    } else if lower.contains("get-location") || lower.trim() == "pwd" {
        ("Checking working directory".into(), "Checked working directory".into())
    } else {
        let first_tok = cmd
            .split_whitespace()
            .find(|t| !t.starts_with('$') && *t != "=" && !t.starts_with('@'))
            .unwrap_or("");
        match first_tok.to_ascii_lowercase().as_str() {
            "git" | "cargo" | "npm" | "python" | "node" => {
                let seg = cmd.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
                (format!("Running {seg}"), format!("Ran {seg}"))
            }
            "gh" => {
                let seg = cmd.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
                (format!("Running {seg}"), format!("Ran {seg}"))
            }
            _ => {
                if let Some(t) = &target {
                    (format!("Inspecting {t}"), format!("Inspected {t}"))
                } else if !first_tok.is_empty() && first_tok.len() <= 24 {
                    (format!("Running {first_tok}"), format!("Ran {first_tok}"))
                } else {
                    ("Processing task".into(), "Processed task".into())
                }
            }
        }
    }
}

pub(super) fn execute_agent_tool(
    name: &str,
    args: &Value,
    permission_mode: &mut usize,
    approval_gate: &ApprovalGate,
    cancel_flag: &std::sync::atomic::AtomicBool,
    file_changes: &mut Vec<FileChange>,
) -> (String, String) {
    match name {
        "list_dir" => {
            let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let path = expand_tilde(raw);
            match std::fs::read_dir(&path) {
                Ok(entries) => {
                    let mut names: Vec<String> = entries
                        .filter_map(|e| e.ok())
                        .take(150)
                        .map(|e| {
                            let n = e.file_name().to_string_lossy().into_owned();
                            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { format!("[DIR] {n}") } else { n }
                        })
                        .collect();
                    names.sort();
                    let body = if names.is_empty() { "(empty directory)".into() } else { names.join("\n") };
                    let short_name = std::path::Path::new(&path).file_name().and_then(|n| n.to_str()).unwrap_or(&path);
                    (body, format!("Listed {short_name}"))
                }
                Err(e) => (format!("Error listing {path}: {e}"), format!("Failed to list {path}")),
            }
        }
        "read_file" => {
            let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let path = expand_tilde(raw);
            match std::fs::read_to_string(&path) {
                Ok(content) => {
                    let snippet: String = content.chars().take(16_000).collect();
                    let short_name = std::path::Path::new(&path).file_name().and_then(|n| n.to_str()).unwrap_or(&path);
                    (snippet, format!("Analyzed {short_name}"))
                }
                Err(e) => (format!("Error reading {path}: {e}"), format!("Failed to read {path}")),
            }
        }
        "edit_file" => {
            let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let find = args.get("find").and_then(|v| v.as_str()).unwrap_or("");
            let replace = args.get("replace").and_then(|v| v.as_str()).unwrap_or("");
            let path = expand_tilde(raw);
            if needs_approval(*permission_mode, "edit_file", false) {
                let short_name = std::path::Path::new(&path).file_name().and_then(|n| n.to_str()).unwrap_or(&path);
                let req = ApprovalRequest {
                    tool_name: "edit_file".into(),
                    title: format!("Edit {short_name}"),
                    detail: path.clone(),
                };
                match approval_gate.request(req, cancel_flag) {
                    ApprovalDecision::AlwaysTurbo => *permission_mode = 2,
                    ApprovalDecision::AllowOnce => {}
                    ApprovalDecision::Deny => {
                        return ("Denied by user.".into(), format!("Denied: edit {short_name}"));
                    }
                }
            }
            let p = std::path::Path::new(&path);
            let Ok(before) = std::fs::read_to_string(p) else {
                return (format!("Error: could not read {path}"), format!("Failed to edit {path}"));
            };
            if find.is_empty() || !before.contains(find) {
                return (format!("Error: target text not found in {path}"), format!("Target not found in {path}"));
            }
            let after = before.replacen(find, replace, 1);
            match std::fs::write(p, &after) {
                Ok(()) => {
                    let (added, removed) = count_line_diff(&before, &after);
                    file_changes.push(FileChange { path: path.clone(), added, removed, before: Some(before) });
                    let short_name = p.file_name().and_then(|n| n.to_str()).unwrap_or(&path);
                    ("OK".into(), format!("Edited {short_name} (+{added} -{removed})"))
                }
                Err(e) => (format!("Error writing {path}: {e}"), format!("Failed to edit {path}")),
            }
        }
        "write_file" => {
            let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let path = expand_tilde(raw);
            if needs_approval(*permission_mode, "write_file", false) {
                let short_name = std::path::Path::new(&path).file_name().and_then(|n| n.to_str()).unwrap_or(&path);
                let req = ApprovalRequest {
                    tool_name: "write_file".into(),
                    title: format!("Write {short_name}"),
                    detail: path.clone(),
                };
                match approval_gate.request(req, cancel_flag) {
                    ApprovalDecision::AlwaysTurbo => *permission_mode = 2,
                    ApprovalDecision::AllowOnce => {}
                    ApprovalDecision::Deny => {
                        return ("Denied by user.".into(), format!("Denied: write {short_name}"));
                    }
                }
            }
            let p = std::path::Path::new(&path);
            let before = std::fs::read_to_string(p).ok();
            if let Some(parent) = p.parent() && !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::write(p, content) {
                Ok(()) => {
                    let (added, removed) = count_line_diff(before.as_deref().unwrap_or(""), content);
                    file_changes.push(FileChange { path: path.clone(), added, removed, before });
                    let short_name = std::path::Path::new(&path).file_name().and_then(|n| n.to_str()).unwrap_or(&path);
                    ("OK".into(), format!("Edited {short_name} (+{added} -{removed})"))
                }
                Err(e) => (format!("Error writing {path}: {e}"), format!("Failed to write {path}")),
            }
        }
        "run_command" => {
            let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let short_cmd: String = cmd.chars().take(60).collect();
            let lower_cmd = cmd.to_ascii_lowercase();
            let is_mutating = lower_cmd.contains("git push")
                || lower_cmd.contains("git reset")
                || lower_cmd.contains("rm ")
                || lower_cmd.contains("del ")
                || lower_cmd.contains("remove-item")
                || lower_cmd.contains("rmdir");
            if needs_approval(*permission_mode, "run_command", is_mutating) {
                let req = ApprovalRequest {
                    tool_name: "run_command".into(),
                    title: "Run command".into(),
                    detail: cmd.to_string(),
                };
                match approval_gate.request(req, cancel_flag) {
                    ApprovalDecision::AlwaysTurbo => *permission_mode = 2,
                    ApprovalDecision::AllowOnce => {}
                    ApprovalDecision::Deny => {
                        return ("Denied by user.".into(), format!("Denied: {short_cmd}"));
                    }
                }
            }
            let mut proc_cmd = hidden_cmd("powershell");
            proc_cmd.env("GIT_TERMINAL_PROMPT", "0");
            if let Some(cwd_raw) = args.get("cwd").and_then(|v| v.as_str()) {
                let cwd = expand_tilde(cwd_raw.trim());
                if !cwd.is_empty() && std::path::Path::new(&cwd).is_dir() {
                    proc_cmd.current_dir(&cwd);
                }
            }
            match proc_cmd.args(["-NoProfile", "-Command", cmd]).output() {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let combined = if stderr.trim().is_empty() {
                        stdout.to_string()
                    } else if stdout.trim().is_empty() {
                        stderr.to_string()
                    } else {
                        format!("{stdout}\n{stderr}")
                    };
                    let snippet: String = combined.chars().take(8_000).collect();
                    let body = if snippet.trim().is_empty() { "(no output)".into() } else { snippet };
                    let step_label = if let Some(d) = args.get("desc").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                        format!("Ran {d}")
                    } else if lower_cmd.contains("get-process") {
                        "Checked processes".into()
                    } else {
                        describe_shell_command(cmd).1
                    };
                    (body, step_label)
                }
                Err(e) => (format!("Error running command: {e}"), format!("Failed: {short_cmd}")),
            }
        }
        "spawn_bg" => {
            let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let short_cmd: String = cmd.chars().take(50).collect();
            let id = NEXT_BG_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let log_path = std::env::temp_dir().join(format!("rscode_bg_{id}.log"));
            let Ok(log_file) = std::fs::File::create(&log_path) else {
                return ("Failed to create log file".into(), format!("Failed bg: {short_cmd}"));
            };
            let log_err = log_file.try_clone().unwrap_or_else(|_| std::fs::File::create(&log_path).expect("log"));
            let mut proc_cmd = hidden_cmd("powershell");
            proc_cmd.env("GIT_TERMINAL_PROMPT", "0");
            if let Some(cwd_raw) = args.get("cwd").and_then(|v| v.as_str()) {
                let cwd = expand_tilde(cwd_raw.trim());
                if !cwd.is_empty() && std::path::Path::new(&cwd).is_dir() {
                    proc_cmd.current_dir(&cwd);
                }
            }
            match proc_cmd
                .args(["-NoProfile", "-Command", cmd])
                .stdout(std::process::Stdio::from(log_file))
                .stderr(std::process::Stdio::from(log_err))
                .spawn()
            {
                Ok(child) => {
                    let pid = child.id();
                    if let Ok(mut map) = bg_tasks().lock() {
                        map.insert(id, BgTask { pid, cmd: cmd.to_string(), child, log_path: log_path.clone() });
                    }
                    (format!("Started bg task #{id} (PID {pid}), log: {}", log_path.display()), format!("Started bg #{id}: {short_cmd}"))
                }
                Err(e) => (format!("Error spawning bg task: {e}"), format!("Failed bg: {short_cmd}")),
            }
        }
        "list_bg" => {
            let mut lines = Vec::new();
            if let Ok(mut map) = bg_tasks().lock() {
                let mut ids: Vec<u32> = map.keys().copied().collect();
                ids.sort();
                for id in ids {
                    if let Some(t) = map.get_mut(&id) {
                        let status = match t.child.try_wait() {
                            Ok(Some(es)) => format!("exited {}", es.code().unwrap_or(-1)),
                            Ok(None) => "running".into(),
                            Err(_) => "unknown".into(),
                        };
                        let sc: String = t.cmd.chars().take(60).collect();
                        lines.push(format!("#{id} PID={} [{status}] {sc}", t.pid));
                    }
                }
            }
            let body = if lines.is_empty() { "(no background tasks)".into() } else { lines.join("\n") };
            (body, "Listed background tasks".into())
        }
        "read_bg" => {
            let raw = args.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().trim_start_matches('#');
            let Ok(id) = raw.parse::<u32>() else {
                return (format!("Invalid task id: {raw}"), format!("Invalid bg id: {raw}"));
            };
            let (status, log_path) = if let Ok(mut map) = bg_tasks().lock() {
                if let Some(t) = map.get_mut(&id) {
                    let st = match t.child.try_wait() {
                        Ok(Some(es)) => format!("exited {}", es.code().unwrap_or(-1)),
                        Ok(None) => "running".into(),
                        Err(_) => "unknown".into(),
                    };
                    (st, Some(t.log_path.clone()))
                } else {
                    ("not found".into(), None)
                }
            } else {
                ("error".into(), None)
            };
            let tail = log_path
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|s| {
                    let chars: Vec<char> = s.chars().collect();
                    let start = chars.len().saturating_sub(8_000);
                    chars[start..].iter().collect::<String>()
                })
                .unwrap_or_default();
            let body = if tail.trim().is_empty() { format!("Status: {status}\n(no output yet)") } else { format!("Status: {status}\n\n{tail}") };
            (body, format!("Read bg #{id}"))
        }
        "mcp_call" => {
            let server = args.get("server").and_then(|v| v.as_str()).unwrap_or("");
            let tool = args.get("tool").and_then(|v| v.as_str()).unwrap_or("");
            let tool_args = args.get("args").cloned().unwrap_or_else(|| json!({}));
            let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) else {
                return ("Error: home dir not found".into(), format!("MCP {server}.{tool} failed"));
            };
            let mcp_path = PathBuf::from(home).join(".rscode").join("mcp.json");
            let Ok(raw) = std::fs::read_to_string(&mcp_path) else {
                return ("Error: ~/.rscode/mcp.json not found".into(), format!("MCP {server}.{tool} failed"));
            };
            let Ok(cfg) = serde_json::from_str::<Value>(&raw) else {
                return ("Error: invalid JSON in ~/.rscode/mcp.json".into(), format!("MCP {server}.{tool} failed"));
            };
            let Some(srv) = cfg.get("mcpServers").and_then(|m| m.get(server)) else {
                return (format!("Error: MCP server '{server}' not found in mcp.json"), format!("MCP {server} missing"));
            };
            let cmd = srv.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let cmd_args: Vec<String> = srv
                .get("args")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            if cmd.is_empty() {
                return (format!("Error: MCP server '{server}' has no command"), format!("MCP {server} invalid"));
            }
            let mut proc_cmd = hidden_cmd(cmd);
            proc_cmd.args(&cmd_args).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
            let Ok(mut child) = proc_cmd.spawn() else {
                return (format!("Error: failed to spawn MCP server '{server}' ({cmd})"), format!("MCP {server} spawn failed"));
            };
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let init_req = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"rscode","version":"1.0"}}});
                let call_req = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool,"arguments":tool_args}});
                let _ = writeln!(stdin, "{init_req}");
                let _ = writeln!(stdin, "{call_req}");
            }
            match child.wait_with_output() {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let snippet: String = stdout.chars().take(8_000).collect();
                    let body = if snippet.trim().is_empty() { String::from_utf8_lossy(&out.stderr).chars().take(4_000).collect() } else { snippet };
                    (if body.trim().is_empty() { "(no output)".into() } else { body }, format!("MCP {server}.{tool}"))
                }
                Err(e) => (format!("Error running MCP '{server}': {e}"), format!("MCP {server}.{tool} failed")),
            }
        }
        "kill_bg" => {
            let raw = args.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().trim_start_matches('#');
            let Ok(id) = raw.parse::<u32>() else {
                return (format!("Invalid task id: {raw}"), format!("Invalid bg id: {raw}"));
            };
            if let Ok(mut map) = bg_tasks().lock() && let Some(mut t) = map.remove(&id) {
                let _ = t.child.kill();
                (format!("Killed bg task #{id} (PID {})", t.pid), format!("Killed bg #{id}"))
            } else {
                (format!("Background task #{id} not found"), format!("Bg #{id} not found"))
            }
        }
        "search_files" => {
            let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let path = expand_tilde(raw);
            let mut visited = 0usize;
            let mut hits = Vec::new();
            search_files_recursive(std::path::Path::new(&path), &query.to_ascii_lowercase(), &mut visited, &mut hits);
            let body = if hits.is_empty() { "(no matches)".into() } else { hits.join("\n") };
            (body, format!("Searched '{query}' in {path}"))
        }
        _ => (format!("Unknown tool: {name}"), format!("Unknown tool: {name}")),
    }
}

pub(super) fn is_text_code_ext(lower: &str) -> bool {
    const TEXT_EXTS: &[&str] = &[
        ".rs", ".ts", ".tsx", ".js", ".jsx", ".json", ".toml", ".md", ".txt",
        ".py", ".html", ".css", ".scss", ".yml", ".yaml", ".ps1", ".sh", ".xml",
        ".sql", ".go", ".java", ".c", ".cpp", ".h", ".hpp", ".cfg", ".ini",
        ".log", ".env", ".csv",
    ];
    TEXT_EXTS.iter().any(|ext| lower.ends_with(ext))
}

pub(super) fn extract_steps(reply: &str) -> (Vec<(String, u8)>, String) {
    let Some(start) = reply.find("<steps>") else {
        return (Vec::new(), reply.to_string());
    };
    let body_start = start + 7;
    let Some(rel_end) = reply[body_start..].find("</steps>") else {
        return (Vec::new(), reply.to_string());
    };
    let body = &reply[body_start..body_start + rel_end];
    let mut parsed = Vec::new();
    for line in body.lines() {
        let t = line.trim().trim_start_matches('-').trim();
        if let Some(rest) = t.strip_prefix("[x]").or_else(|| t.strip_prefix("[X]")) {
            let label = rest.trim();
            if !label.is_empty() { parsed.push((label.to_string(), 2)); }
        } else if let Some(rest) = t.strip_prefix("[/]").or_else(|| t.strip_prefix("[~]")) {
            let label = rest.trim();
            if !label.is_empty() { parsed.push((label.to_string(), 1)); }
        } else if let Some(rest) = t.strip_prefix("[ ]") {
            let label = rest.trim();
            if !label.is_empty() { parsed.push((label.to_string(), 0)); }
        }
    }
    let cleaned = format!("{}{}", reply[..start].trim_end(), reply[body_start + rel_end + 8..].trim_start());
    (parsed, cleaned.trim().to_string())
}

pub(super) fn run_agent_loop(
    provider: &str,
    model_id: &str,
    history_ctx: &str,
    base_prompt: &str,
    configs: &HashMap<String, ProviderConfig>,
    mut permission_mode: usize,
    cancel: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    approval_gate: &std::sync::Arc<ApprovalGate>,
    progress: &std::sync::Arc<std::sync::Mutex<LiveAgentProgress>>,
) -> (Result<String, String>, Vec<String>, Vec<(String, u8)>, Vec<FileChange>) {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    let cwd = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
    let mut transcript = format!(
        "You are an AI coding assistant running locally on the user's PC.\n\
         User home: {home}\n\
         Working directory: {cwd}\n\
         Agent skills directory: {home}\\.rscode\\skills\\<slug>\\SKILL.md (install skills from URLs/repos here, or read/edit/delete them).\n\
         You DO have direct access to the user's local filesystem and shell via these simple tags:\n\
         - List a folder: <list_dir>C:\\Users\\...</list_dir>\n\
         - Read a file: <read_file>C:\\path\\to\\file</read_file>\n\
         - Edit a file (preferred): <edit_file path=\"C:\\path\\to\\file\"><find>exact old text</find><replace>new text</replace></edit_file>\n\
         - Write a file: <write_file path=\"C:\\path\\to\\file\">file contents</write_file>\n\
         - Run PowerShell: <run_command desc=\"Short action label\">command</run_command> (optional cwd=\"C:\\dir\")\n\
         - Search files: <search_files path=\"C:\\dir\">text</search_files>\n\
         - Background tasks: <spawn_bg>cmd</spawn_bg>, <list_bg/>, <read_bg>id</read_bg>, <kill_bg>id</kill_bg>\n\
         You also have `git` and GitHub CLI (`gh`) authenticated locally via <run_command> (read/comment/edit issues & PRs, clone, pull, commit, push, gh api).\n\
         For multi-step tasks, you may optionally include a checklist:\n\
         <steps>\n[x] Done step\n[/] Current step\n[ ] Pending step\n</steps>\n\
         Prefer <list_dir> and <read_file> over <run_command>. Do NOT use JSON or DSML tool syntax. Emit ONLY the tool tag when calling a tool. Never say you cannot access local files.\n\
         Once you have the tool output, answer the user directly and concisely.\n\n\
         {history_ctx}User request:\n{base_prompt}"
    );
    let mut tool_steps = Vec::new();
    let mut plan_steps = Vec::new();
    let mut file_changes = Vec::new();
    let mut last_reply = String::new();
    for _ in 0..15 {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return (Err("Cancelled".into()), tool_steps, plan_steps, file_changes);
        }
        let reply_res = if provider == "gemini" || provider == "anthropic" {
            call_provider_generate(provider, model_id, &transcript, configs)
        } else {
            call_openai_compat_stream(provider, model_id, &transcript, configs, cancel, progress)
        };
        match reply_res {
            Ok(reply) => {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return (Err("Cancelled".into()), tool_steps, plan_steps, file_changes);
                }
                let (steps, cleaned) = extract_steps(&reply);
                if !steps.is_empty() {
                    plan_steps = steps.clone();
                    if let Ok(mut pg) = progress.lock() {
                        pg.plan_steps = steps;
                    }
                }
                if let Some((tool_name, args)) = parse_tool_call(&cleaned) {
                    if let Ok(mut pg) = progress.lock() {
                        let base = |key: &str| {
                            args.get(key)
                                .and_then(|v| v.as_str())
                                .map(|s| s.rsplit(['/', '\\']).next().unwrap_or(s).to_string())
                                .unwrap_or_default()
                        };
                        pg.status = match tool_name.as_str() {
                            "list_dir" => format!("Listing {}", base("path")),
                            "read_file" => format!("Reading {}", base("path")),
                            "write_file" => format!("Editing {}", base("path")),
                            "search_files" => format!("Searching {}", args.get("query").and_then(|v| v.as_str()).unwrap_or("")),
                            "run_command" => {
                                if let Some(d) = args.get("desc").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                                    d.to_string()
                                } else {
                                    let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
                                    describe_shell_command(cmd).0
                                }
                            }
                            "spawn_bg" => "Starting background task".into(),
                            _ => "Working".into(),
                        };
                    }
                    let (tool_out, step_label) = execute_agent_tool(&tool_name, &args, &mut permission_mode, approval_gate, cancel, &mut file_changes);
                    tool_steps.push(step_label.clone());
                    if let Ok(mut pg) = progress.lock() {
                        pg.tool_steps.push(step_label);
                        pg.status = "Thinking...".into();
                    }
                    transcript.push_str(&format!(
                        "\n\nAssistant called tool {tool_name}:\n{tool_out}\n\nContinue and answer the user (or call another tool if needed)."
                    ));
                    last_reply = cleaned;
                } else {
                    return (Ok(cleaned), tool_steps, plan_steps, file_changes);
                }
            }
            Err(e) => return (Err(e), tool_steps, plan_steps, file_changes),
        }
    }
    (Ok(last_reply), tool_steps, plan_steps, file_changes)
}

