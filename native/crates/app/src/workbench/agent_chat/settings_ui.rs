use super::*;
impl Workbench {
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
                    .and_then(|p| cached_text_file(&p))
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
                    && let Some(raw) = cached_text_file(&p)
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
                let configs = cached_provider_configs();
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
                let skills = cached_skills();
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

    pub(super) fn commit_rename(&mut self) {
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

}
