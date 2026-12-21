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

    fn send_gemini_prompt(&mut self, cx: &mut Context<Self>) {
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

    fn compact_conversation(&mut self, cx: &mut Context<Self>) {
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

    fn provider_icon(&self, id: &str, size: f32) -> gpui::AnyElement {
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

    pub(in crate::workbench) fn agent_chat_providers_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if !self.agent_chat.account_open {
            return None;
        }
        let bg_surface = self.theme.color("editorWidget.background").unwrap_or(self.color("sideBar.background"));
        let bg_elevated = self.theme.color("input.background").unwrap_or(rgba(0x2a2d2eff));
        let bg_hover = self.theme.color("list.hoverBackground").unwrap_or(rgba(0xffffff14));
        let border = self.theme.color("editorWidget.border").unwrap_or(rgba(0xffffff1f));
        let fg_primary = self.color("foreground");
        let fg_muted = self.theme.color("descriptionForeground").unwrap_or(rgba(0xffffff8c));
        let btn_bg = self.theme.color("button.background").unwrap_or(self.color("focusBorder"));
        let btn_fg = self.theme.color("button.foreground").unwrap_or(rgba(0xffffffff));
        let accent = self.theme.color("focusBorder").unwrap_or(btn_bg);
        let active_tab = self.agent_chat.settings_tab;

        let providers: [(&str, &str, &str, &str, &str); 9] = [
            ("gemini", "Gemini", "GEMINI_API_KEY", "https://generativelanguage.googleapis.com/v1beta", "Google Gemini models via AI Studio API."),
            ("anthropic", "Anthropic", "ANTHROPIC_API_KEY", "https://api.anthropic.com/v1", "Claude Sonnet, Opus, and Haiku models."),
            ("openai", "OpenAI", "OPENAI_API_KEY", "https://api.openai.com/v1", "GPT-4o, o3, and Codex models."),
            ("deepseek", "DeepSeek", "DEEPSEEK_API_KEY", "https://api.deepseek.com/v1", "DeepSeek V3, R1, and Flash models."),
            ("openrouter", "OpenRouter", "OPENROUTER_API_KEY", "https://openrouter.ai/api/v1", "Unified gateway to 200+ models."),
            ("groq", "Groq", "GROQ_API_KEY", "https://api.groq.com/openai/v1", "Ultra-fast LPU inference for open models."),
            ("xai", "xAI (Grok)", "XAI_API_KEY", "https://api.x.ai/v1", "Grok models from xAI."),
            ("ollama", "Ollama", "OLLAMA_API_KEY", "http://localhost:11434/v1", "Local models running on your machine."),
            ("custom", "Custom", "CUSTOM_API_KEY", "http://localhost:8000/v1", "Any OpenAI-compatible API endpoint."),
        ];

        let mut connected = Vec::new();
        let mut available = Vec::new();
        for p in providers {
            let cfg = self.agent_chat.provider_configs.get(p.0);
            let is_connected = cfg.is_some_and(|c| !c.disabled && (!c.api_key.is_empty() || (p.0 == "ollama" && !c.base_url.is_empty())))
                || (cfg.map_or(true, |c| !c.disabled) && std::env::var(p.2).is_ok_and(|v| !v.trim().is_empty()));
            if is_connected {
                connected.push(p);
            } else {
                available.push(p);
            }
        }

        let selected_provider = self.agent_chat.selected_provider;
        let mut body = div()
            .id("providers-modal-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .flex()
            .flex_col()
            .gap_5();

        let mut conn_section = div().flex().flex_col().gap_2p5().child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("Connected Providers"))
                .child(div().px_1p5().py(px(1.)).rounded(px(8.)).bg(rgba(0x3fb95022)).text_size(px(10.5)).text_color(rgba(0x3fb950ff)).child(format!("{}", connected.len()))),
        );
        if connected.is_empty() {
            conn_section = conn_section.child(
                div()
                    .p_3()
                    .rounded(px(8.))
                    .bg(rgba(0xffffff06))
                    .border_1()
                    .border_color(border)
                    .text_size(px(12.))
                    .text_color(fg_muted)
                    .child("No providers connected yet. Connect one below to start chatting."),
            );
        } else {
            for (id, name, _env_key, default_url, desc) in &connected {
                let id_s = *id;
                let url_s = *default_url;
                let is_active = selected_provider == Some(id_s);
                let existing_key = self.agent_chat.provider_configs.get(id_s).map(|c| c.api_key.clone()).unwrap_or_default();
                let existing_url = self.agent_chat.provider_configs.get(id_s).map(|c| c.base_url.clone()).filter(|u| !u.is_empty()).unwrap_or_else(|| url_s.to_string());
                conn_section = conn_section.child(
                    div()
                        .rounded(px(10.))
                        .bg(bg_elevated)
                        .border_1()
                        .border_color(if is_active { rgba(0x3fb95066) } else { border })
                        .p_3()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .min_w_0()
                                .child(self.provider_icon(id_s, 20.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(*name))
                                                .child(div().px_1p5().py(px(1.)).rounded(px(6.)).bg(rgba(0x3fb95022)).text_size(px(10.)).text_color(rgba(0x3fb950ff)).child("Connected"))
                                                .when(is_active, |el| {
                                                    el.child(div().px_1p5().py(px(1.)).rounded(px(6.)).bg(rgba(0x6c8ae422)).text_size(px(10.)).text_color(rgba(0x6c8ae4ff)).child("Active"))
                                                }),
                                        )
                                        .child(div().text_size(px(11.5)).text_color(fg_muted).child(*desc)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .flex_shrink_0()
                                .when(!is_active, |row| {
                                    row.child(
                                        div()
                                            .id(gpui::SharedString::from(format!("prov-use-{id_s}")))
                                            .px_2p5()
                                            .py_1()
                                            .rounded(px(6.))
                                            .bg(btn_bg)
                                            .text_size(px(11.5))
                                            .text_color(btn_fg)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.9))
                                            .on_click(cx.listener(move |wb, _, _, cx| {
                                                wb.agent_chat.selected_provider = Some(id_s);
                                                wb.agent_chat.account_open = false;
                                                wb.agent_chat.editing_provider = None;
                                                wb.agent_chat.models_status = format!("Querying {id_s}...");
                                                wb.agent_chat.models.clear();
                                                cx.notify();
                                            }))
                                            .child("Use"),
                                    )
                                })
                                .child(
                                    div()
                                        .id(gpui::SharedString::from(format!("prov-cfg-{id_s}")))
                                        .px_2()
                                        .py_1()
                                        .rounded(px(6.))
                                        .bg(rgba(0xffffff0f))
                                        .border_1()
                                        .border_color(border)
                                        .text_size(px(11.5))
                                        .text_color(fg_primary)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(bg_hover))
                                        .on_click(cx.listener(move |wb, _, window, cx| {
                                            wb.agent_chat.editing_provider = Some(id_s);
                                            wb.agent_chat.provider_key_input = existing_key.clone();
                                            wb.agent_chat.provider_key_box.set_value(existing_key.clone());
                                            wb.agent_chat.provider_url_input = existing_url.clone();
                                            wb.agent_chat.provider_url_box.set_value(existing_url.clone());
                                            wb.agent_chat.provider_field_focus = if id_s == "ollama" { 1 } else { 0 };
                                            if id_s == "ollama" {
                                                window.focus(&wb.agent_chat.provider_url_focus, cx);
                                            } else {
                                                window.focus(&wb.agent_chat.provider_key_focus, cx);
                                            }
                                            cx.notify();
                                        }))
                                        .child("Configure"),
                                )
                                .child(
                                    div()
                                        .id(gpui::SharedString::from(format!("prov-disc-{id_s}")))
                                        .px_2()
                                        .py_1()
                                        .rounded(px(6.))
                                        .bg(rgba(0xf8514918))
                                        .border_1()
                                        .border_color(rgba(0xf8514944))
                                        .text_size(px(11.5))
                                        .text_color(rgba(0xf85149ff))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgba(0xf8514933)))
                                        .on_click(cx.listener(move |wb, _, _, cx| {
                                            wb.agent_chat.provider_configs.insert(id_s.to_string(), ProviderConfig { api_key: String::new(), base_url: String::new(), disabled: true });
                                            save_provider_configs(&wb.agent_chat.provider_configs);
                                            if wb.agent_chat.selected_provider == Some(id_s) {
                                                wb.agent_chat.selected_provider = None;
                                                wb.agent_chat.models.clear();
                                            }
                                            cx.notify();
                                        }))
                                        .child("Disconnect"),
                                ),
                        ),
                );
            }
        }
        body = body.child(conn_section);

        let mut avail_section = div().flex().flex_col().gap_2p5().child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("Available Providers"))
                .child(div().px_1p5().py(px(1.)).rounded(px(8.)).bg(rgba(0xffffff12)).text_size(px(10.5)).text_color(fg_muted).child(format!("{}", available.len()))),
        );
        for chunk in available.chunks(2) {
            let mut row = div().flex().gap_2p5().w_full();
            for (id, name, _env_key, default_url, desc) in chunk {
                let id_s = *id;
                let url_s = *default_url;
                let existing_key = self.agent_chat.provider_configs.get(id_s).map(|c| c.api_key.clone()).unwrap_or_default();
                let existing_url = self.agent_chat.provider_configs.get(id_s).map(|c| c.base_url.clone()).filter(|u| !u.is_empty()).unwrap_or_else(|| url_s.to_string());
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .rounded(px(10.))
                        .bg(bg_elevated)
                        .border_1()
                        .border_color(border)
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .min_w_0()
                                        .child(self.provider_icon(id_s, 18.))
                                        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(*name)),
                                )
                                .child(
                                    div()
                                        .id(gpui::SharedString::from(format!("prov-conn-{id_s}")))
                                        .px_2p5()
                                        .py_1()
                                        .rounded(px(6.))
                                        .bg(btn_bg)
                                        .text_size(px(11.5))
                                        .text_color(btn_fg)
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.9))
                                        .on_click(cx.listener(move |wb, _, window, cx| {
                                            wb.agent_chat.editing_provider = Some(id_s);
                                            wb.agent_chat.provider_key_input = existing_key.clone();
                                            wb.agent_chat.provider_key_box.set_value(existing_key.clone());
                                            wb.agent_chat.provider_url_input = existing_url.clone();
                                            wb.agent_chat.provider_url_box.set_value(existing_url.clone());
                                            wb.agent_chat.provider_field_focus = if id_s == "ollama" { 1 } else { 0 };
                                            if id_s == "ollama" {
                                                window.focus(&wb.agent_chat.provider_url_focus, cx);
                                            } else {
                                                window.focus(&wb.agent_chat.provider_key_focus, cx);
                                            }
                                            cx.notify();
                                        }))
                                        .child("Connect"),
                                ),
                        )
                        .child(div().text_size(px(11.5)).text_color(fg_muted).child(*desc)),
                );
            }
            if chunk.len() == 1 {
                row = row.child(div().flex_1());
            }
            avail_section = avail_section.child(row);
        }
        body = body.child(avail_section);

        let connect_dialog = self.agent_chat.editing_provider.map(|edit_id| {
            let (_, label, _, default_url, _) = providers.iter().copied().find(|(id, _, _, _, _)| *id == edit_id).unwrap_or(("gemini", "Gemini", "GEMINI_API_KEY", "", ""));
            let show_key = edit_id != "ollama";
            let show_url = edit_id == "ollama" || edit_id == "custom";
            let focus_field = self.agent_chat.provider_field_focus;
            let key_val = self.agent_chat.provider_key_input.clone();
            let url_display = if self.agent_chat.provider_url_input.is_empty() {
                default_url.to_string()
            } else {
                self.agent_chat.provider_url_input.clone()
            };
            div()
                .id("providers-connect-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000099))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, _, cx| {
                    wb.agent_chat.editing_provider = None;
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child(
                    div()
                        .id("providers-connect-dialog")
                        .w(px(460.))
                        .rounded(px(12.))
                        .bg(bg_surface)
                        .border_1()
                        .border_color(border)
                        .p_5()
                        .flex()
                        .flex_col()
                        .gap_3p5()
                        .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                            if let Some(fh) = wb.agent_chat.focus.clone() {
                                window.focus(&fh, cx);
                            }
                            cx.stop_propagation();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2p5()
                                        .child(self.provider_icon(edit_id, 20.))
                                        .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child(format!("Connect {label}"))),
                                )
                                .child(
                                    div()
                                        .id("prov-connect-close")
                                        .p_1()
                                        .rounded(px(6.))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(bg_hover))
                                        .on_click(cx.listener(|wb, _, _, cx| {
                                            wb.agent_chat.editing_provider = None;
                                            cx.notify();
                                        }))
                                        .child(self.icon("close", 14., 14., fg_muted)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(fg_muted)
                                .child(if edit_id == "ollama" {
                                    "Enter your local Ollama endpoint URL to use Ollama models in RSCode.".to_string()
                                } else {
                                    format!("Enter your {label} API key to connect your account and use {label} models in RSCode.")
                                }),
                        )
                        .when(edit_id == "gemini", |el| {
                            let signed_in = gemini_oauth_token().is_some();
                            el.child(
                                div()
                                    .p_3()
                                    .rounded(px(8.))
                                    .bg(bg_elevated)
                                    .border_1()
                                    .border_color(border)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child("Google AI Studio"))
                                            .child(div().text_size(px(11.)).text_color(fg_muted).child(if signed_in {
                                                "Signed in (~/.gemini/oauth_creds.json)"
                                            } else {
                                                "Open Google AI Studio in browser to get an API key"
                                            })),
                                    )
                                    .child(if signed_in {
                                        div()
                                            .id("gemini-oauth-signout")
                                            .px_2p5()
                                            .py_1()
                                            .rounded(px(6.))
                                            .bg(rgba(0xf8514918))
                                            .border_1()
                                            .border_color(rgba(0xf8514944))
                                            .text_size(px(11.))
                                            .text_color(rgba(0xf85149ff))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgba(0xf8514933)))
                                            .on_click(cx.listener(|wb, _, _, cx| {
                                                if let Some(p) = gemini_oauth_creds_path() {
                                                    let _ = std::fs::remove_file(p);
                                                }
                                                wb.agent_chat.models_status = "Signed out of Google account.".into();
                                                cx.notify();
                                            }))
                                            .child("Sign Out")
                                    } else {
                                        div()
                                            .id("gemini-get-apikey")
                                            .px_2p5()
                                            .py_1()
                                            .rounded(px(6.))
                                            .bg(btn_bg)
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(btn_fg)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.9))
                                            .on_click(cx.listener(|wb, _, window, cx| {
                                                wb.open_agent_chat_link("https://aistudio.google.com/apikey", window, cx);
                                            }))
                                            .child("Get API Key →")
                                    }),
                            )
                        })
                        .when(show_key, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1p5()
                                    .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(format!("{label} API key")))
                                    .child(
                                        div()
                                            .id("prov-key-field")
                                            .w_full()
                                            .px_3()
                                            .py_2()
                                            .rounded(px(6.))
                                            .bg(bg_elevated)
                                            .border_1()
                                            .border_color(if focus_field == 0 { rgba(0x6c8ae4ff) } else { border })
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .text_size(px(12.5))
                                            .text_color(if key_val.is_empty() { fg_muted } else { fg_primary })
                                            .cursor_text()
                                            .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                                                wb.agent_chat.provider_field_focus = 0;
                                                window.focus(&wb.agent_chat.provider_key_focus, cx);
                                                cx.stop_propagation();
                                                cx.notify();
                                            }))
                                            .child(
                                                div().flex_1().min_w_0().child(self.input_text(
                                                    InputId::AiChatProviderKey,
                                                    InputLook {
                                                        password: true,
                                                        placeholder: Some("API key".into()),
                                                        focused: self.agent_chat.provider_key_focus.is_focused(window),
                                                    },
                                                    cx,
                                                )),
                                            )
                                            .when(!key_val.is_empty(), |row| {
                                                row.child(
                                                    div()
                                                        .id("prov-key-clear")
                                                        .p_0p5()
                                                        .rounded(px(4.))
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(bg_hover))
                                                        .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                                                            wb.agent_chat.provider_key_input.clear();
                                                            wb.agent_chat.provider_key_box.set_value(String::new());
                                                            wb.agent_chat.provider_field_focus = 0;
                                                            window.focus(&wb.agent_chat.provider_key_focus, cx);
                                                            cx.stop_propagation();
                                                            cx.notify();
                                                        }))
                                                        .child(self.icon("close", 12., 12., fg_muted)),
                                                )
                                            }),
                                    ),
                            )
                        })
                        .when(show_url, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1p5()
                                    .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child("Base URL"))
                                    .child(
                                        div()
                                            .id("prov-url-field")
                                            .w_full()
                                            .px_3()
                                            .py_2()
                                            .rounded(px(6.))
                                            .bg(bg_elevated)
                                            .border_1()
                                            .border_color(if focus_field == 1 { rgba(0x6c8ae4ff) } else { border })
                                            .text_size(px(12.5))
                                            .text_color(if self.agent_chat.provider_url_input.is_empty() { fg_muted } else { fg_primary })
                                            .cursor_text()
                                            .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                                                wb.agent_chat.provider_field_focus = 1;
                                                if let Some(fh) = wb.agent_chat.focus.clone() {
                                                    window.focus(&fh, cx);
                                                }
                                                cx.stop_propagation();
                                                cx.notify();
                                            }))
                                            .child(url_display),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .pt_1()
                                .child(div().text_size(px(11.)).text_color(fg_muted).child("Saved locally in ~/.rscode/providers.json"))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .id("prov-connect-back")
                                                .px_3()
                                                .py_1p5()
                                                .rounded(px(6.))
                                                .text_size(px(12.))
                                                .text_color(fg_primary)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(bg_hover))
                                                .on_click(cx.listener(|wb, _, _, cx| {
                                                    wb.agent_chat.editing_provider = None;
                                                    cx.notify();
                                                }))
                                                .child("Back"),
                                        )
                                        .child(
                                            div()
                                                .id("prov-connect-submit")
                                                .px_3p5()
                                                .py_1p5()
                                                .rounded(px(6.))
                                                .bg(btn_bg)
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(btn_fg)
                                                .cursor_pointer()
                                                .hover(|s| s.opacity(0.9))
                                                .on_click(cx.listener(move |wb, _, _, cx| {
                                                    let cfg = ProviderConfig {
                                                        api_key: wb.agent_chat.provider_key_input.trim().to_string(),
                                                        base_url: wb.agent_chat.provider_url_input.trim().to_string(),
                                                        disabled: false,
                                                    };
                                                    wb.agent_chat.provider_configs.insert(edit_id.to_string(), cfg);
                                                    save_provider_configs(&wb.agent_chat.provider_configs);
                                                    wb.agent_chat.selected_provider = Some(edit_id);
                                                    wb.agent_chat.editing_provider = None;
                                                    wb.agent_chat.account_open = false;
                                                    wb.agent_chat.models_status = format!("Querying {edit_id}...");
                                                    wb.agent_chat.models.clear();
                                                    cx.notify();
                                                }))
                                                .child("Submit"),
                                        ),
                                ),
                        ),
                )
        });

        let focus_handle = self.agent_chat.focus.clone().unwrap_or_else(|| {
            let fh = cx.focus_handle();
            self.agent_chat.focus = Some(fh.clone());
            fh
        });
        let _ = window;

        let mode_index = self.agent_chat.mode_index;
        let show_tok_per_sec = self.agent_chat.show_tok_per_sec;
        let notify_on_complete = self.agent_chat.notify_on_complete;
        let notify_on_approval = self.agent_chat.notify_on_approval;
        let auto_compact = self.agent_chat.auto_compact;
        let memory_enabled = self.agent_chat.memory_enabled;
        let include_active_file = self.agent_chat.include_active_file;
        let include_workspace_tree = self.agent_chat.include_workspace_tree;

        let toggle_row = |id: &'static str, title: &'static str, desc: &'static str, on: bool, on_click: Box<dyn Fn(&mut Workbench, &mut Context<Workbench>)>| {
            div()
                .rounded(px(10.))
                .bg(bg_elevated)
                .border_1()
                .border_color(border)
                .p_3()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .min_w_0()
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(title))
                        .child(div().text_size(px(11.5)).text_color(fg_muted).child(desc)),
                )
                .child(
                    div()
                        .id(id)
                        .px_2p5()
                        .py_1()
                        .rounded(px(6.))
                        .bg(if on { btn_bg } else { rgba(0xffffff12) })
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if on { btn_fg } else { fg_muted })
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .on_click(cx.listener(move |wb, _, _, cx| {
                            on_click(wb, cx);
                            wb.agent_chat.persist_prefs();
                            cx.notify();
                        }))
                        .child(if on { "ON" } else { "OFF" }),
                )
        };

        let content_pane = match active_tab {
            1 => {
                let mut pane = div()
                    .id("settings-auto-approve-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("Auto-Approve & Permissions"))
                    .child(div().text_size(px(12.)).text_color(fg_muted).child("Control when the agent asks for permission before running commands or editing files."));
                for (idx, (label, desc)) in MODES.iter().enumerate() {
                    let selected = idx == mode_index;
                    pane = pane.child(
                        div()
                            .id(gpui::SharedString::from(format!("settings-mode-{idx}")))
                            .rounded(px(10.))
                            .bg(bg_elevated)
                            .border_1()
                            .border_color(if selected { accent } else { border })
                            .p_3()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .on_click(cx.listener(move |wb, _, _, cx| {
                                wb.agent_chat.mode_index = idx;
                                wb.agent_chat.persist_prefs();
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2p5()
                                    .child(self.icon("shield", 16., 16., if selected { accent } else { fg_muted }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(*label))
                                            .child(div().text_size(px(11.5)).text_color(fg_muted).child(*desc)),
                                    ),
                            )
                            .when(selected, |el| {
                                el.child(div().px_2().py(px(2.)).rounded(px(6.)).bg(btn_bg).text_size(px(10.5)).text_color(btn_fg).child("Active"))
                            }),
                    );
                }
                pane.into_any_element()
            }
            2 => div()
                .id("settings-notifications-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_5()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("Notifications & Telemetry"))
                .child(div().text_size(px(12.)).text_color(fg_muted).child("Configure completion alerts and response metadata."))
                .child(toggle_row(
                    "toggle-tok-speed",
                    "Show token speed (tok/s)",
                    "Display estimated tokens per second in the footer of agent responses.",
                    show_tok_per_sec,
                    Box::new(|wb, _| wb.agent_chat.show_tok_per_sec = !wb.agent_chat.show_tok_per_sec),
                ))
                .child(toggle_row(
                    "toggle-notify-complete",
                    "Notify when task finishes",
                    "Show an indicator when a long-running agent task completes.",
                    notify_on_complete,
                    Box::new(|wb, _| wb.agent_chat.notify_on_complete = !wb.agent_chat.notify_on_complete),
                ))
                .child(toggle_row(
                    "toggle-notify-approval",
                    "Alert on permission requests",
                    "Highlight the chat when the agent pauses for Allow / Deny approval.",
                    notify_on_approval,
                    Box::new(|wb, _| wb.agent_chat.notify_on_approval = !wb.agent_chat.notify_on_approval),
                ))
                .into_any_element(),
            3 => div()
                .id("settings-context-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_5()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("Context & Memory"))
                .child(div().text_size(px(12.)).text_color(fg_muted).child("Manage context window compaction and workspace context injection."))
                .child(toggle_row(
                    "toggle-auto-compact",
                    "Auto-compaction",
                    "Automatically compact conversation history when context usage exceeds 85%.",
                    auto_compact,
                    Box::new(|wb, _| wb.agent_chat.auto_compact = !wb.agent_chat.auto_compact),
                ))
                .child(toggle_row(
                    "toggle-project-memory",
                    "Project Memory (.rscode/memory.md)",
                    "Inject project-specific instructions and learned conventions into every turn.",
                    memory_enabled,
                    Box::new(|wb, _| wb.agent_chat.memory_enabled = !wb.agent_chat.memory_enabled),
                ))
                .child(toggle_row(
                    "toggle-active-file",
                    "Include active editor file",
                    "Attach the currently open file path as context when prompting.",
                    include_active_file,
                    Box::new(|wb, _| wb.agent_chat.include_active_file = !wb.agent_chat.include_active_file),
                ))
                .child(toggle_row(
                    "toggle-workspace-tree",
                    "Include workspace tree",
                    "Provide top-level workspace folder structure to the agent.",
                    include_workspace_tree,
                    Box::new(|wb, _| wb.agent_chat.include_workspace_tree = !wb.agent_chat.include_workspace_tree),
                ))
                .child(
                    div()
                        .rounded(px(10.))
                        .bg(bg_elevated)
                        .border_1()
                        .border_color(border)
                        .p_3()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child("Compact conversation"))
                                .child(div().text_size(px(11.5)).text_color(fg_muted).child("Summarize older messages to free up context tokens.")),
                        )
                        .child(
                            div()
                                .id("settings-compact-now")
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .px_3()
                                .py_1()
                                .rounded(px(6.))
                                .bg(btn_bg)
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(btn_fg)
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.9))
                                .on_click(cx.listener(|wb, _, _, cx| {
                                    wb.compact_conversation(cx);
                                    wb.agent_chat.account_open = false;
                                    cx.notify();
                                }))
                                .child(self.icon("fold", 12., 12., btn_fg))
                                .child("Compact Now"),
                        ),
                )
                .into_any_element(),
            4 => {
                let rules_on = self.agent_chat.rules_enabled;
                let rules_path = std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(|h| PathBuf::from(h).join(".rscode").join("rules.md"));
                let rules_preview = rules_path
                    .as_ref()
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.chars().take(600).collect::<String>())
                    .unwrap_or_else(|| "No custom rules configured yet. Create ~/.rscode/rules.md to inject instructions into every prompt.".into());
                div()
                    .id("settings-rules-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("Custom Rules"))
                    .child(div().text_size(px(12.)).text_color(fg_muted).child("Global instructions injected into every agent turn from ~/.rscode/rules.md."))
                    .child(toggle_row(
                        "toggle-rules-enabled",
                        "Enable Custom Rules",
                        "Automatically include ~/.rscode/rules.md in system context.",
                        rules_on,
                        Box::new(|wb, _| wb.agent_chat.rules_enabled = !wb.agent_chat.rules_enabled),
                    ))
                    .child(
                        div()
                            .rounded(px(10.))
                            .bg(bg_elevated)
                            .border_1()
                            .border_color(border)
                            .p_3()
                            .text_size(px(11.5))
                            .text_color(fg_muted)
                            .child(rules_preview),
                    )
                    .child(
                        div()
                            .id("settings-open-rules")
                            .self_start()
                            .px_3()
                            .py_1p5()
                            .rounded(px(6.))
                            .bg(btn_bg)
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(btn_fg)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(|wb, _, window, cx| {
                                if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
                                    let p = PathBuf::from(home).join(".rscode").join("rules.md");
                                    if !p.exists() {
                                        if let Some(parent) = p.parent() {
                                            let _ = std::fs::create_dir_all(parent);
                                        }
                                        let _ = std::fs::write(&p, "# Custom Agent Rules\n\n");
                                    }
                                    let url = format!("file:///{}", p.display().to_string().replace('\\', "/"));
                                    wb.open_agent_chat_link(&url, window, cx);
                                    wb.agent_chat.account_open = false;
                                    cx.notify();
                                }
                            }))
                            .child("Open rules.md in Editor"),
                    )
                    .into_any_element()
            }
            5 => {
                let mcp_path = std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(|h| PathBuf::from(h).join(".rscode").join("mcp.json"));
                let mut servers: Vec<(String, String)> = Vec::new();
                if let Some(p) = &mcp_path
                    && let Ok(raw) = std::fs::read_to_string(p)
                    && let Ok(val) = serde_json::from_str::<Value>(&raw)
                    && let Some(obj) = val.get("mcpServers").and_then(|v| v.as_object())
                {
                    for (name, cfg) in obj {
                        let cmd = cfg.get("command").and_then(|v| v.as_str()).unwrap_or("(custom)");
                        servers.push((name.clone(), cmd.to_string()));
                    }
                }
                let mut pane = div()
                    .id("settings-mcp-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("MCP Servers"))
                    .child(div().text_size(px(12.)).text_color(fg_muted).child("Model Context Protocol servers configured in ~/.rscode/mcp.json."));
                if servers.is_empty() {
                    pane = pane.child(
                        div()
                            .p_3()
                            .rounded(px(8.))
                            .bg(rgba(0xffffff06))
                            .border_1()
                            .border_color(border)
                            .text_size(px(12.))
                            .text_color(fg_muted)
                            .child("No MCP servers configured yet. Click below to open ~/.rscode/mcp.json."),
                    );
                } else {
                    for (name, cmd) in servers {
                        pane = pane.child(
                            div()
                                .rounded(px(10.))
                                .bg(bg_elevated)
                                .border_1()
                                .border_color(border)
                                .p_3()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(self.icon("extensions", 15., 15., accent))
                                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(name)),
                                )
                                .child(div().text_size(px(11.5)).text_color(fg_muted).child(cmd)),
                        );
                    }
                }
                pane = pane.child(
                    div()
                        .id("settings-open-mcp")
                        .self_start()
                        .px_3()
                        .py_1p5()
                        .rounded(px(6.))
                        .bg(btn_bg)
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(btn_fg)
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .on_click(cx.listener(|wb, _, window, cx| {
                            if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
                                let p = PathBuf::from(home).join(".rscode").join("mcp.json");
                                if !p.exists() {
                                    if let Some(parent) = p.parent() {
                                        let _ = std::fs::create_dir_all(parent);
                                    }
                                    let _ = std::fs::write(&p, "{\n  \"mcpServers\": {}\n}\n");
                                }
                                let url = format!("file:///{}", p.display().to_string().replace('\\', "/"));
                                wb.open_agent_chat_link(&url, window, cx);
                                wb.agent_chat.account_open = false;
                                cx.notify();
                            }
                        }))
                        .child("Open mcp.json in Editor"),
                );
                pane.into_any_element()
            }
            6 => {
                let default_prov = self.agent_chat.selected_provider.unwrap_or("");
                let active_prov: &str = match self.agent_chat.usage_view_provider.as_deref() {
                    Some("all") => "",
                    Some(p) => p,
                    None => default_prov,
                };
                let is_credit_only = matches!(active_prov, "deepseek" | "openrouter" | "xai" | "groq" | "ollama");
                let pref_mode = self.agent_chat.usage_billing_mode;
                let configs = load_provider_configs();
                let resolved_mode = resolve_usage_mode(active_prov, if is_credit_only { 0 } else { pref_mode }, &configs);
                let tok = usage_summary(&self.agent_chat.usage_entries, active_prov);
                let cost = estimate_cost_usd(&self.agent_chat.usage_entries, active_prov);
                let mut prov_pills = div().flex().flex_wrap().gap_1p5();
                for (pid, plabel) in [
                    ("all", "All"),
                    ("gemini", "Gemini"),
                    ("anthropic", "Claude"),
                    ("openai", "OpenAI"),
                    ("deepseek", "DeepSeek"),
                    ("openrouter", "OpenRouter"),
                    ("groq", "Groq"),
                    ("xai", "xAI"),
                    ("ollama", "Ollama"),
                ] {
                    let sel = (pid == "all" && active_prov.is_empty()) || active_prov == pid;
                    prov_pills = prov_pills.child(
                        div()
                            .id(gpui::SharedString::from(format!("usage-prov-{pid}")))
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .bg(if sel { btn_bg } else { rgba(0xffffff0f) })
                            .border_1()
                            .border_color(if sel { btn_bg } else { border })
                            .text_size(px(11.))
                            .font_weight(if sel { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                            .text_color(if sel { btn_fg } else { fg_muted })
                            .cursor_pointer()
                            .on_click(cx.listener(move |wb, _, _, cx| {
                                wb.agent_chat.usage_view_provider = Some(pid.to_string());
                                wb.agent_chat.live_balance = None;
                                wb.agent_chat.live_balance_ts = 0;
                                if pid == "deepseek" || pid == "openrouter" {
                                    wb.refresh_provider_balance_for(pid.to_string(), cx);
                                }
                                cx.notify();
                            }))
                            .child(plabel),
                    );
                }
                let mut pane = div()
                    .id("settings-usage-body")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_x_hidden()
                    .overflow_y_scroll()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3p5()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("Usage & Balance"))
                    .child(prov_pills)
                    .child(div().text_size(px(12.)).text_color(fg_muted).child(if active_prov.is_empty() {
                        "No provider selected. Choose a provider above to inspect its usage and balance.".to_string()
                    } else {
                        format!("Local usage recorded for {active_prov}. Stored in ~/.rscode/usage.json.")
                    }));
                let configured = !active_prov.is_empty() && is_provider_configured(active_prov, &configs);
                if !configured {
                    pane = pane.child(
                        div()
                            .p_3()
                            .rounded(px(8.))
                            .bg(bg_elevated)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(div().min_w_0().flex_1().text_size(px(12.)).text_color(fg_muted).child(if active_prov.is_empty() {
                                "No provider selected. Add or select a provider to view usage.".to_string()
                            } else {
                                format!("{active_prov} is not configured yet. Connect it in Providers to track usage.")
                            }))
                            .child(
                                div()
                                    .id("usage-goto-providers")
                                    .flex_shrink_0()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(accent)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .on_click(cx.listener(|wb, _, _, cx| {
                                        wb.agent_chat.settings_tab = 0;
                                        cx.notify();
                                    }))
                                    .child("Go to Providers →"),
                            ),
                    );
                } else {
                if active_prov == "deepseek" || active_prov == "openrouter" {
                    let balance_text = if self.agent_chat.live_balance_loading {
                        "Fetching balance...".to_string()
                    } else {
                        self.agent_chat.live_balance.clone().unwrap_or_else(|| "Not fetched yet".to_string())
                    };
                    let billing = provider_billing_url(active_prov);
                    let card = div()
                        .p_3()
                        .rounded(px(8.))
                        .bg(bg_elevated)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().text_size(px(11.)).text_color(fg_muted).child("Live Account Balance"))
                                .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child(balance_text)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when_some(billing, |el, (lbl, url)| {
                                    el.child(
                                        div()
                                            .id("usage-billing-link")
                                            .text_size(px(11.))
                                            .text_color(accent)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .on_click(cx.listener(move |wb, _, window, cx| {
                                                wb.open_agent_chat_link(url, window, cx);
                                            }))
                                            .child(format!("{lbl} →")),
                                    )
                                })
                                .child(
                                    div()
                                        .id("usage-balance-refresh")
                                        .p_1p5()
                                        .rounded(px(6.))
                                        .bg(btn_bg)
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.9))
                                        .on_click(cx.listener(|wb, _, _, cx| {
                                            let prov = match wb.agent_chat.usage_view_provider.as_deref() {
                                                Some("all") => String::new(),
                                                Some(p) => p.to_string(),
                                                None => wb.agent_chat.selected_provider.unwrap_or("").to_string(),
                                            };
                                            wb.refresh_provider_balance_for(prov, cx);
                                        }))
                                        .child(self.icon("refresh", 13., 13., btn_fg)),
                                ),
                        );
                    pane = pane.child(card);
                } else if let Some((lbl, url)) = provider_billing_url(active_prov) {
                    let is_gemini = active_prov == "gemini";
                    pane = pane.child(
                        div()
                            .p_3()
                            .rounded(px(8.))
                            .bg(bg_elevated)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(div().min_w_0().flex_1().text_size(px(11.5)).text_color(fg_muted).child(if is_gemini {
                                "Rate limits, quota, and AI credits are managed in Google AI Studio."
                            } else {
                                "Live credit balance is not exposed via standard API key for this provider."
                            }))
                            .child(
                                div()
                                    .id("usage-billing-link")
                                    .flex_shrink_0()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(accent)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .on_click(cx.listener(move |wb, _, window, cx| {
                                        wb.open_agent_chat_link(url, window, cx);
                                    }))
                                    .child(if is_gemini {
                                        format!("View quota & billing in {lbl} →")
                                    } else {
                                        format!("Check credits in {lbl} →")
                                    }),
                            ),
                    );
                }
                if active_prov.is_empty() {
                    pane = pane.child(
                        div()
                            .p_3()
                            .rounded(px(8.))
                            .bg(bg_elevated)
                            .border_1()
                            .border_color(border)
                            .text_size(px(12.))
                            .text_color(fg_muted)
                            .child("No provider selected. Select a provider above to view balance and usage."),
                    );
                } else if active_prov == "ollama" {
                    pane = pane.child(
                        div()
                            .p_3()
                            .rounded(px(8.))
                            .bg(bg_elevated)
                            .border_1()
                            .border_color(border)
                            .text_size(px(12.))
                            .text_color(fg_muted)
                            .child("Local model (Ollama) — no remote credit or rate limits."),
                    );
                } else {
                    let is_gemini = active_prov == "gemini";
                    let stat = |label: &'static str, cost_v: f64, tok_v: u64| {
                        div()
                            .flex_1()
                            .p_3()
                            .rounded(px(8.))
                            .bg(bg_elevated)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_size(px(11.)).text_color(fg_muted).child(label))
                            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child(if is_gemini {
                                format_tokens(tok_v as u32)
                            } else {
                                format!("${cost_v:.2}")
                            }))
                            .child(div().text_size(px(10.5)).text_color(fg_muted).child(if is_gemini {
                                format!("~${cost_v:.2} est.")
                            } else {
                                format!("{} tok", format_tokens(tok_v as u32))
                            }))
                    };
                    pane = pane.child(
                        div()
                            .flex()
                            .gap_2p5()
                            .child(stat("Today (24h)", cost.1, tok.1))
                            .child(stat("Weekly (7d)", cost.2, tok.2))
                            .child(stat("Monthly (30d)", cost.3, tok.3)),
                    );
                }
                }
                pane.child(
                    div()
                        .id("settings-usage-reset")
                        .self_start()
                        .px_3()
                        .py_1p5()
                        .rounded(px(6.))
                        .bg(rgba(0xf8514918))
                        .border_1()
                        .border_color(rgba(0xf8514944))
                        .text_size(px(11.5))
                        .text_color(rgba(0xf85149ff))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xf8514933)))
                        .on_click(cx.listener(|wb, _, _, cx| {
                            wb.agent_chat.usage_entries.clear();
                            save_usage(&wb.agent_chat.usage_entries);
                            cx.notify();
                        }))
                        .child("Reset Usage"),
                )
                .into_any_element()
            }
            7 => {
                let skills = discover_skills();
                let mut pane = div()
                    .id("settings-skills-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("Agent Skills"))
                                    .child(div().px_1p5().py(px(1.)).rounded(px(8.)).bg(rgba(0xffffff12)).text_size(px(10.5)).text_color(fg_muted).child(format!("{}", skills.len()))),
                            )
                            .child(
                                div()
                                    .id("settings-new-skill")
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(6.))
                                    .bg(btn_bg)
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(btn_fg)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.9))
                                    .on_click(cx.listener(|wb, _, window, cx| {
                                        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
                                            let p = PathBuf::from(home).join(".rscode").join("skills").join("custom-skill").join("SKILL.md");
                                            if !p.exists() {
                                                if let Some(parent) = p.parent() {
                                                    let _ = std::fs::create_dir_all(parent);
                                                }
                                                let _ = std::fs::write(&p, "---\nname: custom-skill\ndescription: Describe when the agent should use this skill.\n---\n\n# Instructions\n");
                                            }
                                            let url = format!("file:///{}", p.display().to_string().replace('\\', "/"));
                                            wb.open_agent_chat_link(&url, window, cx);
                                            wb.agent_chat.account_open = false;
                                            cx.notify();
                                        }
                                    }))
                                    .child("New Skill"),
                            ),
                    )
                    .child(div().text_size(px(12.)).text_color(fg_muted).child("Skills discovered from ~/.rscode/skills, ~/.gemini/config/skills, and ~/.agents/skills."));
                for (si, (slug, desc, path)) in skills.into_iter().enumerate() {
                    let enabled = !self.agent_chat.disabled_skills.iter().any(|d| d == &slug);
                    let slug_toggle = slug.clone();
                    let path_url = format!("file:///{}", path.display().to_string().replace('\\', "/"));
                    pane = pane.child(
                        div()
                            .rounded(px(10.))
                            .bg(bg_elevated)
                            .border_1()
                            .border_color(border)
                            .p_3()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .min_w_0()
                                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(slug))
                                    .child(div().text_size(px(11.)).text_color(fg_muted).child(desc)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .id(("skill-open", si))
                                            .px_2()
                                            .py_1()
                                            .rounded(px(6.))
                                            .bg(rgba(0xffffff0f))
                                            .border_1()
                                            .border_color(border)
                                            .text_size(px(11.))
                                            .text_color(fg_primary)
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(bg_hover))
                                            .on_click(cx.listener(move |wb, _, window, cx| {
                                                wb.open_agent_chat_link(&path_url, window, cx);
                                                wb.agent_chat.account_open = false;
                                                cx.notify();
                                            }))
                                            .child("Open"),
                                    )
                                    .child(
                                        div()
                                            .id(("skill-toggle", si))
                                            .px_2p5()
                                            .py_1()
                                            .rounded(px(6.))
                                            .bg(if enabled { btn_bg } else { rgba(0xffffff12) })
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if enabled { btn_fg } else { fg_muted })
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.9))
                                            .on_click(cx.listener(move |wb, _, _, cx| {
                                                if let Some(pos) = wb.agent_chat.disabled_skills.iter().position(|d| d == &slug_toggle) {
                                                    wb.agent_chat.disabled_skills.remove(pos);
                                                } else {
                                                    wb.agent_chat.disabled_skills.push(slug_toggle.clone());
                                                }
                                                wb.agent_chat.persist_prefs();
                                                cx.notify();
                                            }))
                                            .child(if enabled { "ON" } else { "OFF" }),
                                    ),
                            ),
                    );
                }
                pane.into_any_element()
            }
            _ => body.into_any_element(),
        };

        let nav_items: [(u8, &str, &str); 8] = [
            (0, "plug", "Providers"),
            (1, "shield", "Auto-Approve"),
            (2, "bell", "Notifications"),
            (3, "layers", "Context"),
            (4, "book", "Rules"),
            (5, "extensions", "MCP"),
            (6, "dashboard", "Usage"),
            (7, "sparkle", "Skills"),
        ];
        let mut sidebar = div()
            .w(px(176.))
            .flex_shrink_0()
            .border_r_1()
            .border_color(border)
            .p_2p5()
            .flex()
            .flex_col()
            .gap_1();
        for (tab_id, icon_name, label) in nav_items {
            let selected = active_tab == tab_id;
            sidebar = sidebar.child(
                div()
                    .id(gpui::SharedString::from(format!("settings-tab-{tab_id}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2p5()
                    .py_2()
                    .rounded(px(6.))
                    .when(selected, |el| el.bg(bg_hover).border_l_2().border_color(accent))
                    .text_size(px(12.5))
                    .font_weight(if selected { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                    .text_color(if selected { fg_primary } else { fg_muted })
                    .cursor_pointer()
                    .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                    .on_click(cx.listener(move |wb, _, _, cx| {
                        wb.agent_chat.settings_tab = tab_id;
                        cx.notify();
                    }))
                    .child(self.icon(icon_name, 14., 14., if selected { accent } else { fg_muted }))
                    .child(label),
            );
        }

        Some(
            div()
                .id("providers-modal-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000088))
                .flex()
                .items_center()
                .justify_center()
                .track_focus(&focus_handle)
                .capture_key_down(cx.listener(|wb, event: &KeyDownEvent, _, cx| {
                    let key = event.keystroke.key.as_str();
                    let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                    if let Some(edit_id) = wb.agent_chat.editing_provider {
                        let target = if wb.agent_chat.provider_field_focus == 0 {
                            &mut wb.agent_chat.provider_key_input
                        } else {
                            &mut wb.agent_chat.provider_url_input
                        };
                        if ctrl && key == "v" {
                            if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                                target.push_str(text.trim_end_matches(&['\r', '\n'][..]));
                            }
                        } else if ctrl && key == "c" {
                            cx.write_to_clipboard(ClipboardItem::new_string(target.clone()));
                        } else if ctrl && key == "x" {
                            cx.write_to_clipboard(ClipboardItem::new_string(target.clone()));
                            target.clear();
                        } else if ctrl && (key == "backspace" || key == "delete") {
                            target.clear();
                        } else if key == "tab" {
                            wb.agent_chat.provider_field_focus = if wb.agent_chat.provider_field_focus == 0 { 1 } else { 0 };
                        } else if key == "backspace" || key == "delete" {
                            target.pop();
                        } else if key == "escape" {
                            wb.agent_chat.editing_provider = None;
                        } else if key == "enter" {
                            let cfg = ProviderConfig {
                                api_key: wb.agent_chat.provider_key_input.trim().to_string(),
                                base_url: wb.agent_chat.provider_url_input.trim().to_string(),
                                disabled: false,
                            };
                            wb.agent_chat.provider_configs.insert(edit_id.to_string(), cfg);
                            save_provider_configs(&wb.agent_chat.provider_configs);
                            wb.agent_chat.selected_provider = Some(edit_id);
                            wb.agent_chat.editing_provider = None;
                            wb.agent_chat.account_open = false;
                            wb.agent_chat.models_status = format!("Querying {edit_id}...");
                            wb.agent_chat.models.clear();
                        } else if let Some(ch) = &event.keystroke.key_char {
                            target.push_str(ch);
                        }
                        cx.stop_propagation();
                        cx.notify();
                    } else if key == "escape" {
                        wb.agent_chat.account_open = false;
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, _, cx| {
                    wb.agent_chat.account_open = false;
                    wb.agent_chat.editing_provider = None;
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child(
                    div()
                        .id("providers-modal-card")
                        .w(px(780.))
                        .h(px(560.))
                        .rounded(px(12.))
                        .bg(bg_surface)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .px_5()
                                .py_3p5()
                                .border_b_1()
                                .border_color(border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(self.icon("settings-gear", 16., 16., accent))
                                        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child("Agent Settings")),
                                )
                                .child(
                                    div()
                                        .id("providers-modal-close")
                                        .p_1()
                                        .rounded(px(6.))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(bg_hover))
                                        .on_click(cx.listener(|wb, _, _, cx| {
                                            wb.agent_chat.account_open = false;
                                            wb.agent_chat.editing_provider = None;
                                            cx.notify();
                                        }))
                                        .child(self.icon("close", 15., 15., fg_muted)),
                                ),
                        )
                        .child(div().flex().flex_1().min_h_0().child(sidebar).child(content_pane)),
                )
                .children(connect_dialog)
                .into_any_element(),
        )
    }

    fn commit_rename(&mut self) {
        if self.agent_chat.renaming_title || self.agent_chat.renaming_in_sidebar {
            let new_title = self.agent_chat.rename_box.value.trim().to_string();
            let idx = self
                .agent_chat
                .renaming_conv
                .unwrap_or(self.agent_chat.active_conv)
                .min(self.agent_chat.conversations.len().saturating_sub(1));
            if !new_title.is_empty()
                && let Some(c) = self.agent_chat.conversations.get_mut(idx)
            {
                c.title = new_title;
                save_conversations(&self.agent_chat.conversations);
            }
            self.agent_chat.renaming_title = false;
            self.agent_chat.renaming_in_sidebar = false;
            self.agent_chat.renaming_conv = None;
        }
    }

    pub(in crate::workbench) fn agent_chat_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.agent_chat.auto_loaded {
            self.agent_chat.auto_loaded = true;
            if !self.agent_chat.provider_configs.is_empty() {
                let ids: [&'static str; 8] = ["gemini", "anthropic", "openai", "deepseek", "openrouter", "groq", "xai", "ollama"];
                let preferred = self.agent_chat.selected_provider.filter(|id| self.agent_chat.provider_configs.contains_key(*id));
                if let Some(first_id) = preferred.or_else(|| ids.iter().copied().find(|id| self.agent_chat.provider_configs.contains_key(*id))) {
                    let cfgs = self.agent_chat.provider_configs.clone();
                    self.agent_chat.selected_provider = Some(first_id);
                    self.agent_chat.models_status = format!("Querying {first_id}...");
                    cx.spawn(async move |this, cx| {
                        let result = cx.background_executor().spawn(async move { fetch_gemini_models(&cfgs) }).await;
                        let _ = this.update(cx, |wb, cx| {
                            match result {
                                Ok(list) => {
                                    for id in ["gemini", "anthropic", "openai", "deepseek", "openrouter", "groq", "xai", "ollama"] {
                                        if wb.agent_chat.provider_configs.contains_key(id) {
                                            let has_any = list.iter().any(|m| m.provider == id);
                                            wb.agent_chat.provider_status.insert(id.to_string(), has_any);
                                        }
                                    }
                                    let filtered: Vec<ModelEntry> = list.into_iter().filter(|m| m.provider == first_id).collect();
                                    let count = filtered.len();
                                    let mut tiers = vec![1; count];
                                    let restored_idx = filtered.iter().position(|m| m.id == wb.agent_chat.saved_model_id).unwrap_or(0);
                                    if let Some(slot) = tiers.get_mut(restored_idx) {
                                        *slot = wb.agent_chat.saved_tier;
                                    }
                                    wb.agent_chat.model_tiers = tiers;
                                    wb.agent_chat.models = filtered;
                                    wb.agent_chat.model_index = restored_idx;
                                    wb.agent_chat.models_status = if count == 0 {
                                        format!("No models in {first_id} (revisa key/URL)")
                                    } else {
                                        format!("{count} models from {first_id}")
                                    };
                                }
                                Err(err) => {
                                    wb.agent_chat.provider_status.insert(first_id.to_string(), false);
                                    wb.agent_chat.models_status = err;
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
        }
        let focus = self.agent_chat.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        let is_focused = self.agent_chat.input_focus.is_focused(window);
        let bg_panel = self.color("sideBar.background");
        let bg_surface = self.color("editor.background");
        let bg_elevated = rgba(0xffffff10);
        let bg_input = self.color("input.background");
        let bg_hover = self.color("list.hoverBackground");
        let border = self.color("sideBar.border");
        let border_input = self.color("input.border");
        let fg_primary = self.color("foreground");
        let fg_muted = self.color("descriptionForeground");
        let fg_meta = rgba(0xffffff94);
        let btn_bg = self.color("button.background");
        let btn_fg = self.color("button.foreground");

        let has_key = std::env::var("GEMINI_API_KEY").is_ok_and(|k| !k.trim().is_empty());
        let models_len = self.agent_chat.models.len();
        let active_idx = if models_len == 0 { 0 } else { self.agent_chat.model_index % models_len };
        let active_model = self.agent_chat.models.get(active_idx).cloned().unwrap_or_else(|| ModelEntry {
            id: String::new(),
            name: self.agent_chat.selected_provider.unwrap_or("Select provider").to_string(),
            brand: "none",
            provider: "",
            enabled: false,
            is_new: false,
            context_limit: 128_000,
        });
        let active_tier_idx = *self.agent_chat.model_tiers.get(active_idx).unwrap_or(&1);
        let model_tier = TIERS[active_tier_idx % TIERS.len()];
        let (mode_label, _) = MODES[self.agent_chat.mode_index % MODES.len()];
        let active_conv_idx = self.agent_chat.active_conv.min(self.agent_chat.conversations.len().saturating_sub(1));
        let active_title = self.agent_chat.conversations.get(active_conv_idx).map(|c| c.title.clone()).unwrap_or_else(|| "RSCode".into());
        let model_menu_open = self.agent_chat.model_menu_open;
        let mode_menu_open = self.agent_chat.mode_menu_open;
        let context_menu_open = self.agent_chat.context_menu_open;
        let sidebar_open = self.agent_chat.sidebar_open;
        let search_open = self.agent_chat.search_open;
        let account_open = self.agent_chat.account_open;
        let hovered_model = self.agent_chat.hovered_model;
        let models_status = self.agent_chat.models_status.clone();
        let sending = self.agent_chat.sending;
        let draft_text = self.agent_chat.draft.clone();
        let search_query = self.agent_chat.search_query.clone();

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
                                wb.agent_chat.sidebar_open = !wb.agent_chat.sidebar_open;
                                wb.agent_chat.search_open = false;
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
                                wb.agent_chat.search_open = !wb.agent_chat.search_open;
                                wb.agent_chat.sidebar_open = false;
                                if wb.agent_chat.search_open
                                    && let Some(fh) = wb.agent_chat.focus.clone()
                                {
                                    window.focus(&fh, cx);
                                }
                                cx.notify();
                            }))
                            .child(self.icon("search", 14., 14., fg_muted)),
                    )
                    .child(if self.agent_chat.renaming_title {
                        let rename_focused = self.agent_chat.rename_focus.is_focused(window);
                        div()
                            .id("gemini-title-edit")
                            .w(px(190.))
                            .h(px(24.))
                            .px_1p5()
                            .flex()
                            .items_center()
                            .rounded(px(4.))
                            .bg(bg_elevated)
                            .border_1()
                            .border_color(rgba(0x6c8ae4ff))
                            .text_size(px(12.5))
                            .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                                window.focus(&wb.agent_chat.rename_focus, cx);
                                cx.stop_propagation();
                            }))
                            .on_key_down(cx.listener(|wb, event: &KeyDownEvent, _, cx| {
                                let k = event.keystroke.key.as_str();
                                if k == "enter" {
                                    let new_title = wb.agent_chat.rename_box.value.trim().to_string();
                                    if !new_title.is_empty() {
                                        let idx = wb.agent_chat.active_conv.min(wb.agent_chat.conversations.len().saturating_sub(1));
                                        if let Some(c) = wb.agent_chat.conversations.get_mut(idx) {
                                            c.title = new_title;
                                            save_conversations(&wb.agent_chat.conversations);
                                        }
                                    }
                                    wb.agent_chat.renaming_title = false;
                                    cx.stop_propagation();
                                    cx.notify();
                                } else if k == "escape" {
                                    wb.agent_chat.renaming_title = false;
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            }))
                            .child(self.input_text(
                                InputId::AiChatRename,
                                InputLook {
                                    password: false,
                                    placeholder: Some("Conversation title".into()),
                                    focused: rename_focused,
                                },
                                cx,
                            ))
                            .into_any_element()
                    } else {
                        let title_for_click = active_title.clone();
                        div()
                            .id("gemini-conv-title")
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(4.))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg_primary)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .on_click(cx.listener(move |wb, _, window, cx| {
                                wb.agent_chat.rename_box.set_value(title_for_click.clone());
                                wb.agent_chat.rename_box.select_all();
                                wb.agent_chat.renaming_title = true;
                                window.focus(&wb.agent_chat.rename_focus, cx);
                                cx.notify();
                            }))
                            .child(active_title)
                            .into_any_element()
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("gemini-conv-menu-btn")
                            .p_1()
                            .rounded(px(6.))
                            .when(self.agent_chat.conv_menu_open, |el| el.bg(bg_hover))
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .on_click(cx.listener(|wb, _, _, cx| {
                                wb.agent_chat.conv_menu_open = !wb.agent_chat.conv_menu_open;
                                wb.agent_chat.conv_menu_target = None;
                                wb.agent_chat.model_menu_open = false;
                                wb.agent_chat.effort_menu_open = false;
                                wb.agent_chat.mode_menu_open = false;
                                wb.agent_chat.context_menu_open = false;
                                cx.notify();
                            }))
                            .tooltip(self.title_tooltip("Conversation options".to_string()))
                            .child(self.icon("ellipsis", 14., 14., fg_muted)),
                    )
                    .child(
                        div()
                            .id("gemini-account-btn")
                            .p_1()
                            .rounded(px(6.))
                            .when(account_open, |el| el.bg(bg_hover))
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .on_click(cx.listener(|wb, _, _, cx| {
                                wb.agent_chat.account_open = !wb.agent_chat.account_open;
                                cx.notify();
                            }))
                            .tooltip(self.title_tooltip("Agent Settings".to_string()))
                            .child(self.icon("settings-gear", 14., 14., if has_key { rgba(0x4ec970ff) } else { fg_muted })),
                    )
                    .child(
                        div()
                            .id("gemini-new-chat")
                            .p_1()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(bg_hover))
                            .tooltip(self.title_tooltip("New conversation".to_string()))
                            .on_click(cx.listener(|wb, _, _, cx| {
                                wb.agent_chat.conversations.insert(
                                    0,
                                    Conversation { title: "New conversation".into(), folder: String::new(), pinned: false, updated: "now".into(), updated_at: now_unix_secs(), messages: Vec::new(), compacted_summary: None, compacted_up_to: 0 },
                                );
                                wb.agent_chat.active_conv = 0;
                                wb.agent_chat.sidebar_open = false;
                                save_conversations(&wb.agent_chat.conversations);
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
                                wb.set_part_hidden(crate::workbench::layout::Part::AuxiliaryBar, true, cx);
                            }))
                            .child(self.icon("close", 14., 14., fg_muted)),
                    ),
            );

        let messages = self.agent_chat.conversations.get(active_conv_idx).map(|c| c.messages.clone()).unwrap_or_default();
        let max_y = f32::from(self.agent_chat.scroll_handle.max_offset().y);
        let cur_y = (-f32::from(self.agent_chat.scroll_handle.offset().y)).clamp(0.0, max_y.max(0.0));
        let view_h = f32::from(self.agent_chat.scroll_handle.bounds().size.height).max(1.0);
        if !self.agent_chat.initial_scrolled && !messages.is_empty() && max_y > 0.0 {
            self.agent_chat.scroll_handle.scroll_to_bottom();
            self.agent_chat.initial_scrolled = true;
        }
        let sb_active = self.agent_chat.scrollbar_hovered || self.agent_chat.scrollbar_dragging;
        let sb_origin_y = f32::from(self.agent_chat.scroll_handle.bounds().origin.y);
        let sb_total_h = view_h + max_y;
        let sb_thumb_h = (view_h * (view_h / sb_total_h.max(1.0))).clamp(24.0_f32.min(view_h), view_h);
        let sb_track_h = (view_h - sb_thumb_h).max(0.0);
        let scrollbar_thumb = (max_y > 1.0).then(|| {
            let thumb_h = sb_thumb_h;
            let track_h = sb_track_h;
            let thumb_top = if max_y > 0.0 { (cur_y / max_y) * track_h } else { 0.0 };
            let thumb_w = if sb_active { 8.0 } else { 5.0 };
            let thumb_bg = if sb_active { rgba(0xffffff66) } else { rgba(0xffffff38) };
            let origin_y = sb_origin_y;
            div()
                .id("gemini-scrollbar-track")
                .absolute()
                .right_0()
                .top_0()
                .bottom_0()
                .w(px(14.))
                .bg(bg_panel)
                .cursor_pointer()
                .on_hover(cx.listener(|wb, hovered: &bool, _, cx| {
                    wb.agent_chat.scrollbar_hovered = *hovered;
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(move |wb, event: &gpui::MouseDownEvent, _, cx| {
                    wb.agent_chat.scrollbar_dragging = true;
                    let rel_y = (f32::from(event.position.y) - origin_y - thumb_h * 0.5).clamp(0.0, track_h.max(1.0));
                    let target_y = if track_h > 0.0 { (rel_y / track_h) * max_y } else { 0.0 };
                    wb.agent_chat.scroll_handle.set_offset(gpui::point(px(0.), px(-target_y)));
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child(
                    div()
                        .absolute()
                        .right(px(2.))
                        .top(px(thumb_top))
                        .w(px(thumb_w))
                        .h(px(thumb_h))
                        .rounded(px(4.))
                        .bg(thumb_bg),
                )
        });
        let scroll_bottom_btn = (max_y > 20.0 && (max_y - cur_y) > 40.0).then(|| {
            div()
                .id("gemini-scroll-bottom")
                .absolute()
                .right(px(14.))
                .bottom(px(12.))
                .w(px(28.))
                .h(px(28.))
                .rounded(px(14.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(bg_hover))
                .on_click(cx.listener(|wb, _, _, cx| {
                    wb.agent_chat.scroll_handle.scroll_to_bottom();
                    cx.notify();
                }))
                .child(self.icon("arrow-down", 14., 14., fg_primary))
        });
        let mut body = div().id("gemini-chat-scroll").flex_1().min_w_0().flex().flex_col().gap(px(18.)).pl_4().pr(px(22.)).py_4().overflow_x_hidden().overflow_y_scroll().track_scroll(&self.agent_chat.scroll_handle);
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
                    .when(self.agent_chat.models.is_empty(), |el| el.child(div().text_size(px(11.5)).text_color(fg_muted).child(models_status.clone())))
                    .child(div().pt_2().text_size(px(10.5)).text_color(fg_muted).child("Shift+Tab effort | Up/Down history | / commands | @ context | ! shell")),
            );
        } else {
            let (known_files, known_files_hash) = collect_conversation_file_paths(&messages);
            self.text_selection.begin(MARKDOWN_TEXTS);
            let md_style = MarkdownStyle {
                font_size: 13.0,
                line_height: 21.5,
                foreground: rgba(COL_TEXT).into(),
                link_foreground: rgba(COL_FILE).into(),
                action_handler: Some(Self::open_agent_chat_link),
                code_foreground: Some(rgba(COL_DIR).into()),
                code_background: Some(rgba(0xffffff0f).into()),
                selectable: true,
                code_font: None,
            };
            let code_md_style = MarkdownStyle { font_size: 12.0, line_height: 18.0, ..md_style };
            for (idx, msg) in messages.iter().enumerate() {
                if msg.is_user {
                    let mut bubble = div()
                        .max_w(gpui::relative(0.85))
                        .min_w_0()
                        .px(px(13.))
                        .py(px(9.))
                        .rounded(px(12.))
                        .bg(bg_elevated)
                        .border_1()
                        .border_color(border)
                        .cursor_text()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.blur(cx);
                        });
                    let mut chip_seq = 0usize;
                    for (li, line) in msg.text.split('\n').enumerate() {
                        if line.trim().is_empty() {
                            bubble = bubble.child(div().h(px(6.)));
                            continue;
                        }
                        if line.contains("](file:///") {
                            let mut row = div().flex().flex_wrap().items_center().gap_1().w_full().min_w_0();
                            let mut rest = line;
                            while let Some(lb) = rest.find('[') {
                                let before = &rest[..lb];
                                if !before.trim().is_empty() {
                                    row = row.child(div().text_size(px(13.)).text_color(fg_primary).child(before.to_string()));
                                }
                                let after_lb = &rest[lb + 1..];
                                if let Some(rb) = after_lb.find("](file:///") {
                                    let fname = &after_lb[..rb];
                                    let after_url = &after_lb[rb + 2..];
                                    if let Some(rp) = after_url.find(')') {
                                        let furl = after_url[..rp].to_string();
                                        let lower = fname.to_ascii_lowercase();
                                        let is_exe = lower.ends_with(".exe")
                                            || lower.ends_with(".dll")
                                            || lower.ends_with(".bin")
                                            || lower.ends_with(".msi")
                                            || lower.ends_with(".app");
                                        let icon_el: gpui::AnyElement = if is_exe {
                                            self.icon("settings-gear", 13., 13., rgba(0x8b949eff)).into_any_element()
                                        } else {
                                            let p = std::path::Path::new(fname);
                                            let lang = self.languages.language_of(p, "");
                                            self.file_icons
                                                .as_ref()
                                                .and_then(|icons| icons.file_icon(p, lang, self.theme.kind, 13., 16., rgba(0x8b949eff).into()))
                                                .map(|d| d.into_any_element())
                                                .unwrap_or_else(|| self.icon("file", 13., 13., rgba(0x8b949eff)).into_any_element())
                                        };
                                        let cid = idx * 1000 + chip_seq;
                                        chip_seq += 1;
                                        let tip_path = furl.strip_prefix("file:///").unwrap_or(&furl).replace("%20", " ");
                                        row = row.child(
                                            div()
                                                .id(("user-file-chip", cid))
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .cursor_pointer()
                                                .tooltip(self.title_tooltip(tip_path))
                                                .hover(|s| s.opacity(0.85))
                                                .on_click(cx.listener(move |wb, _, window, cx| {
                                                    wb.open_agent_chat_link(&furl, window, cx);
                                                }))
                                                .child(icon_el)
                                                .child(
                                                    div()
                                                        .text_size(px(13.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(rgba(0x6c8ae4ff))
                                                        .child(fname.to_string()),
                                                ),
                                        );
                                        rest = &after_url[rp + 1..];
                                        continue;
                                    }
                                }
                                row = row.child(div().text_size(px(13.)).text_color(fg_primary).child("["));
                                rest = after_lb;
                            }
                            if !rest.trim().is_empty() {
                                row = row.child(div().text_size(px(13.)).text_color(fg_primary).child(rest.to_string()));
                            }
                            bubble = bubble.child(row);
                        } else {
                            let blocks = crate::markdown::parse(&crate::markdown::MarkdownString {
                                value: line,
                                is_trusted: &Value::Bool(false),
                                support_theme_icons: false,
                                support_html: false,
                            });
                            let line_md = self.markdown_blocks(&format!("ai-user-{idx}-{li}"), &blocks, md_style, "", cx);
                            bubble = bubble.child(line_md);
                        }
                    }
                    body = body.child(div().flex().justify_end().w_full().min_w_0().child(bubble));
                } else {
                    let mut card = div().flex().flex_col().gap(px(10.)).w_full();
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
                                    if let Some(m) = wb.agent_chat.conversations.get_mut(active_conv_idx).and_then(|c| c.messages.get_mut(idx)) {
                                        m.thought_open = !m.thought_open;
                                        cx.notify();
                                    }
                                }))
                                .child(div().flex().items_center().gap_1().text_size(px(11.5)).text_color(fg_meta).child(worked.clone()).child(self.icon(chevron, 12., 12., fg_meta)))
                                .when(open, |el| {
                                    let Some(text) = msg.thought.as_deref() else { return el };
                                    let mut box_el = div()
                                        .pl_3()
                                        .pt_0p5()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .text_size(px(11.5))
                                        .text_color(fg_meta);
                                    for line in text.lines().filter(|l| !l.trim().is_empty()) {
                                        box_el = box_el.child(div().child(line.to_string()));
                                    }
                                    el.child(box_el)
                                }),
                        );
                    }
                    for (b_idx, block) in parse_markdown_blocks(&msg.text).into_iter().enumerate() {
                        match block {
                            MdBlock::Text(t) => {
                                let linked = linkify_agent_text(&t, &known_files, known_files_hash);
                                let blocks = crate::markdown::parse(&crate::markdown::MarkdownString {
                                    value: &linked,
                                    is_trusted: &Value::Bool(false),
                                    support_theme_icons: true,
                                    support_html: false,
                                });
                                let asst_md = self.markdown_blocks(&format!("ai-asst-{idx}-t-{b_idx}"), &blocks, md_style, "", cx);
                                card = card.child(div().cursor_text().child(asst_md));
                            }
                            MdBlock::Code { lang, content } => {
                                let fenced = format!("```{lang}\n{content}\n```");
                                let blocks = crate::markdown::parse(&crate::markdown::MarkdownString {
                                    value: &fenced,
                                    is_trusted: &Value::Bool(false),
                                    support_theme_icons: false,
                                    support_html: false,
                                });
                                let code_md = self.markdown_blocks(&format!("ai-asst-{idx}-c-{b_idx}"), &blocks, code_md_style, "", cx);
                                let copy_top = content.clone();
                                let copy_bottom = content.clone();
                                let show_bottom = content.lines().count() > 6;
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
                                                        .id(("gemini-code-copy-top", idx * 100 + b_idx))
                                                        .px_1p5()
                                                        .py_0p5()
                                                        .rounded(px(4.))
                                                        .text_size(px(10.5))
                                                        .text_color(fg_muted)
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                                                        .on_click(cx.listener(move |_, _, _, cx| {
                                                            cx.write_to_clipboard(ClipboardItem::new_string(copy_top.clone()));
                                                        }))
                                                        .child("Copy"),
                                                ),
                                        )
                                        .child(div().p_2().cursor_text().child(code_md))
                                        .when(show_bottom, |box_el| {
                                            box_el.child(
                                                div()
                                                    .flex()
                                                    .justify_end()
                                                    .px_2p5()
                                                    .py_1()
                                                    .border_t_1()
                                                    .border_color(border)
                                                    .child(
                                                        div()
                                                            .id(("gemini-code-copy-bot", idx * 100 + b_idx))
                                                            .px_1p5()
                                                            .py_0p5()
                                                            .rounded(px(4.))
                                                            .text_size(px(10.5))
                                                            .text_color(fg_muted)
                                                            .cursor_pointer()
                                                            .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                                cx.write_to_clipboard(ClipboardItem::new_string(copy_bottom.clone()));
                                                            }))
                                                            .child("Copy"),
                                                    ),
                                            )
                                        }),
                                );
                            }
                        }
                    }
                    let copy_msg_text = msg.text.clone();
                    if !msg.changes.is_empty() {
                        let total_added: usize = msg.changes.iter().map(|c| c.added).sum();
                        let total_removed: usize = msg.changes.iter().map(|c| c.removed).sum();
                        let n_files = msg.changes.len();
                        let header_label = if n_files == 1 { "1 file changed".to_string() } else { format!("{n_files} files changed") };
                        let ch_open = msg.changes_open;
                        let ch_chev = if ch_open { "chevron-down" } else { "chevron-right" };
                        let review_paths: Vec<String> = msg.changes.iter().map(|c| c.path.clone()).collect();
                        let mut diff_card = div()
                            .w_full()
                            .rounded(px(10.))
                            .bg(bg_surface)
                            .border_1()
                            .border_color(border)
                            .px_3()
                            .py_2()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .id(("gemini-changes-toggle", idx))
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |wb, _, _, cx| {
                                                if let Some(m) = wb.agent_chat.conversations.get_mut(active_conv_idx).and_then(|c| c.messages.get_mut(idx)) {
                                                    m.changes_open = !m.changes_open;
                                                    cx.notify();
                                                }
                                            }))
                                            .child(div().text_size(px(12.)).text_color(fg_muted).child(header_label))
                                            .child(div().text_size(px(12.)).text_color(rgba(0x3FB950FF)).child(format!("+{total_added}")))
                                            .child(div().text_size(px(12.)).text_color(rgba(0xF85149FF)).child(format!("-{total_removed}")))
                                            .child(self.icon(ch_chev, 12., 12., fg_muted)),
                                    )
                                    .child(
                                        div()
                                            .id(("gemini-changes-review", idx))
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .px_2()
                                            .py_1()
                                            .rounded(px(6.))
                                            .border_1()
                                            .border_color(border)
                                            .text_size(px(11.5))
                                            .text_color(fg_primary)
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(bg_hover))
                                            .on_click(cx.listener(move |wb, _, window, cx| {
                                                for p in &review_paths {
                                                    let norm = p.replace('\\', "/").replace(' ', "%20");
                                                    let uri = if norm.starts_with('/') { format!("file://{norm}") } else { format!("file:///{norm}") };
                                                    wb.open_agent_chat_link(&uri, window, cx);
                                                }
                                            }))
                                            .child(self.icon("file-diff", 12., 12., fg_muted))
                                            .child("Review"),
                                    ),
                            );
                        if ch_open {
                            for (c_idx, ch) in msg.changes.iter().enumerate() {
                                let name = ch.path.rsplit(['/', '\\']).next().unwrap_or(&ch.path).to_string();
                                let open_path = ch.path.clone();
                                let rev_path = ch.path.clone();
                                let rev_before = ch.before.clone();
                                diff_card = diff_card.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .pt_1()
                                        .border_t_1()
                                        .border_color(border)
                                        .child(
                                            div()
                                                .id(("gemini-change-file", idx * 100 + c_idx))
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |wb, _, window, cx| {
                                                    let norm = open_path.replace('\\', "/").replace(' ', "%20");
                                                    let uri = if norm.starts_with('/') { format!("file://{norm}") } else { format!("file:///{norm}") };
                                                    wb.open_agent_chat_link(&uri, window, cx);
                                                }))
                                                .child(div().text_size(px(11.5)).text_color(rgba(COL_FILE)).child(name))
                                                .child(div().text_size(px(11.)).text_color(rgba(0x3FB950FF)).child(format!("+{}", ch.added)))
                                                .child(div().text_size(px(11.)).text_color(rgba(0xF85149FF)).child(format!("-{}", ch.removed))),
                                        )
                                        .child(
                                            div()
                                                .id(("gemini-change-revert", idx * 100 + c_idx))
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(px(4.))
                                                .text_size(px(10.5))
                                                .text_color(fg_muted)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(bg_hover).text_color(rgba(0xF85149FF)))
                                                .on_click(cx.listener(move |wb, _, _, cx| {
                                                    if let Some(orig) = &rev_before {
                                                        let _ = std::fs::write(&rev_path, orig);
                                                    } else {
                                                        let _ = std::fs::remove_file(&rev_path);
                                                    }
                                                    if let Some(m) = wb.agent_chat.conversations.get_mut(active_conv_idx).and_then(|c| c.messages.get_mut(idx)) {
                                                        m.changes.retain(|x| x.path != rev_path);
                                                    }
                                                    save_conversations(&wb.agent_chat.conversations);
                                                    cx.notify();
                                                }))
                                                .child("Revert"),
                                        ),
                                );
                            }
                        }
                        card = card.child(diff_card);
                    }
                    let fb = msg.feedback;
                    card = card.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .pt_1()
                            .child(
                                div()
                                    .id(("gemini-copy-msg", idx))
                                    .p_1()
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(bg_hover))
                                    .tooltip(self.title_tooltip("Copy".to_string()))
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(copy_msg_text.clone()));
                                    }))
                                    .child(self.icon("copy", 13., 13., fg_meta)),
                            )
                            .child(
                                div()
                                    .id(("gemini-fb-good", idx))
                                    .p_1()
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(bg_hover))
                                    .tooltip(self.title_tooltip("Good response".to_string()))
                                    .on_click(cx.listener(move |wb, _, _, cx| {
                                        if let Some(m) = wb.agent_chat.conversations.get_mut(active_conv_idx).and_then(|c| c.messages.get_mut(idx)) {
                                            m.feedback = if m.feedback == 1 { 0 } else { 1 };
                                        }
                                        save_conversations(&wb.agent_chat.conversations);
                                        cx.notify();
                                    }))
                                    .child(self.icon("thumbsup", 13., 13., if fb == 1 { rgba(0x3FB950FF) } else { fg_meta })),
                            )
                            .child(
                                div()
                                    .id(("gemini-fb-bad", idx))
                                    .p_1()
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(bg_hover))
                                    .tooltip(self.title_tooltip("Bad response".to_string()))
                                    .on_click(cx.listener(move |wb, _, _, cx| {
                                        if let Some(m) = wb.agent_chat.conversations.get_mut(active_conv_idx).and_then(|c| c.messages.get_mut(idx)) {
                                            m.feedback = if m.feedback == -1 { 0 } else { -1 };
                                        }
                                        save_conversations(&wb.agent_chat.conversations);
                                        cx.notify();
                                    }))
                                    .child(self.icon("thumbsdown", 13., 13., if fb == -1 { rgba(0xF85149FF) } else { fg_meta })),
                            )
                            .child({
                                let ts = if msg.created_at > 0 { format_relative_time(msg.created_at) } else { msg.timestamp.clone().unwrap_or_default() };
                                let label = if self.agent_chat.show_tok_per_sec && let Some(tps) = msg.tok_per_sec {
                                    format!("{ts} | ~{tps} tok/s")
                                } else {
                                    ts
                                };
                                let tip_ts = if msg.created_at > 0 {
                                    format_unix_timestamp_tooltip(msg.created_at)
                                } else {
                                    msg.timestamp.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| label.clone())
                                };
                                div()
                                    .id(("gemini-msg-ts", idx))
                                    .ml_1()
                                    .text_size(px(11.5))
                                    .text_color(fg_meta)
                                    .tooltip(self.title_tooltip(tip_ts))
                                    .child(label)
                            }),
                    );
                    body = body.child(card);
                }
            }
            if self.agent_chat.sending {
                let status_text = self.agent_chat.activity_status.clone().unwrap_or_else(|| "Working".into());
                let elapsed = self.agent_chat.elapsed_secs;
                let steps_open = self.agent_chat.activity_steps_open;
                let mut act_card = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .py_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .id("gemini-act-toggle")
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(px(12.))
                                    .text_color(fg_meta)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|wb, _, _, cx| {
                                        wb.agent_chat.activity_steps_open = !wb.agent_chat.activity_steps_open;
                                        cx.notify();
                                    }))
                                    .child(status_text)
                                    .when(elapsed > 0, |el| el.child(format!("{elapsed}s")))
                                    .child(self.icon(
                                        if steps_open { "chevron-down" } else { "chevron-right" },
                                        12.,
                                        12.,
                                        fg_meta,
                                    )),
                            )
                            .child(
                                div()
                                    .id("gemini-cancel-run")
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.))
                                    .text_size(px(10.5))
                                    .text_color(fg_muted)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                                    .on_click(cx.listener(|wb, _, _, cx| {
                                        wb.agent_chat.request_gen = wb.agent_chat.request_gen.wrapping_add(1);
                                        wb.agent_chat.cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                                        wb.agent_chat.sending = false;
                                        wb.agent_chat.activity_status = None;
                                        wb.agent_chat.activity_steps.clear();
                                        cx.notify();
                                    }))
                                    .child("Cancel"),
                            ),
                    );
                if steps_open {
                    for step in collapse_consecutive_steps(&self.agent_chat.activity_steps) {
                        act_card = act_card.child(
                            div()
                                .pl_5()
                                .text_size(px(11.))
                                .text_color(fg_muted)
                                .child(format!("- {step}")),
                        );
                    }
                }
                body = body.child(act_card);
            }
            if !self.agent_chat.plan_steps.is_empty() {
                let mut steps_card = div()
                    .w_full()
                    .mt_2()
                    .px_3()
                    .py_2()
                    .rounded(px(8.))
                    .bg(bg_surface)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child("Steps"))
                            .child(
                                div()
                                    .id("gemini-steps-dismiss")
                                    .px_1()
                                    .rounded(px(4.))
                                    .text_size(px(11.))
                                    .text_color(fg_muted)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                                    .on_click(cx.listener(|wb, _, _, cx| {
                                        wb.agent_chat.plan_steps.clear();
                                        cx.notify();
                                    }))
                                    .child("x"),
                            ),
                    );
                for (step_idx, (label, status)) in self.agent_chat.plan_steps.iter().enumerate() {
                    let (icon_name, col) = match *status {
                        2 => ("pass", fg_muted),
                        1 => ("loading", fg_primary),
                        _ => ("circle-large-outline", fg_muted),
                    };
                    let step_icon = if *status == 1 {
                        let loading_path = self.app_root.join("node_modules/@vscode/codicons/src/icons/loading.svg").to_string_lossy().into_owned();
                        gpui::AnimationExt::with_animation(
                            svg().external_path(loading_path).size(px(14.)).text_color(col),
                            ("agent-step-spin", step_idx),
                            gpui::Animation::new(std::time::Duration::from_millis(1200)).repeat(),
                            |icon, delta| icon.with_transformation(gpui::Transformation::rotate(gpui::percentage((delta * 30.).floor() / 30.))),
                        )
                        .into_any_element()
                    } else {
                        self.icon(icon_name, 14., 14., col).into_any_element()
                    };
                    steps_card = steps_card.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(11.5))
                            .child(step_icon)
                            .child(div().text_color(if *status == 2 { fg_muted } else { fg_primary }).child(label.clone())),
                    );
                }
                body = body.child(steps_card);
            }
            if !self.agent_chat.queued_messages.is_empty() {
                let q_count = self.agent_chat.queued_messages.len();
                let q_collapsed = self.agent_chat.queue_collapsed;
                let q_chev = if q_collapsed { "chevron-right" } else { "chevron-down" };
                let q_status = self.agent_chat.activity_status.clone().unwrap_or_else(|| "Waiting on current task...".into());
                let mut q_card = div()
                    .w_full()
                    .mt_2()
                    .px_3()
                    .py_2()
                    .rounded(px(10.))
                    .bg(bg_surface)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(
                        div()
                            .id("gemini-queue-header")
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .on_click(cx.listener(|wb, _, _, cx| {
                                wb.agent_chat.queue_collapsed = !wb.agent_chat.queue_collapsed;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .min_w_0()
                                    .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child("Queued Messages"))
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded(px(99.))
                                            .bg(bg_hover)
                                            .text_size(px(10.))
                                            .text_color(fg_primary)
                                            .child(q_count.to_string()),
                                    )
                                    .child(div().text_size(px(11.)).text_color(fg_muted).truncate().child(q_status)),
                            )
                            .child(self.icon(q_chev, 12., 12., fg_muted)),
                    );
                if !q_collapsed {
                    for (q_idx, q_text) in self.agent_chat.queued_messages.iter().enumerate() {
                        q_card = q_card.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .pt_1()
                                .border_t_1()
                                .border_color(border)
                                .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(fg_primary).truncate().child(q_text.clone()))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .flex_shrink_0()
                                        .child(
                                            div()
                                                .id(("gemini-queue-send", q_idx))
                                                .p_1()
                                                .rounded(px(4.))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(bg_hover))
                                                .on_click(cx.listener(move |wb, _, _, cx| {
                                                    if q_idx < wb.agent_chat.queued_messages.len() {
                                                        let msg = wb.agent_chat.queued_messages.remove(q_idx);
                                                        wb.agent_chat.request_gen = wb.agent_chat.request_gen.wrapping_add(1);
                                                        wb.agent_chat.cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                                                        wb.agent_chat.sending = false;
                                                        wb.agent_chat.activity_status = None;
                                                        wb.agent_chat.activity_steps.clear();
                                                        wb.agent_chat.input.set_value(msg.clone());
                                                        wb.agent_chat.draft = msg;
                                                        wb.send_gemini_prompt(cx);
                                                    }
                                                }))
                                                .child(self.icon("arrow-right", 12., 12., fg_primary)),
                                        )
                                        .child(
                                            div()
                                                .id(("gemini-queue-edit", q_idx))
                                                .p_1()
                                                .rounded(px(4.))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(bg_hover))
                                                .on_click(cx.listener(move |wb, _, _, cx| {
                                                    if q_idx < wb.agent_chat.queued_messages.len() {
                                                        let msg = wb.agent_chat.queued_messages.remove(q_idx);
                                                        wb.agent_chat.input.set_value(msg.clone());
                                                        wb.agent_chat.draft = msg;
                                                        cx.notify();
                                                    }
                                                }))
                                                .child(self.icon("edit", 12., 12., fg_muted)),
                                        )
                                        .child(
                                            div()
                                                .id(("gemini-queue-del", q_idx))
                                                .p_1()
                                                .rounded(px(4.))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(bg_hover))
                                                .on_click(cx.listener(move |wb, _, _, cx| {
                                                    if q_idx < wb.agent_chat.queued_messages.len() {
                                                        wb.agent_chat.queued_messages.remove(q_idx);
                                                        cx.notify();
                                                    }
                                                }))
                                                .child(self.icon("trash", 12., 12., fg_muted)),
                                        ),
                                ),
                        );
                    }
                }
                body = body.child(q_card);
            }
        }

        let _composer_display = if draft_text.is_empty() {
            if is_focused {
                div().flex().items_center().text_size(px(12.5)).child(div().text_color(fg_primary).child("|")).child(div().text_color(fg_muted).child("Ask anything... (/ commands, @ context, ! shell)"))
            } else {
                div().text_size(px(12.5)).text_color(fg_muted).child("Ask anything... (/ commands, @ context, ! shell)")
            }
        } else {
            div().text_size(px(12.5)).text_color(fg_primary).child(format!("{draft_text}|"))
        };
        let attached_preview = self.agent_chat.attachments.clone();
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
                        if a_idx < wb.agent_chat.attachments.len() {
                            wb.agent_chat.attachments.remove(a_idx);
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

        let fg_link = self.color("textLink.foreground");
        let selected_chat_text = (!self.text_selection.is_collapsed())
            .then(|| self.text_selection.to_text().trim().to_string())
            .filter(|s| !s.is_empty());
        let selection_bar = selected_chat_text.map(|sel| {
            let sel_quote = sel.clone();
            let sel_copy = sel;
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .px_2()
                .py_1()
                .mb_1p5()
                .rounded(px(8.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .child(
                    div()
                        .id("gemini-quote-btn")
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_0p5()
                        .rounded(px(5.))
                        .text_size(px(11.5))
                        .text_color(fg_link)
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |wb, _, window, cx| {
                            wb.agent_chat.quoted_text = Some(sel_quote.clone());
                            wb.text_selection.collapse_in(MARKDOWN_TEXTS);
                            let fh = wb.agent_chat.input_focus.clone();
                            window.focus(&fh, cx);
                            cx.stop_propagation();
                            cx.notify();
                        }))
                        .child(self.icon("quote", 12., 12., fg_link))
                        .child("Quote"),
                )
                .child(
                    div()
                        .id("gemini-quote-copy-btn")
                        .px_2()
                        .py_0p5()
                        .rounded(px(5.))
                        .text_size(px(11.5))
                        .text_color(fg_muted)
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |wb, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(sel_copy.clone()));
                            wb.text_selection.collapse_in(MARKDOWN_TEXTS);
                            cx.stop_propagation();
                            cx.notify();
                        }))
                        .child("Copy"),
                )
        });
        let quote_chip = self.agent_chat.quoted_text.clone().map(|q| {
            let flat = q.replace('\n', " ");
            let trimmed = flat.trim();
            let preview = if trimmed.chars().count() > 45 {
                let s: String = trimmed.chars().take(45).collect();
                format!("'{s}...'")
            } else {
                format!("'{trimmed}'")
            };
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .px_0p5()
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(11.5))
                        .text_color(fg_link)
                        .child(preview),
                )
                .child(
                    div()
                        .id("gemini-quote-clear")
                        .p_0p5()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover))
                        .on_click(cx.listener(|wb, _, _, cx| {
                            wb.agent_chat.quoted_text = None;
                            cx.notify();
                        }))
                        .child(self.icon("close", 11., 11., fg_muted)),
                )
        });
        let approval_card = self.agent_chat.pending_approval.clone().map(|req| {
            let short_detail: String = if req.detail.len() > 160 {
                format!("{}...", req.detail.chars().take(157).collect::<String>())
            } else {
                req.detail.clone()
            };
            div()
                .id("gemini-approval-card")
                .mb_2()
                .p_2p5()
                .rounded(px(10.))
                .bg(bg_surface)
                .border_1()
                .border_color(rgba(0xE2C08D88))
                .flex()
                .flex_col()
                .gap_2()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(self.icon("shield", 14., 14., rgba(0xE2C08DFF)))
                        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child("Permission Required"))
                        .child(div().text_size(px(11.5)).text_color(fg_muted).child(req.title.clone())),
                )
                .child(
                    div()
                        .px_2()
                        .py_1p5()
                        .rounded(px(6.))
                        .bg(rgba(0x00000033))
                        .text_size(px(11.5))
                        .text_color(fg_muted)
                        .child(short_detail),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("gemini-approve-once")
                                .px_2p5()
                                .py_1()
                                .rounded(px(6.))
                                .bg(rgba(0x238636ff))
                                .text_size(px(11.5))
                                .text_color(rgba(0xffffffff))
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.9))
                                .on_click(cx.listener(|wb, _, _, cx| {
                                    wb.agent_chat.approval_gate.respond(ApprovalDecision::AllowOnce);
                                    wb.agent_chat.pending_approval = None;
                                    cx.notify();
                                }))
                                .child("Allow"),
                        )
                        .child(
                            div()
                                .id("gemini-approve-turbo")
                                .px_2p5()
                                .py_1()
                                .rounded(px(6.))
                                .bg(bg_elevated)
                                .border_1()
                                .border_color(border)
                                .text_size(px(11.5))
                                .text_color(fg_primary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(bg_hover))
                                .on_click(cx.listener(|wb, _, _, cx| {
                                    wb.agent_chat.mode_index = 2;
                                    wb.agent_chat.approval_gate.respond(ApprovalDecision::AlwaysTurbo);
                                    wb.agent_chat.pending_approval = None;
                                    cx.notify();
                                }))
                                .child("Always (Turbo)"),
                        )
                        .child(
                            div()
                                .id("gemini-approve-deny")
                                .px_2p5()
                                .py_1()
                                .rounded(px(6.))
                                .bg(bg_elevated)
                                .border_1()
                                .border_color(rgba(0xf8514966))
                                .text_size(px(11.5))
                                .text_color(rgba(0xf85149ff))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(0xf8514922)))
                                .on_click(cx.listener(|wb, _, _, cx| {
                                    wb.agent_chat.approval_gate.respond(ApprovalDecision::Deny);
                                    wb.agent_chat.pending_approval = None;
                                    cx.notify();
                                }))
                                .child("Deny"),
                        ),
                )
        });
        let footer = div().px_3().pb_3().pt_1().on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
            let fh = wb.agent_chat.input_focus.clone();
            window.focus(&fh, cx);
            cx.stop_propagation();
            cx.notify();
        })).children(approval_card).children(selection_bar).child(
            div()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .p_2p5()
                .rounded(px(12.))
                .bg(bg_elevated)
                .border_1()
                .border_color(if is_focused { rgba(0x4d9effff) } else { border_input })
                .drag_over::<gpui::ExternalPaths>(|style, _, _, _| {
                    style.border_color(rgba(0x6C8AE4FF))
                })
                .drag_over::<crate::workbench::explorer_actions::DraggedItems>(|style, _, _, _| {
                    style.border_color(rgba(0x6C8AE4FF))
                })
                .on_drop(cx.listener(|wb, paths: &gpui::ExternalPaths, window, cx| {
                    let mut snippet = String::new();
                    let sel_start = wb.agent_chat.input.selection.0.min(wb.agent_chat.input.selection.1);
                    if sel_start > 0
                        && let Some(prev) = wb.agent_chat.input.value.chars().nth(sel_start - 1)
                        && !prev.is_whitespace()
                    {
                        snippet.push(' ');
                    }
                    for p in paths.paths() {
                        let name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| p.display().to_string());
                        wb.agent_chat.dropped_paths.insert(name.clone(), p.clone());
                        snippet.push_str(&format!("@\u{00a0}\u{00a0}{name} "));
                    }
                    if !snippet.is_empty() {
                        wb.agent_chat.input.insert(None, &snippet);
                        wb.agent_chat.draft = wb.agent_chat.input.value.clone();
                        window.focus(&wb.agent_chat.input_focus, cx);
                        cx.notify();
                    }
                }))
                .on_drop(cx.listener(|wb, items: &crate::workbench::explorer_actions::DraggedItems, window, cx| {
                    let mut snippet = String::new();
                    let sel_start = wb.agent_chat.input.selection.0.min(wb.agent_chat.input.selection.1);
                    if sel_start > 0
                        && let Some(prev) = wb.agent_chat.input.value.chars().nth(sel_start - 1)
                        && !prev.is_whitespace()
                    {
                        snippet.push(' ');
                    }
                    for p in &items.paths {
                        let name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| p.display().to_string());
                        wb.agent_chat.dropped_paths.insert(name.clone(), p.clone());
                        snippet.push_str(&format!("@\u{00a0}\u{00a0}{name} "));
                    }
                    if !snippet.is_empty() {
                        wb.agent_chat.input.insert(None, &snippet);
                        wb.agent_chat.draft = wb.agent_chat.input.value.clone();
                        window.focus(&wb.agent_chat.input_focus, cx);
                        cx.notify();
                    }
                }))
                .flex()
                .flex_col()
                .gap_2p5()
                .children(quote_chip)
                .children(attachments_strip)
                .child({
                    let prompt_rows = self
                        .input_row_count(
                            InputId::AiChat,
                            crate::workbench::input_box_view::WordWrap::On,
                            &self.agent_chat.input.value,
                            window,
                        )
                        .clamp(1, 7);
                    let prompt_h = px((prompt_rows as f32 * 19.0 + 9.0).max(28.0));
                    div()
                        .h(prompt_h)
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .on_key_down(cx.listener(|wb, event: &KeyDownEvent, _, cx| {
                            let k = event.keystroke.key.as_str();
                            if k == "enter" && !event.keystroke.modifiers.shift {
                                wb.send_gemini_prompt(cx);
                                cx.stop_propagation();
                            } else if k == "tab" && event.keystroke.modifiers.shift {
                                let len = wb.agent_chat.models.len();
                                if len > 0 {
                                    let idx = wb.agent_chat.model_index % len;
                                    let next_tier = (wb.agent_chat.model_tiers.get(idx).copied().unwrap_or(1) + 1) % TIERS.len();
                                    if let Some(slot) = wb.agent_chat.model_tiers.get_mut(idx) {
                                        *slot = next_tier;
                                    }
                                    wb.agent_chat.saved_tier = next_tier;
                                    wb.agent_chat.persist_prefs();
                                }
                                cx.stop_propagation();
                                cx.notify();
                            } else if k == "up" && !wb.agent_chat.prompt_history.is_empty() {
                                let hlen = wb.agent_chat.prompt_history.len();
                                let next = match wb.agent_chat.history_cursor {
                                    None => hlen - 1,
                                    Some(i) => i.saturating_sub(1),
                                };
                                wb.agent_chat.history_cursor = Some(next);
                                let val = wb.agent_chat.prompt_history[next].clone();
                                wb.agent_chat.input.set_value(val.clone());
                                wb.agent_chat.draft = val;
                                cx.stop_propagation();
                                cx.notify();
                            } else if k == "down" {
                                if let Some(cur) = wb.agent_chat.history_cursor {
                                    let next = cur + 1;
                                    if next < wb.agent_chat.prompt_history.len() {
                                        wb.agent_chat.history_cursor = Some(next);
                                        let val = wb.agent_chat.prompt_history[next].clone();
                                        wb.agent_chat.input.set_value(val.clone());
                                        wb.agent_chat.draft = val;
                                    } else {
                                        wb.agent_chat.history_cursor = None;
                                        wb.agent_chat.input.set_value(String::new());
                                        wb.agent_chat.draft.clear();
                                    }
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            }
                        }))
                        .child(self.input_text(
                            InputId::AiChat,
                            InputLook {
                                password: false,
                                placeholder: Some(if self.agent_chat.sending {
                                    "Working...".into()
                                } else {
                                    "Ask anything, @ to mention, / for commands".into()
                                }),
                                focused: is_focused,
                            },
                            cx,
                        ))
                })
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
                                            wb.agent_chat.context_menu_open = !wb.agent_chat.context_menu_open;
                                            wb.agent_chat.model_menu_open = false;
                                            wb.agent_chat.mode_menu_open = false;
                                            cx.notify();
                                        }))
                                        .child(self.icon("add", 14., 14., fg_muted)),
                                )
                                .child(
                                    div()
                                        .id("gemini-model-pill")
                                        .flex()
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
                                            wb.agent_chat.model_menu_open = !wb.agent_chat.model_menu_open;
                                            wb.agent_chat.mode_menu_open = false;
                                            wb.agent_chat.context_menu_open = false;
                                            wb.agent_chat.hovered_model = None;
                                            cx.notify();
                                        }))
                                        .child(self.provider_icon(active_model.brand, 14.))
                                        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_color(fg_primary).child(active_model.name.clone()))
                                        .child(self.icon("chevron-down", 12., 12., fg_muted)),
                                )
                                .when(active_model.brand != "none", |row| {
                                    row.child(
                                        div()
                                            .id("gemini-effort-pill")
                                            .flex()
                                            .flex_shrink_0()
                                            .items_center()
                                            .gap_1()
                                            .px_2()
                                            .py_1()
                                            .rounded(px(8.))
                                            .text_size(px(11.5))
                                            .text_color(fg_muted)
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                                            .when(self.agent_chat.effort_menu_open, |el| el.bg(bg_hover).text_color(fg_primary))
                                            .on_click(cx.listener(|wb, _, _, cx| {
                                                wb.agent_chat.effort_menu_open = !wb.agent_chat.effort_menu_open;
                                                wb.agent_chat.model_menu_open = false;
                                                wb.agent_chat.mode_menu_open = false;
                                                wb.agent_chat.context_menu_open = false;
                                                cx.notify();
                                            }))
                                            .child(model_tier)
                                            .child(self.icon("chevron-down", 11., 11., fg_muted)),
                                    )
                                }),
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
                                            wb.agent_chat.mode_menu_open = !wb.agent_chat.mode_menu_open;
                                            wb.agent_chat.model_menu_open = false;
                                            wb.agent_chat.effort_menu_open = false;
                                            cx.notify();
                                        }))
                                        .child(self.icon("shield", 13., 13., match self.agent_chat.mode_index {
                                            2 => rgba(0x3FB950FF),
                                            1 => rgba(0xE2C08DFF),
                                            _ => fg_muted,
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
                                        .bg(if sending { rgba(0xf85149ff) } else { btn_bg })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.88))
                                        .on_click(cx.listener(move |wb, _, _, cx| {
                                            if wb.agent_chat.sending {
                                                wb.agent_chat.cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                                                wb.agent_chat.approval_gate.cancel();
                                                wb.agent_chat.pending_approval = None;
                                                wb.agent_chat.sending = false;
                                                wb.agent_chat.activity_status = None;
                                                wb.agent_chat.streaming_reply.clear();
                                                wb.agent_chat.request_gen = wb.agent_chat.request_gen.wrapping_add(1);
                                                cx.notify();
                                            } else {
                                                wb.send_gemini_prompt(cx);
                                            }
                                        }))
                                        .child(if sending {
                                            self.icon("debug-stop", 14., 14., rgba(0xffffffff))
                                        } else {
                                            self.icon("arrow-up", 14., 14., btn_fg)
                                        }),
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
                .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, _, cx| {
                    wb.agent_chat.conv_menu_open = false;
                    wb.agent_chat.conv_menu_target = None;
                    wb.commit_rename();
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child(
                    div()
                        .id("gemini-sb-close")
                        .p_1()
                        .w(px(26.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover))
                        .on_click(cx.listener(|wb, _, _, cx| {
                            wb.agent_chat.sidebar_open = false;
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
                            wb.agent_chat.conversations.insert(
                                0,
                                Conversation { title: "New conversation".into(), folder: String::new(), pinned: false, updated: "now".into(), updated_at: now_unix_secs(), messages: Vec::new(), compacted_summary: None, compacted_up_to: 0 },
                            );
                            wb.agent_chat.active_conv = 0;
                            wb.agent_chat.sidebar_open = false;
                            save_conversations(&wb.agent_chat.conversations);
                            cx.notify();
                        }))
                        .child(self.icon("add", 13., 13., fg_muted))
                        .child("New Conversation"),
                );

            let mut list = div().id("gemini-sb-list").flex_1().flex().flex_col().gap_1().overflow_y_scroll();
            for section_pinned in [true, false] {
                let any = self.agent_chat.conversations.iter().any(|c| c.pinned == section_pinned);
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
                for (i, c) in self.agent_chat.conversations.iter().enumerate().filter(|(_, c)| c.pinned == section_pinned) {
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
                                if wb.agent_chat.renaming_in_sidebar && wb.agent_chat.renaming_conv == Some(i) {
                                    cx.stop_propagation();
                                    return;
                                }
                                wb.agent_chat.active_conv = i;
                                wb.agent_chat.sidebar_open = false;
                                cx.notify();
                            }))
                            .child(if self.agent_chat.renaming_in_sidebar && self.agent_chat.renaming_conv == Some(i) {
                                let rf = self.agent_chat.rename_focus.is_focused(window);
                                div()
                                    .id(("gemini-sb-rename", i))
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(22.))
                                    .px_1()
                                    .flex()
                                    .items_center()
                                    .rounded(px(4.))
                                    .bg(bg_elevated)
                                    .border_1()
                                    .border_color(rgba(0x6c8ae4ff))
                                    .text_size(px(12.))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                                        window.focus(&wb.agent_chat.rename_focus, cx);
                                        cx.stop_propagation();
                                    }))
                                    .on_key_down(cx.listener(move |wb, event: &KeyDownEvent, _, cx| {
                                        let k = event.keystroke.key.as_str();
                                        if k == "enter" {
                                            let new_title = wb.agent_chat.rename_box.value.trim().to_string();
                                            if !new_title.is_empty()
                                                && let Some(conv) = wb.agent_chat.conversations.get_mut(i)
                                            {
                                                conv.title = new_title;
                                                save_conversations(&wb.agent_chat.conversations);
                                            }
                                            wb.agent_chat.renaming_in_sidebar = false;
                                            wb.agent_chat.renaming_conv = None;
                                            cx.stop_propagation();
                                            cx.notify();
                                        } else if k == "escape" {
                                            wb.agent_chat.renaming_in_sidebar = false;
                                            wb.agent_chat.renaming_conv = None;
                                            cx.stop_propagation();
                                            cx.notify();
                                        }
                                    }))
                                    .child(self.input_text(
                                        InputId::AiChatRename,
                                        InputLook {
                                            password: false,
                                            placeholder: Some("Conversation title".into()),
                                            focused: rf,
                                        },
                                        cx,
                                    ))
                                    .into_any_element()
                            } else {
                                div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_size(px(12.)).text_color(if sel { fg_primary } else { fg_muted }).child(c.title.clone()).into_any_element()
                            })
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
                                                cx.stop_propagation();
                                                if let Some(conv) = wb.agent_chat.conversations.get_mut(i) {
                                                    conv.pinned = !conv.pinned;
                                                }
                                                save_conversations(&wb.agent_chat.conversations);
                                                cx.notify();
                                            }))
                                            .child(self.icon(if is_pinned { "pinned" } else { "pin" }, 11., 11., fg_muted)),
                                    )
                                    .child(
                                        div()
                                            .id(("gemini-conv-row-menu", i))
                                            .p_0p5()
                                            .rounded(px(4.))
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(bg_panel))
                                            .on_click(cx.listener(move |wb, _, _, cx| {
                                                cx.stop_propagation();
                                                wb.agent_chat.conv_menu_target = Some(i);
                                                wb.agent_chat.conv_menu_open = true;
                                                cx.notify();
                                            }))
                                            .child(self.icon("ellipsis", 12., 12., fg_muted)),
                                    )
                                    .child(
                                        div()
                                            .id(("gemini-del-conv", i))
                                            .p_0p5()
                                            .rounded(px(4.))
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(bg_panel))
                                            .on_click(cx.listener(move |wb, _, _, cx| {
                                                cx.stop_propagation();
                                                if wb.agent_chat.conversations.len() > 1 {
                                                    wb.agent_chat.conversations.remove(i);
                                                    wb.agent_chat.active_conv = wb.agent_chat.active_conv.min(wb.agent_chat.conversations.len() - 1);
                                                } else {
                                                    wb.agent_chat.conversations[0].messages.clear();
                                                    wb.agent_chat.conversations[0].title = "New conversation".into();
                                                }
                                                save_conversations(&wb.agent_chat.conversations);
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
                        wb.agent_chat.sidebar_open = false;
                        wb.agent_chat.account_open = true;
            wb.agent_chat.settings_tab = 0;
                        wb.agent_chat.account_open = false;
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
                        .child(div().text_size(px(12.)).text_color(if search_query.is_empty() { fg_muted } else { fg_primary }).child(if search_query.is_empty() { "Search for conversations...".into() } else { format!("{search_query}|") })),
                );
            for (i, c) in self.agent_chat.conversations.iter().enumerate() {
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
                            wb.agent_chat.active_conv = i;
                            wb.agent_chat.search_open = false;
                            wb.agent_chat.search_query.clear();
                            cx.notify();
                        }))
                        .child(div().flex().items_center().gap_2().child(self.icon("comment", 13., 13., fg_muted)).child(div().text_size(px(12.)).text_color(fg_primary).child(c.title.clone())))
                        .child(div().text_size(px(10.5)).text_color(fg_muted).child(if c.updated_at > 0 { format_relative_time(c.updated_at) } else { c.updated.clone() })),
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
                .bottom(px(50.))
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
                                    let cfgs = wb.agent_chat.provider_configs.clone();
                                    wb.agent_chat.models_status = "Querying models...".into();
                                    cx.notify();
                                    cx.spawn(async move |this, cx| {
                                        let result = cx.background_executor().spawn(async move { fetch_gemini_models(&cfgs) }).await;
                                        let _ = this.update(cx, |wb, cx| {
                                            match result {
                                                Ok(list) => {
                                                    let count = list.len();
                                                    wb.agent_chat.model_tiers = vec![1; count];
                                                    wb.agent_chat.models = list;
                                                    wb.agent_chat.model_index = 0;
                                                    wb.agent_chat.models_status = format!("{count} models loaded");
                                                }
                                                Err(err) => wb.agent_chat.models_status = format!("Error: {err}"),
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .detach();
                                }))
                                .child(self.icon("refresh", 13., 13., fg_muted)),
                        ),
                )
                .when(self.agent_chat.models.is_empty(), |el| el.child(div().px_3().pb_1p5().text_size(px(10.)).text_color(fg_muted).child(models_status.clone())));

            for (idx, m) in self.agent_chat.models.iter().enumerate() {
                let selected = idx == active_idx;
                let t_idx = *self.agent_chat.model_tiers.get(idx).unwrap_or(&1);
                let _tier_label = TIERS[t_idx % TIERS.len()];
                let icon_el = match m.brand {
                    "gemini" => img(PathBuf::from(GEMINI_ICON_PATH)).size(px(14.)).flex_shrink_0().into_any_element(),
                    "claude" => svg().external_path(CLAUDE_ICON_PATH).size(px(14.)).flex_shrink_0().text_color(rgba(0xd97757ff)).into_any_element(),
                    "openai" => self.icon("sparkle", 14., 14., rgba(0x10a37fff)).into_any_element(),
                    "deepseek" => self.icon("hubot", 14., 14., rgba(0x4d6bfeff)).into_any_element(),
                    "openrouter" => self.icon("globe", 14., 14., rgba(0x9b72cbff)).into_any_element(),
                    "groq" => self.icon("zap", 14., 14., rgba(0xf55036ff)).into_any_element(),
                    "xai" => self.icon("flame", 14., 14., fg_primary).into_any_element(),
                    "ollama" => self.icon("server", 14., 14., fg_muted).into_any_element(),
                    "custom" => self.icon("server", 14., 14., fg_link).into_any_element(),
                    _ => div().w(px(14.)).into_any_element(),
                };
                let is_orch = m.id == "orchestrator";
                let _is_expanded = hovered_model == Some(idx) && m.enabled && !is_orch;
                let mut row_wrap = div().id(("gemini-model-opt", idx)).flex().flex_col().on_hover(cx.listener(move |wb, hovered: &bool, _, cx| {
                    if *hovered {
                        wb.agent_chat.hovered_model = Some(idx);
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
                                wb.agent_chat.model_index = idx;
                                if let Some(sel) = wb.agent_chat.models.get(idx) {
                                    wb.agent_chat.saved_model_id = sel.id.clone();
                                    wb.agent_chat.saved_tier = *wb.agent_chat.model_tiers.get(idx).unwrap_or(&1);
                                    wb.agent_chat.persist_prefs();
                                }
                                wb.agent_chat.model_menu_open = false;
                                wb.agent_chat.hovered_model = None;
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
                                .when(m.is_new, |el| el.child(div().px_1p5().rounded(px(8.)).bg(bg_panel).border_1().border_color(border).text_size(px(10.)).text_color(fg_muted).child("New"))),
                        )
                        .when(selected, |el| el.child(self.icon("check", 12., 12., fg_primary))),
                );
                menu = menu.child(row_wrap);
            }
            let active_prov = self.agent_chat.selected_provider.unwrap_or("");
            let configs = load_provider_configs();
            let resolved_mode = resolve_usage_mode(active_prov, self.agent_chat.usage_billing_mode, &configs);
            let tok = usage_summary(&self.agent_chat.usage_entries, active_prov);
            let cost = estimate_cost_usd(&self.agent_chat.usage_entries, active_prov);
            let mut usage_footer = div()
                .mt_1()
                .border_t_1()
                .border_color(border)
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("model-menu-usage-footer")
                        .pt_1p5()
                        .pb_1()
                        .px_3()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.))
                        .text_color(fg_muted)
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                        .on_click(cx.listener(|wb, _, _, cx| {
                            wb.agent_chat.model_menu_open = false;
                            wb.agent_chat.account_open = true;
                            wb.agent_chat.settings_tab = 6;
                            let prov = wb.agent_chat.selected_provider.unwrap_or("").to_string();
                            wb.agent_chat.usage_view_provider = Some(if prov.is_empty() { "all".into() } else { prov.clone() });
                            if (prov == "deepseek" || prov == "openrouter")
                                && now_unix_secs().saturating_sub(wb.agent_chat.live_balance_ts) > 60
                            {
                                wb.refresh_provider_balance_for(prov, cx);
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(self.icon("dashboard", 12., 12., fg_muted))
                                .child("Usage"),
                        )
                        .child(
                            div()
                                .id("model-menu-usage-details")
                                .px_1()
                                .rounded(px(4.))
                                .text_color(rgba(0x6c8ae4ff))
                                .hover(move |s| s.bg(bg_hover))
                                .child("Details →"),
                        ),
                );
            let mut bars = div().px_3().pb_2().flex().flex_col().gap_1p5();
            if active_prov.is_empty() {
                bars = bars.child(div().text_size(px(10.5)).text_color(fg_muted).child("No provider selected"));
            } else if active_prov == "ollama" {
                bars = bars.child(div().text_size(px(10.5)).text_color(fg_muted).child("Local (unlimited)"));
            } else if active_prov == "deepseek" || active_prov == "openrouter" {
                let bal = if self.agent_chat.live_balance_loading {
                    "Fetching...".to_string()
                } else {
                    self.agent_chat.live_balance.clone().unwrap_or_else(|| "Click refresh".to_string())
                };
                bars = bars.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(div().text_size(px(11.)).text_color(fg_primary).child(bal))
                        .child(
                            div()
                                .id("model-menu-balance-refresh")
                                .p_1()
                                .rounded(px(4.))
                                .bg(rgba(0xffffff12))
                                .cursor_pointer()
                                .hover(move |s| s.bg(bg_hover))
                                .on_click(cx.listener(|wb, _, _, cx| {
                                    cx.stop_propagation();
                                    wb.refresh_provider_balance(cx);
                                }))
                                .child(self.icon("refresh", 11., 11., fg_primary)),
                        ),
                );
            } else {
                let billing = provider_billing_url(active_prov);
                let is_gemini = active_prov == "gemini";
                bars = bars.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .text_size(px(10.5))
                        .text_color(fg_muted)
                        .child(if is_gemini {
                            format!("{} tok (~${:.2}) today", format_tokens(tok.1 as u32), cost.1)
                        } else {
                            format!("${:.2} est. (30d)", cost.3)
                        })
                        .when_some(billing, |el, (_, url)| {
                            el.child(
                                div()
                                    .id("model-menu-billing-link")
                                    .text_color(rgba(0x6c8ae4ff))
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .on_click(cx.listener(move |wb, _, window, cx| {
                                        cx.stop_propagation();
                                        wb.open_agent_chat_link(url, window, cx);
                                    }))
                                    .child(if is_gemini { "Quota & Billing →" } else { "Billing →" }),
                            )
                        }),
                );
            }
            usage_footer = usage_footer.child(bars);
            menu = menu.child(usage_footer);
            menu
        });

        let mode_dropdown = mode_menu_open.then(|| {
            let mut menu = div()
                .id("gemini-mode-menu")
                .absolute()
                .right(px(12.))
                .bottom(px(50.))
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
                let selected = idx == self.agent_chat.mode_index;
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
                            wb.agent_chat.mode_index = idx;
                            wb.agent_chat.mode_menu_open = false;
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
                .bottom(px(50.))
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
                            wb.agent_chat.context_menu_open = false;
                            if is_drive {
                                let _ = hidden_cmd("cmd").args(["/C", "start", "", "https://drive.google.com"]).spawn();
                            } else if is_files {
                                let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Select file".into()) });
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = rx.await
                                        && let Some(path) = paths.into_iter().next()
                                    {
                                        let _ = this.update(cx, |wb, cx| {
                                            wb.agent_chat.attachments.push(path);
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
                                            wb.agent_chat.attachments.push(path);
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                            } else {
                                wb.agent_chat.draft.push_str(insert_str);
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
                .bottom(px(50.))
                .max_h(px(260.))
                .overflow_y_scroll()
                .rounded(px(10.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .py_1p5()
                .flex()
                .flex_col()
                .on_scroll(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                    if let Some(fh) = wb.agent_chat.focus.clone() {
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
                            let next = format!("{cmd_str} ");
                            wb.agent_chat.input.set_value(next.clone());
                            wb.agent_chat.draft = next;
                            cx.notify();
                        }))
                        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgba(0xC586C0FF)).child(*cmd))
                        .child(div().text_size(px(10.5)).text_color(fg_muted).child(*desc)),
                );
            }
            pop
        });

        let effort_dropdown = self.agent_chat.effort_menu_open.then(|| {
            let cur_tier = self.agent_chat.model_tiers.get(active_idx).copied().unwrap_or(1);
            let mut menu = div()
                .id("gemini-effort-menu")
                .absolute()
                .left(px(140.))
                .bottom(px(50.))
                .w(px(160.))
                .py_1()
                .rounded(px(10.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            for (tier_i, tier_name) in TIERS.iter().enumerate() {
                let sel = tier_i == cur_tier;
                menu = menu.child(
                    div()
                        .id(("gemini-effort-opt", tier_i))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_1p5()
                        .text_size(px(12.))
                        .text_color(if sel { fg_primary } else { fg_muted })
                        .cursor_pointer()
                        .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                        .on_click(cx.listener(move |wb, _, _, cx| {
                            if let Some(slot) = wb.agent_chat.model_tiers.get_mut(active_idx) {
                                *slot = tier_i;
                            }
                            wb.agent_chat.saved_tier = tier_i;
                            wb.agent_chat.persist_prefs();
                            wb.agent_chat.effort_menu_open = false;
                            cx.notify();
                        }))
                        .child(*tier_name)
                        .when(sel, |el| el.child(self.icon("check", 12., 12., fg_primary))),
                );
            }
            menu
        });

        let conv_menu_popup = self.agent_chat.conv_menu_open.then(|| {
            let conv_idx = self.agent_chat.conv_menu_target.unwrap_or(self.agent_chat.active_conv).min(self.agent_chat.conversations.len().saturating_sub(1));
            let is_pinned = self.agent_chat.conversations.get(conv_idx).is_some_and(|c| c.pinned);
            let menu_item = |id: &'static str, icon_name: &'static str, label: &'static str, color: gpui::Rgba, on_click: Box<dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)>| {
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1p5()
                    .text_size(px(12.))
                    .text_color(color)
                    .cursor_pointer()
                    .hover(move |s| s.bg(bg_hover))
                    .on_click(cx.listener(move |wb, _, window, cx| {
                        wb.agent_chat.conv_menu_open = false;
                        wb.agent_chat.conv_menu_target = None;
                        on_click(wb, window, cx);
                        cx.notify();
                    }))
                    .child(self.icon(icon_name, 13., 13., color))
                    .child(label)
            };
            let is_from_sidebar = self.agent_chat.conv_menu_target.is_some();
            let row_pos = self.agent_chat.conv_menu_target.unwrap_or(0);
            let pop_top = if is_from_sidebar {
                (88.0 + (row_pos as f32) * 30.0).min(380.0)
            } else {
                40.0
            };
            div()
                .id("gemini-conv-menu-popup")
                .absolute()
                .when(is_from_sidebar, |el| el.left(px(120.)))
                .when(!is_from_sidebar, |el| el.right(px(10.)))
                .top(px(pop_top))
                .w(px(180.))
                .rounded(px(10.))
                .bg(bg_surface)
                .border_1()
                .border_color(border)
                .py_1p5()
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(menu_item(
                    "conv-menu-rename",
                    "edit",
                    "Rename",
                    fg_primary,
                    Box::new(move |wb, window, cx| {
                        if let Some(c) = wb.agent_chat.conversations.get(conv_idx) {
                            let title = c.title.clone();
                            wb.agent_chat.rename_box.set_value(title);
                            wb.agent_chat.rename_box.select_all();
                            wb.agent_chat.renaming_conv = Some(conv_idx);
                            if wb.agent_chat.sidebar_open {
                                wb.agent_chat.renaming_in_sidebar = true;
                                wb.agent_chat.renaming_title = false;
                            } else {
                                wb.agent_chat.renaming_in_sidebar = false;
                                wb.agent_chat.renaming_title = true;
                            }
                            window.focus(&wb.agent_chat.rename_focus, cx);
                        }
                    }),
                ))
                .child(menu_item(
                    "conv-menu-pin",
                    "pin",
                    if is_pinned { "Unpin" } else { "Pin" },
                    fg_primary,
                    Box::new(move |wb, _, _| {
                        if let Some(c) = wb.agent_chat.conversations.get_mut(conv_idx) {
                            c.pinned = !c.pinned;
                            save_conversations(&wb.agent_chat.conversations);
                        }
                    }),
                ))
                .child(menu_item(
                    "conv-menu-copy",
                    "copy",
                    "Copy",
                    fg_primary,
                    Box::new(move |wb, _, cx| {
                        if let Some(c) = wb.agent_chat.conversations.get(conv_idx) {
                            let text = c
                                .messages
                                .iter()
                                .map(|m| {
                                    let role = if m.is_user { "User" } else { "Assistant" };
                                    format!("{role}: {}", m.text)
                                })
                                .collect::<Vec<_>>()
                                .join("\n\n");
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        }
                    }),
                ))
                .child(menu_item(
                    "conv-menu-fork",
                    "repo-forked",
                    "Fork",
                    fg_primary,
                    Box::new(move |wb, _, _| {
                        if let Some(c) = wb.agent_chat.conversations.get(conv_idx).cloned() {
                            let mut forked = c;
                            forked.title = format!("{} (fork)", forked.title);
                            forked.updated = "now".into();
                            forked.updated_at = now_unix_secs();
                            wb.agent_chat.conversations.insert(0, forked);
                            wb.agent_chat.active_conv = 0;
                            save_conversations(&wb.agent_chat.conversations);
                        }
                    }),
                ))
                .child(div().my_1().h(px(1.)).bg(border))
                .child(menu_item(
                    "conv-menu-delete",
                    "trash",
                    "Delete",
                    rgba(0xf85149ff),
                    Box::new(move |wb, _, _| {
                        if wb.agent_chat.conversations.len() > 1 {
                            wb.agent_chat.conversations.remove(conv_idx);
                            wb.agent_chat.active_conv = wb.agent_chat.active_conv.min(wb.agent_chat.conversations.len().saturating_sub(1));
                        } else if let Some(c) = wb.agent_chat.conversations.get_mut(0) {
                            c.messages.clear();
                            c.compacted_summary = None;
                            c.compacted_up_to = 0;
                        }
                        save_conversations(&wb.agent_chat.conversations);
                    }),
                ))
                .child(div().my_1().h(px(1.)).bg(border))
                .child(menu_item(
                    "conv-menu-settings",
                    "settings-gear",
                    "Settings",
                    fg_primary,
                    Box::new(|wb, _, _| {
                        wb.agent_chat.account_open = true;
                        wb.agent_chat.settings_tab = 0;
                    }),
                ))
        });

        let backdrop = (model_menu_open || self.agent_chat.effort_menu_open || mode_menu_open || context_menu_open || sidebar_open || search_open || self.agent_chat.conv_menu_open || self.agent_chat.settings_open).then(|| {
            div().id("gemini-menu-backdrop").absolute().inset_0().on_mouse_down(MouseButton::Left, cx.listener(|wb, _, _, cx| {
                wb.commit_rename();
                wb.agent_chat.model_menu_open = false;
                wb.agent_chat.effort_menu_open = false;
                wb.agent_chat.mode_menu_open = false;
                wb.agent_chat.context_menu_open = false;
                wb.agent_chat.sidebar_open = false;
                wb.agent_chat.search_open = false;
                wb.agent_chat.conv_menu_open = false;
                wb.agent_chat.account_open = false;
                wb.agent_chat.settings_open = false;
                wb.agent_chat.hovered_model = None;
                cx.notify();
            }))
        });

        let ctx_used = self
            .agent_chat
            .conversations
            .get(active_conv_idx)
            .map(|c| conversation_context_tokens(c, &self.agent_chat.input.value))
            .unwrap_or(0);
        let ctx_limit = active_model.context_limit.max(1);
        let ctx_pct = ((ctx_used as f32 / ctx_limit as f32) * 100.0).min(100.0);
        let ctx_color = if ctx_pct > 85.0 {
            rgba(0xf14c4cff)
        } else if ctx_pct >= 70.0 {
            rgba(0xcca700ff)
        } else {
            self.color("textLink.foreground")
        };
        let context_bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .flex_1()
                    .h(px(6.))
                    .rounded(px(3.))
                    .bg(bg_surface)
                    .overflow_hidden()
                    .child(div().h_full().w(gpui::relative((ctx_pct / 100.0).max(0.01))).bg(ctx_color)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(10.))
                    .text_color(fg_muted)
                    .child(format!("{}% ({} / {})", ctx_pct.round() as u32, format_tokens(ctx_used), format_tokens(ctx_limit))),
            )
            .child(
                div()
                    .id("agent-compact-btn")
                    .flex_shrink_0()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.))
                    .bg(bg_surface)
                    .border_1()
                    .border_color(border)
                    .text_size(px(10.))
                    .text_color(fg_muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(bg_hover).text_color(fg_primary))
                    .on_click(cx.listener(|wb, _, _, cx| {
                        wb.compact_conversation(cx);
                    }))
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.icon("fold", 12., 12., fg_muted))
                    .child("Compact"),
            );

        div()
            .id("gemini-chat-panel")
            .track_focus(&focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(bg_panel)
            .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                wb.commit_rename();
                if let Some(fh) = wb.agent_chat.focus.clone() {
                    window.focus(&fh, cx);
                }
            }))
            .capture_key_down(cx.listener(|wb, event: &KeyDownEvent, _, cx| {
                let key = event.keystroke.key.as_str();
                let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                if wb.agent_chat.account_open && let Some(edit_id) = wb.agent_chat.editing_provider {
                    let target = if wb.agent_chat.provider_field_focus == 0 {
                        &mut wb.agent_chat.provider_key_input
                    } else {
                        &mut wb.agent_chat.provider_url_input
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
                        wb.agent_chat.provider_field_focus = if wb.agent_chat.provider_field_focus == 0 { 1 } else { 0 };
                    } else if key == "backspace" {
                        target.pop();
                    } else if key == "escape" {
                        wb.agent_chat.editing_provider = None;
                    } else if key == "enter" {
                        let cfg = ProviderConfig {
                            api_key: wb.agent_chat.provider_key_input.trim().to_string(),
                            base_url: wb.agent_chat.provider_url_input.trim().to_string(),
                            disabled: false,
                        };
                        wb.agent_chat.provider_configs.insert(edit_id.to_string(), cfg);
                        save_provider_configs(&wb.agent_chat.provider_configs);
                        wb.agent_chat.selected_provider = Some(edit_id);
                        wb.agent_chat.editing_provider = None;
                        wb.agent_chat.account_open = false;
                        wb.agent_chat.model_menu_open = true;
                        wb.agent_chat.models_status = format!("Querying {edit_id}...");
                        wb.agent_chat.models.clear();
                    } else if let Some(ch) = &event.keystroke.key_char {
                        target.push_str(ch);
                    }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if wb.agent_chat.search_open {
                    if ctrl && key == "v" {
                        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                            wb.agent_chat.search_query.push_str(text.trim_end_matches(&['\r', '\n'][..]));
                        }
                    } else if ctrl && key == "backspace" {
                        wb.agent_chat.search_query.clear();
                    } else if key == "backspace" {
                        wb.agent_chat.search_query.pop();
                    } else if key == "escape" {
                        wb.agent_chat.search_open = false;
                    } else if let Some(ch) = &event.keystroke.key_char {
                        wb.agent_chat.search_query.push_str(ch);
                    }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if key == "escape" {
                    wb.agent_chat.model_menu_open = false;
                    wb.agent_chat.effort_menu_open = false;
                    wb.agent_chat.mode_menu_open = false;
                    wb.agent_chat.context_menu_open = false;
                    wb.agent_chat.sidebar_open = false;
                    wb.agent_chat.account_open = false;
                    wb.agent_chat.settings_open = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .children(backdrop)
            .child(header)
            .child(context_bar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .on_mouse_move(cx.listener(move |wb, event: &gpui::MouseMoveEvent, _, cx| {
                        if wb.agent_chat.scrollbar_dragging && max_y > 1.0 {
                            let rel_y = (f32::from(event.position.y) - sb_origin_y - sb_thumb_h * 0.5).clamp(0.0, sb_track_h.max(1.0));
                            let target_y = if sb_track_h > 0.0 { (rel_y / sb_track_h) * max_y } else { 0.0 };
                            wb.agent_chat.scroll_handle.set_offset(gpui::point(px(0.), px(-target_y)));
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|wb, _, _, cx| {
                        if wb.agent_chat.scrollbar_dragging {
                            wb.agent_chat.scrollbar_dragging = false;
                            cx.notify();
                        }
                    }))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|wb, _, _, cx| {
                        if wb.agent_chat.scrollbar_dragging {
                            wb.agent_chat.scrollbar_dragging = false;
                            cx.notify();
                        }
                    }))
                    .child(self.text_selection_root(
                        MARKDOWN_TEXTS,
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .on_mouse_down(MouseButton::Left, cx.listener(|wb, _, window, cx| {
                                window.blur(cx);
                                let had_open = wb.agent_chat.model_menu_open
                                    || wb.agent_chat.effort_menu_open
                                    || wb.agent_chat.mode_menu_open
                                    || wb.agent_chat.context_menu_open
                                    || wb.agent_chat.sidebar_open
                                    || wb.agent_chat.search_open
                                    || wb.agent_chat.account_open
                                    || wb.agent_chat.settings_open;
                                if had_open {
                                    wb.agent_chat.model_menu_open = false;
                                    wb.agent_chat.effort_menu_open = false;
                                    wb.agent_chat.mode_menu_open = false;
                                    wb.agent_chat.context_menu_open = false;
                                    wb.agent_chat.sidebar_open = false;
                                    wb.agent_chat.search_open = false;
                                    wb.agent_chat.account_open = false;
                                    wb.agent_chat.settings_open = false;
                                    cx.notify();
                                }
                            }))
                            .child(body),
                        cx,
                    ))
                    .children(scrollbar_thumb)
                    .children(scroll_bottom_btn),
            )
            .child(footer)
            .children(conv_sidebar)
            .children(search_popup)
            .children(conv_menu_popup)
            .children(context_dropdown)
            .children(model_dropdown)
            .children(effort_dropdown)
            .children(slash_popup)
            .children(mode_dropdown)
    }
}
