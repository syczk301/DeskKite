//! Account sign-in and recovery share a form, separate from device passwords.
use super::*;

impl Desk {
    pub(super) fn conceal_password(&self, c: &mut Context<Self>) {
        if self.fields[1].read(c).revealed {
            self.fields[1].update(c, |f, c| {
                f.revealed = false;
                c.notify();
            });
        }
    }
    pub(super) fn clear_sign_in_secrets(&self, c: &mut Context<Self>) {
        for i in [1, 2] {
            self.fields[i].update(c, |f, c| {
                f.reset();
                c.notify();
            });
        }
    }
    fn switch_registration(&mut self, w: &mut Window, c: &mut Context<Self>) {
        if self.busy || self.pending_login.is_some() || !self.auth.is_null() {
            return;
        }
        self.register = !self.register;
        self.notice.clear();
        self.clear_sign_in_secrets(c);
        w.focus(&self.fields[0].read(c).focus_handle(c));
    }
    fn submit_sign_in(&mut self, w: &mut Window, c: &mut Context<Self>) {
        if self.busy
            || self.loading_credentials
            || self.pending_login.is_some()
            || !self.auth.is_null()
            || !matches!(self.page, Page::Account | Page::Home | Page::Overview)
        {
            return;
        }
        let count = if self.register { 3 } else { 2 };
        for i in 0..count {
            let field = self.fields[i].read(c);
            if field.composing() {
                return;
            }
            if field.content.is_empty() || i != 1 && field.content.trim().is_empty() {
                self.notice = ["请输入账号", "请输入密码", "请输入邀请码"][i].into();
                w.focus(&field.focus_handle(c));
                return;
            }
        }
        self.account(if self.register { "register" } else { "login" }, c);
    }
    fn login_keys(&mut self, e: &KeyDownEvent, w: &mut Window, c: &mut Context<Self>) {
        let key = &e.keystroke;
        if e.is_held
            || self.busy
            || !self.auth.is_null()
            || self.pending_login.is_some()
            || key.modifiers.platform
            || key.modifiers.control
            || key.modifiers.alt
        {
            return;
        }
        let count = if self.register { 3 } else { 2 };
        let Some(i) = (0..count).find(|&i| self.fields[i].read(c).focus_handle(c).is_focused(w)) else {
            return;
        };
        if self.fields[i].read(c).composing() {
            return;
        }
        match key.key.as_str() {
            "tab" => {
                let next = if key.modifiers.shift {
                    (i + count - 1) % count
                } else {
                    (i + 1) % count
                };
                w.focus(&self.fields[next].read(c).focus_handle(c));
            }
            "enter" | "return" if !key.modifiers.shift => {
                if i + 1 < count
                    && self.fields[i + 1].read(c).content.is_empty()
                    && !self.fields[i].read(c).content.is_empty()
                {
                    w.focus(&self.fields[i + 1].read(c).focus_handle(c));
                } else {
                    self.submit_sign_in(w, c);
                }
            }
            "escape" if self.register => self.switch_registration(w, c),
            _ => return,
        }
        c.stop_propagation();
        c.notify();
    }

