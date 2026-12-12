//! Preferences keep common actions visible without scrolling through release notes.
use super::*;

#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Section {
    #[default]
    Receive,
    Keys,
    Appearance,
    About,
}

impl Section {
    fn name(self) -> &'static str {
        match self {
            Self::Receive => "连接与权限",
            Self::Keys => "按键映射",
            Self::Appearance => "外观",
            Self::About => "关于与更新",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Receive => "settings-scroll",
            Self::Keys => "keyboard-scroll",
            Self::Appearance => "appearance-scroll",
            Self::About => "updates-scroll",
        }
    }
}

fn group(p: Palette) -> Div {
    column()
        .w_full()
        .flex_none()
        .px_4()
        .border_1()
        .border_color(rgb(p.line))
        .rounded_xl()
}
fn label(text: &str) -> Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.to_owned())
}
fn symbol(name: &'static str, p: Palette) -> Div {
    row()
        .size(px(38.))
        .flex_none()
        .rounded_lg()
        .bg(rgb(p.clear_blue()))
        .justify_center()
        .child(icon(name, 20., p.accent))
}

impl Desk {
    pub(super) fn preferences_view(&self, p: Palette, c: &mut Context<Self>, compact: bool) -> Div {
        let current = if self.page == Page::Keyboard {
            Section::Keys
        } else {
            self.preferences
        };
        let tabs = row()
            .w_full()
            .flex_none()
            .gap(px(if compact { 20. } else { 30. }))
            .border_b_1()
            .border_color(rgb(p.line))
            .children(
                [
                    Section::Receive,
                    Section::Keys,
                    Section::Appearance,
                    Section::About,
                ]
                .map(|section| {
                    let active = current == section;
                    // Only changes the active settings page.
                    column()
                        .id(section.key())
                        .gap(px(9.))
                        .cursor_pointer()
                        .text_color(rgb(if active { p.accent } else { p.muted }))
                        .hover(move |h| h.text_color(rgb(p.accent)))
                        .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(div().pt_2().pb_1().child(section.name()))
                        .child(
                            div()
                                .h(px(3.))
                                .rounded_full()
                                .when(active, |d| d.bg(rgb(p.accent))),
                        )
                        .on_click(c.listener(move |s, _, _, c| {
                            if section == Section::Receive {
                                s.open_settings();
                            } else {
                                s.preferences = section;
                                s.page = if section == Section::Keys {
                                    Page::Keyboard
                                } else {
                                    Page::Settings
                                };
                                s.notice.clear();
                            }
                            c.notify();
                        }))
                }),
            );
        let body = match current {
            Section::Receive => self.receiving_preferences(p, c, compact),
            Section::Keys => self.keyboard_preferences(p, c),
            Section::Appearance => self.appearance_preferences(p, c),
            Section::About => self.about_preferences(p, c),
        };
        column()
            .flex_1()
            .min_h_0()
            .gap(px(if compact { 9. } else { 14. }))
            .child(heading("设置").flex_none())
            .child(tabs)
            .child(
                div()
                    .id(SharedString::from(format!("pane-{}", current.key())))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body.w_full().max_w(px(820.)).pt_1().pb_3()),
            )
    }

    pub(super) fn access_summary(&self, p: Palette) -> (&'static str, u32) {
        if self.auth.is_null() {
            return ("未登录", p.muted);
        }
        let state = self.host_availability();
        if state == HostAvailability::NeedsScreen {
            return ("本机待录屏授权", p.warning);
        }
        if !self.host {
            return ("本机暂不可被控", p.warning);
        }
        if self.directory_stale {
            return ("本机状态同步失败", p.warning);
        }
        if self.directory_refresh.published_host != Some(state) {
            return ("本机状态同步中", p.muted);
        }
        if state == HostAvailability::WatchOnly {
            return ("本机仅可观看", p.accent);
        }
        (self.receiving_status(), p.good())
    }
    fn receiving_preferences(&self, p: Palette, c: &Context<Self>, compact: bool) -> Div {
        let signed = !self.auth.is_null();
        let state = self.host_availability();
        let (text, color) = self.access_summary(p);
        let header = row()
            .gap_3()
            .py_3()
            .child(symbol("monitor", p))
            .child(
                column()
                    .min_w_0()
                    .flex_1()
                    .child(label(&self.local_name).truncate())
                    .child(
                        row()
                            .gap_1()
                            .child(caption(format!("本机 ID  {}", self.id.id), p))
                            .child(self.copy_id(&self.id.id, p, c)),
                    ),
            )
            .child(
                row()
                    .gap_2()
                    .max_w(px(if compact { 150. } else { 210. }))
                    .child(dot(color))
                    .child(
                        div()
                            .min_w_0()
                            .text_color(rgb(color))
                            .text_size(px(13.))
                            .child(text),
                    ),
            );
        let mut access = column().gap_2().py_3();
        if self.engine.is_none() {
            access = access.child(caption("未找到远控核心，请检查安装文件。", p).text_color(rgb(p.warning)));
        }
        if !signed {
            access = access.child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(caption("登录后，同一账号下的电脑可以相互控制。", p))
                    .child(div().flex_1())
                    .child(button("登录账号", true, |s, w, c| s.go_to_sign_in(w, c), c)),
            );
        } else {
            let hint = match state {
                HostAvailability::NeedsScreen => {
                    "你的 Mac 可以控制其他电脑。授权屏幕录制后，对方才能查看本机。"
                }
                HostAvailability::WatchOnly => "同一账号的设备可以查看本机。授权键鼠控制后即可操作。",
                HostAvailability::Control => "登录后同一账号的设备可以互相控制，退出应用即停止。",
                HostAvailability::Closed => "远控服务暂不可用，请检查应用或重新同步。",
            };
            access = access.child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(icon("shield", 19., color))
                    .child(caption(hint, p).flex_1().min_w(px(200.)))
                    .when(
                        (self.directory_stale || state == HostAvailability::Closed) && !self.busy,
                        |d| d.child(button("重新同步", false, |s, _, c| s.account("sync", c), c)),
                    ),
            );
        }
        let background_note = if cfg!(windows) {
            "关窗后继续运行。单击托盘图标打开，右键可退出。"
        } else {
            "关窗后继续运行。点程序坞图标打开，按 ⌘Q 退出。"
        };
        access=access.child(row().gap_2().child(caption(background_note,p).flex_1())
            .child(action_link("退出 DeskKite",p,|s,w,c|{if s.request_exit(w,c){w.remove_window();}},c)));
        let mut body = column()
            .gap(px(if compact { 12. } else { 19. }))
            .child(group(p).child(header).child(line(p)).child(access));
        #[cfg(target_os = "macos")]
        {
            let (screen, input) = self.permissions.unwrap_or_default();
            let mut tools = row()
                .gap_2()
                .flex_wrap()
                .child(label("系统权限"))
                .child(div().flex_1());
            if let Some(app) = std::env::current_exe().ok().and_then(preview_bundle) {
                tools = tools.child(action_link(
                    "在访达中显示当前版本",
                    p,
                    move |_, _, cx| cx.reveal_path(&app),
                    c,
                ));
            }
            tools = tools.child(action_link("重新检查", p, |s, _, _| s.refresh_permissions(), c));
            let mut permissions = group(p);
            for permission in [MacAccess::Screen, MacAccess::Input] {
                let granted = permission.granted((screen, input));
                let action = permission.action(granted, self.requested[permission as usize]);
                let text = format!("{}{}", action, permission.name());
                if matches!(permission, MacAccess::Input) {
                    permissions = permissions.child(line(p));
                }
                permissions = permissions.child(
                    row()
                        .gap_3()
                        .py(px(if compact { 9. } else { 14. }))
                        .child(icon(
                            if matches!(permission, MacAccess::Screen) {
                                "monitor"
                            } else {
                                "cursor"
                            },
                            20.,
                            p.muted,
                        ))
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(div().font_weight(FontWeight::MEDIUM).child(permission.name()))
                                .child(caption(permission.reason(), p).text_size(px(12.))),
                        )
                        .child(
                            row()
                                .gap(px(5.))
                                .child(dot(if granted { p.good() } else { p.warning }))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(rgb(if granted { p.good() } else { p.warning }))
                                        .child(if granted { "已授权" } else { "未授权" }),
                                ),
                        )
                        .child(
                            button(
                                &text,
                                false,
                                move |s, _, cx| {
                                    let before = host_permissions();
                                    if !permission.granted(before) && !s.requested[permission as usize] {
                                        s.requested[permission as usize] = true;
                                        permission.request();
                                    } else {
                                        cx.open_url(permission.pane());
                                    }
                                    s.refresh_permissions();
                                },
                                c,
                            )
                            .px_3()
                            .text_size(px(13.))
                            .h(px(32.)),
                        ),
                );
            }
            body =
                body.child(
                    column()
                        .gap_2()
                        .child(tools)
                        .child(permissions)
                        .when(!screen || !input, |d| {
                            d.child(caption(if !screen{
                    "先授权屏幕录制。若未弹窗，请在系统设置中添加当前版本，按系统提示重新打开。"
                }else{"键鼠尚未授权，其他设备只能观看画面。"},p))
                        }),
                );
        }
        if self.host
            && signed
            && dk_core::terminal_directory(&self.auth)
            && state == HostAvailability::Control
        {
            body=body.child(column().gap_2().child(label("本机终端"))
                .child(group(p).child(row().gap_3().py_3().flex_wrap()
                    .child(caption("开放申请 2 分钟，期间暂停其他接入。核对设备 ID 并同意后，对方才能以当前用户身份执行命令。",p).min_w(px(220.)).flex_1())
                    .child(button("等待一次终端申请",false,|s,_,c|s.arm_terminal(c),c)))));
        }
        body
    }

    fn keyboard_preferences(&self, p: Palette, c: &Context<Self>) -> Div {
        let mac = cfg!(target_os = "macos");
        let sources = if mac {
            ["Command  ⌘", "Option  ⌥", "Control  ⌃", "Delete", "Fn + Delete"]
        } else {
            ["Ctrl", "Alt", "Win", "Backspace", "Delete"]
        };
        let modifiers = if mac {
            ["Ctrl", "Alt", "Win"]
        } else {
            ["⌘ Command", "⌥ Option", "⌃ Control"]
        };
        let deletion = if mac {
            ["Backspace", "Delete"]
        } else {
            ["Delete", "Fn + Delete"]
        };
        let mut card = group(p);
        for (i, src) in sources.into_iter().enumerate() {
            let keys: &[&str] = if i < 3 { &modifiers } else { &deletion };
            let options = row()
                .gap(px(4.))
                .children(keys.iter().enumerate().map(|(j, key)| {
                    button(
                        key,
                        self.shortcuts.0[i] == j as u8,
                        move |s, _, _| {
                            let mut chosen = s.shortcuts;
                            chosen.0[i] = j as u8;
                            s.save_shortcuts(chosen);
                        },
                        c,
                    )
                    .id(SharedString::from(format!("mapping-{i}-{j}")))
                    .min_w(px(68.))
                    .px_2()
                    .text_size(px(13.))
                    .h(px(31.))
                }));
            if i != 0 {
                card = card.child(line(p));
            }
            card = card.child(
                row()
                    .py(px(9.))
                    .gap_3()
                    .child(div().w(px(110.)).font_weight(FontWeight::MEDIUM).child(src))
                    .child(icon("arrow", 17., p.dim()))
                    .child(div().flex_1())
                    .child(options),
            );
        }
        column()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .gap_1()
                    .child(label(if mac {
                        "远控 Windows 按键映射"
                    } else {
                        "远控 Mac 按键映射"
                    }))
                    .child(action_link(
                        "还原默认按键映射",
                        p,
                        |s, _, _| s.save_shortcuts(Shortcuts::default()),
                        c,
                    )),
            )
            .child(caption(
                "左侧是本机按键，右侧是远端收到的按键。系统保留的快捷键可能由本机处理。",
                p,
            ))
            .child(card)
    }

    fn appearance_preferences(&self, p: Palette, c: &Context<Self>) -> Div {
        let modes = [("跟随系统", "monitor"), ("浅色", "sun"), ("深色", "moon")];
        let tiles = row()
            .gap_3()
            .children(modes.into_iter().enumerate().map(|(i, (title, symbol))| {
                let selected = self.theme == i;
                let dark = i == 2 || i == 0 && p.dark();
                let base = if dark { 0x212a39 } else { 0xffffff };
                let nav = if dark { 0x344156 } else { 0xeaf0f8 };
                let block = if dark { 0x546078 } else { 0xe0e7f2 };
                let preview = row()
                    .h(px(92.))
                    .w_full()
                    .rounded_md()
                    .bg(rgb(base))
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(p.line))
                    .child(
                        column()
                            .px_2()
                            .py_3()
                            .gap_2()
                            .w(relative(0.3))
                            .h_full()
                            .bg(rgb(nav))
                            .child(dot(BLUE))
                            .child(div().h(px(6.)).bg(rgb(BLUE)).rounded_sm())
                            .child(div().h(px(4.)).bg(rgb(block)).rounded_sm()),
                    )
                    .child(
                        column()
                            .p_3()
                            .gap_2()
                            .flex_1()
                            .child(div().w(relative(0.6)).h(px(7.)).rounded_sm().bg(rgb(block)))
                            .child(div().w_full().h(px(24.)).rounded_sm().bg(rgb(nav)))
                            .child(div().w(relative(0.5)).h(px(9.)).rounded_sm().bg(rgb(BLUE))),
                    );
                column()
                    .id(title)
                    .flex_1()
                    .gap_3()
                    .p_3()
                    .rounded_lg()
                    .cursor_pointer()
                    .border_1()
                    .border_color(rgb(if selected { p.accent } else { p.line }))
                    .when(selected, |d| d.bg(rgba(0x397ef411)))
                    .hover(move |d| d.border_color(rgb(p.accent)))
                    .child(preview)
                    .child(
                        row()
                            .gap_2()
                            .child(icon(symbol, 17., p.muted))
                            .child(title)
                            .child(div().flex_1())
                            .when(selected, |d| d.child(icon("check", 17., p.accent))),
                    )
                    .on_click(c.listener(move |s, _, _, c| {
                        if std::fs::write(s.root.join("theme"), i.to_string()).is_ok() {
                            s.theme = i;
                            s.notice.clear();
                        } else {
                            s.notice = "未能保存外观，仍使用原设置".into();
                        }
                        c.notify();
                    }))
            }));
        column()
            .gap_4()
            .child(label("主题"))
            .child(tiles)
            .child(caption("仅更改本机 DeskKite 的外观，远端桌面保持原样。", p))
    }

    fn about_preferences(&self, p: Palette, c: &mut Context<Self>) -> Div {
        let mut group = group(p).child(
            row()
                .py_5()
                .gap_3()
                .child(img(self.logo.clone()).size(px(54.)))
                .child(
                    column()
                        .gap_1()
                        .flex_1()
                        .child(label("DeskKite"))
                        .child(caption(format!("版本  {}", dk_core::updates::CURRENT), p)),
                )
                .when(!self.update_download.busy(), |r| {
                    r.child(button(
                        if self.checking_update {
                            "正在检查…"
                        } else {
                            "检查更新"
                        },
                        false,
                        |s, _, c| s.check_preview_update(c),
                        c,
                    ))
                }),
        );
        if let Some(result) = &self.update_result {
            let status = match result {
                Ok(v) => &v.message,
                Err(e) => e,
            };
            let mut tools = row().py_4().flex_wrap().gap_3().child(caption(status, p));
            if let Ok(update) = result {
                if update.installer.is_some() {
                    tools = self.installer_controls(tools, c);
                } else if update.release_url.is_some() {
                    tools = tools.child(caption("发行页缺少可校验的安装包", p));
                }
                if let Some(url) = update.release_url.clone() {
                    tools = tools.child(action_link(
                        "查看发行说明",
                        p,
                        move |_, _, cx| cx.open_url(&url),
                        c,
                    ));
                }
            }
            group = group.child(line(p)).child(tools);
        }
        column().gap_3().child(group)
    }
}
