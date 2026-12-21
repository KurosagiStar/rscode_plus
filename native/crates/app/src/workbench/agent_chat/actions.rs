use super::*;
impl Workbench {
    pub(super) fn refresh_provider_balance(&mut self, cx: &mut Context<Self>) {
        let prov = self.agent_chat.selected_provider.unwrap_or("").to_string();
        self.refresh_provider_balance_for(prov, cx);
    }

    pub(super) fn refresh_provider_balance_for(&mut self, prov: String, cx: &mut Context<Self>) {
        if self.agent_chat.live_balance_loading {
            return;
        }
        if prov != "deepseek" && prov != "openrouter" {
            return;
        }
        let configs = load_provider_configs();
        self.agent_chat.live_balance_loading = true;
        self.agent_chat.live_balance_ts = now_unix_secs();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { fetch_provider_balance(&prov, &configs) })
                .await;
            let _ = this.update(cx, |wb, cx| {
                wb.agent_chat.live_balance_loading = false;
                wb.agent_chat.live_balance = Some(match res {
                    Ok(s) => s,
                    Err(e) => format!("Error: {e}"),
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn open_agent_chat_link(&mut self, href: &str, window: &mut Window, cx: &mut Context<Self>) {
        if href.starts_with("http://") || href.starts_with("https://") {
            self.open_notification_link(href, window, cx);
            return;
        }
        let Some(rest) = href.strip_prefix("file:///").or_else(|| href.strip_prefix("file://")) else {
            return;
        };
        let decoded = rest.replace("%20", " ");
        let os_path = decoded.replace('/', "\\");
        let mut resolved = std::path::PathBuf::from(&os_path);
        if !resolved.exists() {
            let candidates = [
                std::env::current_dir().ok().map(|d| d.join(&os_path)),
                std::env::current_dir().ok().map(|d| d.join("crates/app/src/workbench").join(&os_path)),
                std::env::current_dir().ok().map(|d| d.join("target/debug").join(&os_path)),
                std::env::current_dir().ok().map(|d| d.join("native/crates/app/src/workbench").join(&os_path)),
                std::env::current_dir().ok().map(|d| d.join("native/target/debug").join(&os_path)),
            ];
            for cand in candidates.into_iter().flatten() {
                if cand.exists() {
                    resolved = cand;
                    break;
                }
            }
        }
        let lower = resolved.to_string_lossy().to_ascii_lowercase();
        if resolved.is_dir() {
            let _ = hidden_cmd("explorer").arg(&resolved).spawn();
            return;
        }
        if resolved.exists() && !is_text_code_ext(&lower) {
            let _ = hidden_cmd("explorer").arg(format!("/select,{}", resolved.display())).spawn();
            return;
        }
        let norm = resolved.to_string_lossy().replace('\\', "/").replace(' ', "%20");
        let uri = if norm.starts_with('/') { format!("file://{norm}") } else { format!("file:///{norm}") };
        self.open_notification_link(&uri, window, cx);
    }
    pub(in crate::workbench) fn register_agent_chat_commands(&mut self) {
        self.commands.register("workbench.action.toggleGeminiChat", |workbench, _, _, cx| {
            workbench.agent_chat.visible = !workbench.agent_chat.visible;
            cx.notify();
            Outcome::done()
        });
    }

    pub(super) fn send_gemini_prompt(&mut self, cx: &mut Context<Self>) {
        if self.agent_chat.sending {
            let queued = self.agent_chat.input.value.trim().to_string();
            if !queued.is_empty() {
                self.agent_chat.queued_messages.push(queued);
                self.agent_chat.input.set_value(String::new());
                self.agent_chat.draft.clear();
                cx.notify();
            }
            return;
        }
        let mut prompt = self.agent_chat.input.value.trim().to_string();
        if let Some(q) = self.agent_chat.quoted_text.take() {
            let quoted = q.replace('\n', "\n> ");
            prompt = format!("> {quoted}\n\n{prompt}");
        }
        if prompt.is_empty() && self.agent_chat.attachments.is_empty() {
            return;
        }
        let mut attached = std::mem::take(&mut self.agent_chat.attachments);
        let raw_for_history = prompt.clone();
        if !self.agent_chat.dropped_paths.is_empty() {
            let mut pairs: Vec<(String, PathBuf)> = self.agent_chat.dropped_paths.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            pairs.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
            for (name, path) in pairs {
                let needle_2 = format!("@\u{00a0}\u{00a0}{name}");
                let needle_1 = format!("@\u{00a0}{name}");
                let needle_0 = format!("@{name}");
                let hit = prompt.contains(&needle_2) || prompt.contains(&needle_1) || prompt.contains(&needle_0);
                if hit {
                    let url = format!("file:///{}", path.display().to_string().replace('\\', "/").replace(' ', "%20"));
                    let link = format!("[{name}]({url})");
                    prompt = prompt.replace(&needle_2, &link).replace(&needle_1, &link).replace(&needle_0, &link);
                    if !attached.iter().any(|p| p == &path) {
                        attached.push(path);
                    }
                }
            }
        }
        prompt = prompt.replace('\u{00a0}', " ");
        if !raw_for_history.is_empty() && self.agent_chat.prompt_history.last().map(|s| s.as_str()) != Some(raw_for_history.as_str()) {
            self.agent_chat.prompt_history.push(raw_for_history);
        }
        self.agent_chat.history_cursor = None;
        self.agent_chat.input.set_value(String::new());
        self.agent_chat.draft.clear();
        let conv_idx = self.agent_chat.active_conv.min(self.agent_chat.conversations.len().saturating_sub(1));

        // Local slash commands
        if prompt == "/help" {
            let help_text = SLASH_COMMANDS.iter().map(|(c, d)| format!("{c}: {d}")).collect::<Vec<_>>().join("\n");
            if let Some(conv) = self.agent_chat.conversations.get_mut(conv_idx) {
                conv.messages.push(ChatMessage {
                    is_user: false,
                    text: format!("Comandos:\n{help_text}\n\nPrefijos:\n/ commands  @file:/@folder: context  ! shell"),
                    worked_label: Some("/help".into()),
                    thought: None,
                    thought_open: false,
                    timestamp: Some("now".into()),
                    created_at: now_unix_secs(),
                    tok_per_sec: None,
                    changes: Vec::new(),
                    changes_open: false,
                    feedback: 0,
                });
            }
            save_conversations(&self.agent_chat.conversations);
            cx.notify();
            return;
        }
        if let Some(new_name) = prompt.strip_prefix("/rename ").map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(conv) = self.agent_chat.conversations.get_mut(conv_idx) {
                conv.title = new_name.to_string();
            }
            save_conversations(&self.agent_chat.conversations);
            cx.notify();
            return;
        }
        if prompt == "/resume" {
            self.agent_chat.sidebar_open = true;
            cx.notify();
            return;
        }
        if prompt == "/plugin" || prompt == "/plugins" {
            if let Some(conv) = self.agent_chat.conversations.get_mut(conv_idx) {
                conv.messages.push(ChatMessage {
                    is_user: false,
                    text: "Use Extensions (Ctrl+Shift+X) to manage plugins.".into(),
                    worked_label: Some("/plugin".into()),
                    thought: None,
                    thought_open: false,
                    timestamp: Some("now".into()),
                    created_at: now_unix_secs(),
                    tok_per_sec: None,
                    changes: Vec::new(),
                    changes_open: false,
                    feedback: 0,
                });
            }
            cx.notify();
            return;
        }
        if prompt == "/keybindings" {
            if let Some(conv) = self.agent_chat.conversations.get_mut(conv_idx) {
                conv.messages.push(ChatMessage {
                    is_user: false,
                    text: "Use Ctrl+K Ctrl+S to open and rebind keyboard shortcuts.".into(),
                    worked_label: Some("/keybindings".into()),
                    thought: None,
                    thought_open: false,
                    timestamp: Some("now".into()),
                    created_at: now_unix_secs(),
                    tok_per_sec: None,
                    changes: Vec::new(),
                    changes_open: false,
                    feedback: 0,
                });
            }
            cx.notify();
            return;
        }

        // Inline shell command: !<cmd>
        if let Some(shell_cmd) = prompt.strip_prefix('!').map(str::trim).filter(|s| !s.is_empty()) {
            let shell_cmd = shell_cmd.to_string();
            self.agent_chat.sending = true;
            self.agent_chat.request_gen = self.agent_chat.request_gen.wrapping_add(1);
            let short_cmd: String = shell_cmd.chars().take(40).collect();
            self.agent_chat.activity_status = Some(format!("Running command: {short_cmd}"));
            self.agent_chat.activity_steps = vec![format!("PowerShell: {short_cmd}")];
            if let Some(conv) = self.agent_chat.conversations.get_mut(conv_idx) {
                conv.messages.push(ChatMessage { is_user: true, text: prompt.clone(), worked_label: None, thought: None, thought_open: false, timestamp: None, created_at: now_unix_secs(), tok_per_sec: None, changes: Vec::new(), changes_open: false, feedback: 0 });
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
                                if !s.is_empty() { s } else if !e.is_empty() { e } else { "(no output)".into() }
                            }
                            Err(err) => format!("Error: {err}"),
                        }
                    })
                    .await;
                let _ = this.update(cx, |wb, cx| {
                    wb.agent_chat.sending = false;
                    wb.agent_chat.activity_status = None;
                    if let Some(conv) = wb.agent_chat.conversations.get_mut(conv_idx) {
                        conv.messages.push(ChatMessage {
                            is_user: false,
                            text: format!("```text\n{output}\n```"),
                            worked_label: Some("Shell".into()),
                            thought: Some(format!("Ran PowerShell: {short_cmd}")),
                            thought_open: false,
                            timestamp: Some("now".into()),
                    created_at: now_unix_secs(),
                    tok_per_sec: None,
                    changes: Vec::new(),
                    changes_open: false,
                    feedback: 0,
                        });
                    }
                    save_conversations(&wb.agent_chat.conversations);
                    cx.notify();
                });
            })
            .detach();
            return;
        }

        let model_idx = self.agent_chat.model_index % self.agent_chat.models.len().max(1);
        let model = self.agent_chat.models[model_idx].clone();
        let model_id = if model.id == "orchestrator" { "gemini-2.5-flash".to_string() } else { model.id.clone() };
        self.agent_chat.sending = true;
        self.agent_chat.request_gen = self.agent_chat.request_gen.wrapping_add(1);
        let req_gen = self.agent_chat.request_gen;
        let mut bare_steps = Vec::new();
        for tok in prompt.split_whitespace() {
            if let Some(cand) = resolve_bare_path(tok) {
                let p = std::path::Path::new(&cand);
                if p.is_dir() {
                    bare_steps.push(format!("Listed {cand}"));
                } else if p.is_file() {
                    bare_steps.push(format!("Read {cand}"));
                }
            }
        }
        let has_context = !attached.is_empty() || prompt.contains("@file:") || prompt.contains("@folder:") || !bare_steps.is_empty();
        self.agent_chat.activity_status = Some(if has_context {
            "Reading context...".into()
        } else {
            "Thinking...".into()
        });
        let mut steps = Vec::new();
        for a in &attached {
            steps.push(format!("Read {}", a.file_name().and_then(|n| n.to_str()).unwrap_or("file")));
        }
        steps.extend(bare_steps);
        if steps.is_empty() && has_context {
            steps.push("Read referenced context".into());
        }
        let _active_tier_idx = *self.agent_chat.model_tiers.get(model_idx).unwrap_or(&1);
        self.agent_chat.activity_steps = steps;
        let max_chars = ((model.context_limit as usize) * 80 / 100).saturating_mul(4);
        let mut history_ctx = String::new();
        if self.agent_chat.memory_enabled
            && let Ok(mem) = std::fs::read_to_string(".rscode/memory.md")
            && !mem.trim().is_empty()
        {
            history_ctx.push_str(&format!("Project memory:\n{}\n\n", mem.trim()));
        }
        if self.agent_chat.rules_enabled
            && let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
            && let Ok(rules) = std::fs::read_to_string(PathBuf::from(home).join(".rscode").join("rules.md"))
            && !rules.trim().is_empty()
        {
            history_ctx.push_str(&format!("Custom user rules:\n{}\n\n", rules.trim()));
        }
        let enabled_skills: Vec<(String, PathBuf)> = discover_skills()
            .into_iter()
            .filter(|(slug, _, _)| !self.agent_chat.disabled_skills.iter().any(|d| d == slug))
            .take(15)
            .map(|(slug, _, path)| (slug, path))
            .collect();
        if !enabled_skills.is_empty() {
            history_ctx.push_str("Enabled skills (read SKILL.md when relevant):\n");
            for (slug, path) in enabled_skills {
                history_ctx.push_str(&format!("- {slug}: {}\n", path.display()));
            }
            history_ctx.push('\n');
        }
        if self.agent_chat.include_active_file
            && let Some(active_path) = self.editors.active().map(|e| e.document().path.clone())
        {
            history_ctx.push_str(&format!("Active editor file: {}\n\n", active_path.display()));
        }
        if self.agent_chat.include_workspace_tree
            && let Ok(cwd) = std::env::current_dir()
            && let Ok(rd) = std::fs::read_dir(&cwd)
        {
            let mut entries: Vec<String> = rd
                .filter_map(|e| e.ok())
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if matches!(name.as_str(), ".git" | "target" | "node_modules") {
                        None
                    } else {
                        Some(name)
                    }
                })
                .take(40)
                .collect();
            entries.sort();
            if !entries.is_empty() {
                history_ctx.push_str(&format!("Workspace top-level entries ({}):\n{}\n\n", cwd.display(), entries.join(", ")));
            }
        }
        if let Some(conv) = self.agent_chat.conversations.get(conv_idx) {
            if let Some(sum) = &conv.compacted_summary {
                history_ctx.push_str(&format!("Previous summary:\n{sum}\n\n"));
            }
            let start = conv.compacted_up_to.min(conv.messages.len());
            let mut used = history_ctx.len();
            let mut kept: Vec<String> = Vec::new();
            for m in conv.messages[start..].iter().rev() {
                let role = if m.is_user { "User" } else { "Assistant" };
                let entry = format!("{role}: {}\n", m.text);
                if used + entry.len() > max_chars && !kept.is_empty() {
                    break;
                }
                used += entry.len();
                kept.push(entry);
            }
            if !kept.is_empty() {
                kept.reverse();
                history_ctx.push_str("Conversation history:\n");
                for entry in kept {
                    history_ctx.push_str(&entry);
                }
                history_ctx.push('\n');
            }
        }
        if let Some(conv) = self.agent_chat.conversations.get_mut(conv_idx) {
            if conv.title == "New conversation" && conv.messages.is_empty() {
                let short: String = prompt.chars().take(28).collect();
                conv.title = short;
            }
            conv.updated = "now".into();
            conv.updated_at = now_unix_secs();
            conv.messages.push(ChatMessage { is_user: true, text: prompt.clone(), worked_label: None, thought: None, thought_open: false, timestamp: None, created_at: now_unix_secs(), tok_per_sec: None, changes: Vec::new(), changes_open: false, feedback: 0 });
        }
        save_conversations(&self.agent_chat.conversations);
        cx.notify();
        let provider_name = model.provider;
        let cfgs = self.agent_chat.provider_configs.clone();
        let started = std::time::Instant::now();
        self.agent_chat.scroll_handle.scroll_to_bottom();
        let permission_mode = self.agent_chat.mode_index;
        let is_orch = model.id == "orchestrator";
        let cancel_flag = self.agent_chat.cancel_flag.clone();
        cancel_flag.store(false, std::sync::atomic::Ordering::Relaxed);
        let approval_gate = self.agent_chat.approval_gate.clone();
        approval_gate.cancel();
        self.agent_chat.pending_approval = None;
        self.agent_chat.elapsed_secs = 0;
        let progress = std::sync::Arc::new(std::sync::Mutex::new(LiveAgentProgress {
            status: self.agent_chat.activity_status.clone().unwrap_or_else(|| "Thinking...".into()),
            tool_steps: Vec::new(),
            plan_steps: Vec::new(),
            streaming_text: String::new(),
        }));
        self.agent_chat.streaming_reply.clear();
        let progress_tick = progress.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
                let keep_going = this
                    .update(cx, |wb, cx| {
                        if !wb.agent_chat.sending || wb.agent_chat.request_gen != req_gen {
                            return false;
                        }
                        let new_secs = started.elapsed().as_secs();
                        let mut changed = new_secs != wb.agent_chat.elapsed_secs;
                        wb.agent_chat.elapsed_secs = new_secs;
                        let had_approval = wb.agent_chat.pending_approval.is_some();
                        let next_approval = wb.agent_chat.approval_gate.current();
                        if next_approval.is_some() != had_approval {
                            changed = true;
                        }
                        wb.agent_chat.pending_approval = next_approval;
                        if !had_approval && wb.agent_chat.pending_approval.is_some() && wb.agent_chat.notify_on_approval {
                            wb.agent_chat.scroll_handle.scroll_to_bottom();
                        }
                        if let Ok(pg) = progress_tick.lock() {
                            if wb.agent_chat.activity_status.as_deref() != Some(pg.status.as_str()) {
                                wb.agent_chat.activity_status = Some(pg.status.clone());
                                changed = true;
                            }
                            if !pg.tool_steps.is_empty() && pg.tool_steps.len() != wb.agent_chat.activity_steps.len() {
                                wb.agent_chat.activity_steps = pg.tool_steps.clone();
                                changed = true;
                            }
                            if !pg.plan_steps.is_empty() && pg.plan_steps != wb.agent_chat.plan_steps {
                                wb.agent_chat.plan_steps = pg.plan_steps.clone();
                                changed = true;
                            }
                            if !pg.streaming_text.is_empty() && pg.streaming_text.len() > wb.agent_chat.streaming_reply.len() {
                                wb.agent_chat.streaming_reply = pg.streaming_text.clone();
                                wb.agent_chat.scroll_handle.scroll_to_bottom();
                                changed = true;
                            }
                        }
                        if changed {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
        let planner_model = if is_orch {
            self.agent_chat.models.get(self.agent_chat.planner_model_idx).filter(|m| m.enabled && m.id != "orchestrator").cloned()
                .or_else(|| self.agent_chat.models.iter().find(|m| m.enabled && m.id != "orchestrator").cloned())
        } else { None };
        let executor_model = if is_orch {
            self.agent_chat.models.get(self.agent_chat.executor_model_idx).filter(|m| m.enabled && m.id != "orchestrator").cloned()
                .or_else(|| self.agent_chat.models.iter().find(|m| m.enabled && m.id != "orchestrator").cloned())
        } else { None };
        cx.spawn(async move |this, cx| {
            let (result, tool_steps, new_steps, file_changes) = cx
                .background_executor()
                .spawn(async move {
                    let mut full_prompt = expand_context_tokens(&prompt);
                    for p in &attached {
                        full_prompt.push_str(&format!("\n@file:{}", p.display()));
                    }
                    let mut expanded = expand_context_tokens(&full_prompt);
                    let (exec_provider, exec_id) = if is_orch
                        && let Some(pm) = planner_model
                        && let Some(em) = executor_model
                    {
                        let plan_req = format!("Create a brief step-by-step plan inside <steps>...</steps> for:\n{expanded}");
                        if let Ok(plan_text) = call_provider_generate(pm.provider, &pm.id, &plan_req, &cfgs) {
                            expanded = format!("Execution plan:\n{plan_text}\n\nExecute:\n{expanded}");
                        }
                        (em.provider, em.id)
                    } else {
                        (provider_name, model_id)
                    };
                    run_agent_loop(exec_provider, &exec_id, &history_ctx, &expanded, &cfgs, permission_mode, &cancel_flag, &approval_gate, &progress)
                })
                .await;
            let _ = this.update(cx, |wb, cx| {
                if wb.agent_chat.request_gen != req_gen {
                    return;
                }
                if !new_steps.is_empty() {
                    wb.agent_chat.plan_steps = new_steps;
                }
                wb.agent_chat.sending = false;
                wb.agent_chat.pending_approval = None;
                wb.agent_chat.approval_gate.cancel();
                wb.agent_chat.activity_status = None;
                wb.agent_chat.streaming_reply.clear();
                wb.agent_chat.activity_steps.clear();
                let mut done_steps = collapse_consecutive_steps(&tool_steps);
                let secs = started.elapsed().as_secs().max(1);
                let worked = if secs < 60 {
                    format!("Worked for {secs}s")
                } else if secs % 60 == 0 {
                    format!("Worked for {}m", secs / 60)
                } else {
                    format!("Worked for {}m {}s", secs / 60, secs % 60)
                };
                let (text, status, label, tps) = match result {
                    Ok(reply) => {
                        let est = (reply.len() / 4).max(1) as u64;
                        let speed = (est / secs.max(1)).max(1) as u32;
                        let st = (!done_steps.is_empty()).then(|| done_steps.join("\n"));
                        (reply, st, worked, Some(speed))
                    }
                    Err(err) => {
                        done_steps.push(format!("Error: {err}"));
                        (err, Some(done_steps.join("\n")), "Error".into(), None)
                    }
                };
                if let Some(conv) = wb.agent_chat.conversations.get_mut(conv_idx) {
                    conv.messages.push(ChatMessage {
                        is_user: false,
                        text,
                        worked_label: Some(label),
                        thought: status,
                        thought_open: false,
                        timestamp: Some("just now".into()),
                        created_at: now_unix_secs(),
                        tok_per_sec: tps,
                        changes: file_changes,
                        changes_open: false,
                        feedback: 0,
                    });
                }
                save_conversations(&wb.agent_chat.conversations);
                if wb.agent_chat.notify_on_complete {
                    wb.agent_chat.scroll_handle.scroll_to_bottom();
                }
                let out_tok = (wb.agent_chat.conversations.get(conv_idx).and_then(|c| c.messages.last()).map(|m| m.text.len()).unwrap_or(0) / 4) as u64;
                wb.agent_chat.usage_entries.push(UsageEntry {
                    provider: provider_name.to_string(),
                    model: wb.agent_chat.saved_model_id.clone(),
                    input_tokens: 0,
                    output_tokens: out_tok,
                    ts: now_unix_secs(),
                });
                save_usage(&wb.agent_chat.usage_entries);
                if wb.agent_chat.auto_compact {
                    let ctx_limit = wb.agent_chat.models.get(wb.agent_chat.model_index).map(|m| m.context_limit as usize).unwrap_or(0);
                    if ctx_limit > 0 {
                        let used_tokens: usize = wb.agent_chat.conversations.get(conv_idx)
                            .map(|c| {
                                let start = c.compacted_up_to.min(c.messages.len());
                                let sum_len = c.compacted_summary.as_ref().map_or(0, |s| s.len());
                                (sum_len + c.messages[start..].iter().map(|m| m.text.len()).sum::<usize>()) / 4
                            })
                            .unwrap_or(0);
                        if used_tokens * 100 >= ctx_limit * 85 {
                            wb.compact_conversation(cx);
                        }
                    }
                }
                if !wb.agent_chat.queued_messages.is_empty() {
                    let next = wb.agent_chat.queued_messages.remove(0);
                    wb.agent_chat.input.set_value(next.clone());
                    wb.agent_chat.draft = next;
                    wb.send_gemini_prompt(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn compact_conversation(&mut self, cx: &mut Context<Self>) {
        if self.agent_chat.sending || self.agent_chat.models.is_empty() {
            return;
        }
        let conv_idx = self.agent_chat.active_conv.min(self.agent_chat.conversations.len().saturating_sub(1));
        let Some(conv) = self.agent_chat.conversations.get(conv_idx) else { return };
        let start = conv.compacted_up_to.min(conv.messages.len());
        if start >= conv.messages.len() {
            return;
        }
        let target_len = conv.messages.len();
        let mut transcript = String::new();
        if let Some(prev) = &conv.compacted_summary {
            transcript.push_str("Previous summary:\n");
            transcript.push_str(prev);
            transcript.push_str("\n\n");
        }
        for m in &conv.messages[start..] {
            let role = if m.is_user { "Usuario" } else { "Asistente" };
            transcript.push_str(&format!("{role}: {}\n\n", m.text));
        }
        let compact_prompt = format!(
            "Summarize the following conversation in a compact, structured format (Goal, Decisions, Files, Errors/Fixes, Current state). Be brief and precise:\n\n{transcript}"
        );
        let model_idx = self.agent_chat.model_index % self.agent_chat.models.len().max(1);
        let model = self.agent_chat.models[model_idx].clone();
        let model_id = if model.id == "orchestrator" { "gemini-2.5-flash".to_string() } else { model.id.clone() };
        let provider_name = model.provider;
        let cfgs = self.agent_chat.provider_configs.clone();
        self.agent_chat.sending = true;
        self.agent_chat.request_gen = self.agent_chat.request_gen.wrapping_add(1);
        let req_gen = self.agent_chat.request_gen;
        self.agent_chat.activity_status = Some("Compacting context...".into());
        self.agent_chat.activity_steps = vec!["Summarizing conversation history".into()];
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { call_provider_generate(provider_name, &model_id, &compact_prompt, &cfgs) })
                .await;
            let _ = this.update(cx, |wb, cx| {
                if wb.agent_chat.request_gen != req_gen {
                    return;
                }
                wb.agent_chat.sending = false;
                wb.agent_chat.pending_approval = None;
                wb.agent_chat.approval_gate.cancel();
                wb.agent_chat.activity_status = None;
                wb.agent_chat.streaming_reply.clear();
                wb.agent_chat.activity_steps.clear();
                match result {
                    Ok(summary) => {
                        if let Some(c) = wb.agent_chat.conversations.get_mut(conv_idx) {
                            c.compacted_summary = Some(summary);
                            c.compacted_up_to = target_len + 1;
                            c.messages.push(ChatMessage {
                                is_user: false,
                                text: "Context compacted. Earlier history remains visible but no longer consumes the context window.".into(),
                                worked_label: Some("Context compacted".into()),
                                thought: Some("Summarized conversation history into compacted context".into()),
                                thought_open: false,
                                timestamp: Some("just now".into()),
                                created_at: now_unix_secs(),
                                tok_per_sec: None,
                                changes: Vec::new(),
                                changes_open: false,
                                feedback: 0,
                            });
                        }
                        save_conversations(&wb.agent_chat.conversations);
                        wb.agent_chat.scroll_handle.scroll_to_bottom();
                    }
                    Err(err) => {
                        wb.agent_chat.models_status = format!("Compact error: {err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn provider_icon(&self, id: &str, size: f32) -> gpui::AnyElement {
        match id {
            "gemini" => img(PathBuf::from(GEMINI_ICON_PATH)).size(px(size)).flex_shrink_0().into_any_element(),
            "anthropic" | "claude" => svg().external_path(CLAUDE_ICON_PATH).size(px(size)).flex_shrink_0().text_color(rgba(0xd97757ff)).into_any_element(),
            "openai" => svg().external_path(OPENAI_ICON_PATH).size(px(size)).flex_shrink_0().text_color(rgba(0x10a37fff)).into_any_element(),
            "deepseek" => svg().external_path(DEEPSEEK_ICON_PATH).size(px(size)).flex_shrink_0().text_color(rgba(0x4d6bfeff)).into_any_element(),
            "openrouter" => svg().external_path(OPENROUTER_ICON_PATH).size(px(size)).flex_shrink_0().text_color(rgba(0x9b72cbff)).into_any_element(),
            "groq" => svg().external_path(GROQ_ICON_PATH).size(px(size)).flex_shrink_0().text_color(rgba(0xf55036ff)).into_any_element(),
            "xai" => svg().external_path(XAI_ICON_PATH).size(px(size)).flex_shrink_0().text_color(rgba(0xe4e4e7ff)).into_any_element(),
            "ollama" => svg().external_path(OLLAMA_ICON_PATH).size(px(size)).flex_shrink_0().text_color(rgba(0xe4e4e7ff)).into_any_element(),
            "custom" => self.icon("server", size, size, rgba(0x6c8ae4ff)).into_any_element(),
            _ => self.icon("plug", size, size, rgba(0x8b949eff)).into_any_element(),
        }
    }

}