    fn sign_in_field(&self, i: usize, p: Palette, c: &Context<Self>) -> Div {
        let label = ["账号", "密码", "邀请码"][i];
        let mut field = div().relative().w_full().child(self.fields[i].clone());
        if i == 1 {
            let show = self.fields[1].read(c).revealed;
            field = field.child(
                row()
                    .id("password-visibility")
                    .absolute()
                    .right(px(5.))
                    .top(px(4.))
                    .size(px(32.))
                    .justify_center()
                    .cursor_pointer()
                    .rounded_md()
                    .hover(|d| d.bg(rgba(0x6888bb19)))
                    .child(icon(
                        if show { "eye-off" } else { "eye" },
                        18.,
                        if show { p.accent } else { p.muted },
                    ))
                    .on_click(c.listener(|s, _, w, c| {
                        if s.busy {
                            return;
                        }
                        s.fields[1].update(c, |f, c| {
                            f.revealed = !f.revealed;
                            c.notify();
                        });
                        w.focus(&s.fields[1].read(c).focus_handle(c));
                        c.notify();
                    })),
            );
        }
        column()
            .gap(px(6.))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(13.))
                    .child(label),
            )
            .child(field)
    }
    fn sign_in_form(&self, p: Palette, small: bool, c: &Context<Self>) -> Div {
        let recovering = self.pending_login.is_some();
        let busy = self.loading_credentials;
        let title = if busy {
            "正在读取登录信息"
        } else if recovering {
            "恢复登录"
        } else if self.register {
            "创建账号"
        } else {
            "登录 DeskKite"
        };
        let subtitle = if busy {
            if cfg!(target_os = "macos") {
                "如果系统询问钥匙串访问权限，请核对应用名称后选择。"
            } else {
                "正在检查这台电脑上保存的登录信息。"
            }
        } else if recovering {
            if self.busy {
                "正在验证上次保存的登录信息…"
            } else {
                "暂时无法恢复上次登录。每 30 秒会自动重试。"
            }
        } else if self.register {
            "使用邀请码注册。登录后同账号电脑可以相互控制。"
        } else {
            "登录后，同一账号下的电脑可以相互控制。"
        };
        let mut form = column()
            .w_full()
            .max_w(px(340.))
            .flex_none()
            .gap(px(if small { 11. } else { 17. }))
            .child(
                column()
                    .gap(px(6.))
                    .mb(px(if small { 1. } else { 9. }))
                    .child(
                        heading(title)
                            .text_size(px(if small { 24. } else { 27. }))
                            .line_height(px(38.)),
                    )
                    .child(caption(subtitle, p)),
            );
        if busy {
            return form.child(caption("请稍候…", p));
        }
        if recovering {
            if !self.notice.is_empty() {
                form = form.child(self.status_note(p));
            }
            return if self.busy {
                form.child(muted_button("正在恢复登录…", p).h(px(42.)))
            } else {
                form.child(button("重试恢复登录", true, |s, _, c| s.account("sync", c), c).h(px(42.)))
                    .child(action_link("退出登录", p, |s, _, c| s.account("logout", c), c))
            };
        }
        for i in 0..if self.register { 3 } else { 2 } {
            form = form.child(self.sign_in_field(i, p, c));
        }
        if !self.notice.is_empty() {
            form = form.child(self.status_note(p));
        }
        let submit = if self.busy {
            muted_button(
                if self.register {
                    "正在注册…"
                } else {
                    "正在登录…"
                },
                p,
            )
        } else {
            button(
                if self.register {
                    "注册并登录"
                } else {
                    "登录"
                },
                true,
                |s, w, c| s.submit_sign_in(w, c),
                c,
            )
        };
        form.child(
            submit
                .h(px(43.))
                .mt_1()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(15.)),
        )
        .child(
            row()
                .justify_between()
                .gap_1()
                .child(
                    action_link(
                        if self.register {
                            "返回登录"
                        } else {
                            "使用邀请码注册"
                        },
                        p,
                        |s, w, c| s.switch_registration(w, c),
                        c,
                    )
                    .px_0(),
                )
                .child(action_link("远程协助", p, |s, w, c| s.open_assist(w, c), c).px_0()),
        )
    }
    pub(super) fn sign_in_page(
        &self,
        w: &mut Window,
        c: &mut Context<Self>,
        p: Palette,
        width: f32,
        height: f32,
    ) -> Div {
        let small = height < 595.;
        if !self.busy && self.pending_login.is_none() && (w.focused(c).is_none() || self.focus.is_focused(w))
        {
            w.focus(&self.fields[0].read(c).focus_handle(c));
        }
        let art_width = (width * 0.467).min(width - 398.);
        let art = div()
            .relative()
            .h_full()
            .w(px(art_width))
            .flex_none()
            .overflow_hidden()
            .bg(rgb(0x5596f2))
            .child(
                img(self.cover.clone())
                    .size_full()
                    .absolute()
                    .object_fit(ObjectFit::Cover),
            )
            .when(p.dark(), |d| {
                d.child(div().absolute().inset_0().bg(rgba(0x081e4943)))
            })
            .child(
                row()
                    .absolute()
                    .top(px(if small { 21. } else { 30. }))
                    .left(px(if small { 22. } else { 32. }))
                    .gap_2()
                    .child(img(self.logo.clone()).size(px(40.)))
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(white())
                            .child("DeskKite"),
                    ),
            );
        let settings = action_link(
            "设置",
            p,
            |s, _, c| {
                s.clear_sign_in_secrets(c);
                s.open_settings();
            },
            c,
        )
        .text_color(rgb(p.muted));
        let body = column()
            .h_full()
            .flex_1()
            .min_w_0()
            .child(
                row()
                    .flex_none()
                    .h(px(if small { 38. } else { 60. }))
                    .justify_end()
                    .pr_4()
                    .child(settings),
            )
            .child(
                column()
                    .id("sign-in-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        column()
                            .min_h_full()
                            .flex_none()
                            .justify_center()
                            .items_center()
                            .px(px(28.))
                            .py_2()
                            .child(self.sign_in_form(p, small, c)),
                    ),
            )
            .child(
                row()
                    .flex_none()
                    .h(px(if small { 38. } else { 60. }))
                    .justify_center()
                    .gap(px(6.))
                    .child(icon("lock", 14., p.dim()))
                    .child(caption("系统仅保存登录凭据，不保存密码", p).text_size(px(12.))),
            );
        div()
            .flex()
            .size_full()
            .on_key_down(c.listener(Self::login_keys))
            .child(art)
            .child(body)
    }
    pub(super) fn account_view(&self, p: Palette, c: &Context<Self>) -> Div {
        let name = self.auth["user"].as_str().unwrap_or("DeskKite");
        let mut page = column()
            .gap_5()
            .child(heading("账号与同步"))
            .child(
                row()
                    .gap_4()
                    .pt_3()
                    .child(
                        row()
                            .justify_center()
                            .size(px(56.))
                            .rounded_full()
                            .bg(rgb(p.clear_blue()))
                            .child(icon("user", 26., p.accent)),
                    )
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(heading(name).truncate().text_size(px(19.)))
                            .child(caption(
                                if self.directory_stale {
                                    "设备同步失败".into()
                                } else {
                                    format!("已同步 {} 台其他设备", self.peers.len())
                                },
                                p,
                            )),
                    )
                    .child(self.refresh_action(p, c)),
            )
            .child(line(p))
            .child(
                row()
                    .gap_3()
                    .child(icon("monitor", 19., p.muted))
                    .child(
                        column()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(self.local_name.clone()))
                            .child(caption(
                                format!("本机 ID  {}  ·  {}", self.id.id, self.access_summary(p).0),
                                p,
                            )),
                    )
                    .child(self.copy_id(&self.id.id, p, c)),
            )
            .child(line(p));
        if self.sign_out_prompt {
            let note = if self.host {
                "退出会断开已接入的设备、停止接收连接并关闭 DeskKite。"
            } else {
                "退出后将清除本机保存的登录信息，下次需要重新登录。"
            };
            page = page.child(
                column()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("确认退出当前账号？"),
                    )
                    .child(caption(note, p))
                    .child(
                        row()
                            .gap_2()
                            .child(button("取消", false, |s, _, _| s.sign_out_prompt = false, c))
                            .child(
                                button(
                                    "确认退出",
                                    true,
                                    |s, _, c| {
                                        if s.files.running() {
                                            s.notice = "请先完成或取消文件传输".to_owned();
                                            return;
                                        }
                                        if !s.busy && s.sign_out_prompt {
                                            s.account("logout", c);
                                        }
                                    },
                                    c,
                                )
                                .bg(rgb(0xc63842)),
                            ),
                    ),
            );
        } else {
            page = page.child(
                row().child(
                    button(
                        if self.host {
                            "退出登录并关闭 DeskKite"
                        } else {
                            "退出登录"
                        },
                        false,
                        |s, _, _| s.sign_out_prompt = true,
                        c,
                    )
                    .text_color(rgb(p.danger()))
                    .bg(rgba(0xdd474713)),
                ),
            );
        }
        page
    }
}
