use super::*;
impl Workbench {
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
                font_size: 14.0,
                line_height: 24.0,
                foreground: rgba(COL_TEXT).into(),
                link_foreground: rgba(COL_FILE).into(),
                action_handler: Some(Self::open_agent_chat_link),
                code_foreground: Some(rgba(COL_DIR).into()),
                code_background: Some(rgba(0xffffff0f).into()),
                selectable: true,
                code_font: None,
            };
            let code_md_style = MarkdownStyle { font_size: 12.5, line_height: 20.0, ..md_style };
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
                                    row = row.child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(before.to_string()));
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
                                                        .text_size(px(14.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(rgba(0x6c8ae4ff))
                                                        .child(fname.to_string()),
                                                ),
                                        );
                                        rest = &after_url[rp + 1..];
                                        continue;
                                    }
                                }
                                row = row.child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child("["));
                                rest = after_lb;
                            }
                            if !rest.trim().is_empty() {
                                row = row.child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).text_color(fg_primary).child(rest.to_string()));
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
                                card = card.child(div().cursor_text().font_weight(FontWeight::MEDIUM).child(asst_md));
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
                                            if wb.agent_chat.model_menu_open {
                                                let prov = wb.agent_chat.selected_provider.unwrap_or("").to_string();
                                                if (prov == "deepseek" || prov == "openrouter")
                                                    && !wb.agent_chat.live_balance_loading
                                                    && (wb.agent_chat.live_balance.is_none()
                                                        || now_unix_secs().saturating_sub(wb.agent_chat.live_balance_ts) > 60)
                                                {
                                                    wb.refresh_provider_balance_for(prov, cx);
                                                }
                                            }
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
            let configs = cached_provider_configs();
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
                        .text_size(px(12.))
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
                        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(fg_primary).child(bal))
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
                        .text_size(px(12.))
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
