//! The video origin stays fixed as tools open. Floating panels render over the
//! live video, with input routed exclusively to local controls until dismissed.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Network,
    Text,
    Controls,
}

const INK: u32 = 0x182331;

fn strip_action(
    label: &'static str,
    glyph: &'static str,
    cb: impl Fn(&mut Desk, &mut Window, &mut Context<Desk>) + 'static,
    c: &Context<Desk>,
) -> Stateful<Div> {
    action_area(label, cb, c)
        .flex_none()
        .justify_center()
        .rounded_md()
        .w(px(34.))
        .h(px(31.))
        .hover(move |h| {
            h.bg(rgb(if label == "断开" {
                0xffd6d6
            } else {
                0xf1f4f6
            }))
        })
        .child(icon(glyph, 17., INK))
}

fn clock(sec: u64) -> String {
    format!("{:02}:{:02}:{:02}", sec / 3600, sec / 60 % 60, sec % 60)
}

// Keep the active monitor visible even when the host has more outputs than fit.
fn visible_tabs(count: usize, current: usize, room: f32) -> (std::ops::Range<usize>, f32) {
    let paged = room < 96. * count as f32;
    let available = if paged { room - 68. } else { room };
    let slots = ((available / 85.) as usize).max(1).min(count);
    let first = current.saturating_sub(slots / 2).min(count - slots);
    (
        first..first + slots,
        (available / slots as f32).clamp(50., 230.).floor(),
    )
}

#[cfg(test)]
mod strip_tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn active_monitor_remains_visible() {
        for n in 1..=16 {
            for i in 0..n {
                for room in [190., 264., 340., 518., 1000.] {
                    let (range, width) = visible_tabs(n, i, room);
                    assert!(range.contains(&i) && range.end <= n);
                    assert!(
                        range.len() as f32 * width + if range.len() < n { 68. } else { 0. } <= room
                    );
                }
            }
        }
        assert_eq!(clock(18585), "05:09:45");
    }
}

impl Desk {
    pub(super) fn privacy_path(&self) -> Option<PathBuf> {
        let user = self.auth["user"].as_str().filter(|u| !u.is_empty())?;
        if self.target.is_empty() || self.target.len()>32 ||
            !self.target.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'_' || b==b'-') { return None; }
        let owner = user.as_bytes().iter().map(|n|format!("{n:02x}")).collect::<String>();
        Some(self.root.join(format!("privacy-{owner}-{}",self.target)))
    }

    pub(super) fn viewer_name(&self) -> String {
        self.peers
            .iter()
            .find(|p| p.id == self.target && self.directory_target)
            .map(display_name)
            .unwrap_or(&self.target)
            .to_owned()
    }
    fn tools_ready(&self) -> bool {
        self.page == Page::Viewer
            && !self.exit_prompt
            && !self.interrupted
            && !self.confirm
            && !self.ask
            && !self.editor
            && self.frame.is_some()
            && self.switching.is_none()
    }
    pub(super) fn close_panels(&mut self) {
        self.files.open = false;
        self.exchange.open = false;
        self.stats.open = false;
        self.direct_panel = false;
        self.menu = false;
    }
    pub(super) fn back_from_tool(&mut self) {
        let show_controls = self.menu && !self.direct_panel;
        self.close_panels();
        self.menu = show_controls;
    }
    fn toggle_tool(&mut self, tool: Tool, w: &mut Window, c: &mut Context<Self>) {
        if !self.tools_ready() {
            return;
        }
        if tool == Tool::Text && (self.view || !self.remote_input) {
            return;
        }
        let close = match tool {
            Tool::Network => self.stats.open,
            Tool::Text => false,
            Tool::Controls => {
                self.menu && !self.exchange.open && !self.files.open && !self.stats.open
            }
        };
        self.release_inputs();
        self.close_panels();
        w.focus(&self.focus);
        if close {
            return;
        }
        match tool {
            Tool::Network => self.stats.open = true,
            Tool::Text => {
                if self.input_ready() {
                    self.editor = true;
                    w.focus(&self.fields[5].read(c).focus_handle(c));
                }
            }
            Tool::Controls => self.menu = true,
        }
    }
    fn toggle_remote_fullscreen(&mut self, w: &mut Window) {
        if !self.tools_ready() {
            return;
        }
        self.release_inputs();
        self.close_panels();
        self.fullscreen_from_session = !w.is_fullscreen();
        self.fullscreen_requested = self.fullscreen_from_session.then(Instant::now);
        w.focus(&self.focus);
        w.toggle_fullscreen();
    }
    pub(super) fn request_disconnect(&mut self, w: &mut Window, c: &mut Context<Self>) {
        if self.confirm || self.exit_prompt {
            return;
        }
        if self.interrupted {
            self.leave_viewer(c);
            return;
        }
        self.close_panels();
        self.release_inputs();
        self.stop_auto("正在确认断开，已停止同步");
        self.reset_editor(c);
        self.confirm = true;
        w.focus(&self.focus);
    }

    pub(super) fn viewer_bar(&self, w: &Window, c: &Context<Self>) -> Div {
        let layer = row().w_full().flex_none().h(px(session_window::BAR_HEIGHT));
        let signal = self.signal_center.clone();
        let width = f32::from(w.viewport_size().width);
        let screens = self.displays.len();
        let auto = self.exchange.auto.is_some();
        let ready = self.tools_ready();
        let pending = self.switch_frame.is_some();
        let fullscreen = w.is_fullscreen();
        let compact = width < 900.;
        let paused = self.view || !self.remote_input;
        let name_width = if width < 820. { 116. } else { 158. };
        // Always reserve the right-hand actions before sizing the display strip.
        let room = width
            - name_width
            - 182.
            - if fullscreen { 0. } else { 34. }
            - if paused { 78. } else { 0. }
            - if compact { 52. } else { 124. }
            - if auto || self.files.running() {
                32.
            } else {
                0.
            };
        let mut bar = row()
            .id("session-dock")
            .occlude()
            .w_full()
            .h(px(session_window::BAR_HEIGHT))
            .px(px(6.))
            .bg(rgb(0xd9dee3))
            .text_size(px(13.))
            .text_color(rgb(INK))
            .whitespace_nowrap()
            .child(
                row()
                    .flex_none()
                    .max_w(px(name_width))
                    .px(px(10.))
                    .gap(px(8.))
                    .child(img(self.logo.clone()).size(px(21.)).flex_none())
                    .child(div().min_w_0().truncate().child(self.viewer_name())),
            )
            .when(paused, |b| {
                b.child(
                    div()
                        .flex_none()
                        .pr_2()
                        .text_size(px(12.))
                        .text_color(rgb(0x854506))
                        .child(if self.view {
                            "仅观看"
                        } else {
                            "键鼠已暂停"
                        }),
                )
            });
        if screens > 0 && (ready || self.switching.is_some()) {
            let current = self.selected_display.unwrap_or(self.index).min(screens - 1);
            let (range, tab_width) = visible_tabs(screens, current, room);
            let overflow = range.len() < screens;
            if overflow {
                bar = bar.child(strip_action(
                    "上一屏",
                    "left",
                    move |s, w, _| s.choose_display((current + screens - 1) % screens, w),
                    c,
                ));
            }
            for i in range {
                let selected = i == current;
                let label = if tab_width >= 166. {
                    self.display_label(i)
                } else if tab_width >= 94. {
                    format!("显示屏 {}", i + 1)
                } else {
                    format!("屏 {}", i + 1)
                };
                let tab = action_area(
                    &format!("显示屏 {}", i + 1),
                    move |s, w, _| s.choose_display(i, w),
                    c,
                )
                .flex_none()
                .w(px(tab_width))
                .h(px(36.))
                .mt(px(6.))
                .pb(px(5.))
                .rounded_t(px(11.))
                .gap(px(7.))
                .px(px(if tab_width < 94. { 6. } else { 11. }))
                .when(selected, |b| b.bg(white()).font_weight(FontWeight::MEDIUM))
                .when(!selected && ready, |b| b.hover(|h| h.bg(rgb(0xeceff2))))
                .when(tab_width >= 90., |b| b.child(icon("monitor", 17., if pending && selected { BLUE } else { INK })))
                .child(div().flex_1().min_w_0().truncate().child(label));
                bar = bar.child(tab.when(pending && selected, |t| t.child(dot(BLUE))));
            }
            if overflow {
                bar = bar.child(strip_action(
                    "下一屏",
                    "right",
                    move |s, w, _| s.choose_display((current + 1) % screens, w),
                    c,
                ));
            }
        }
        if ready || pending {
            let tint = match self.stats.latency_ms() {
                Some(180..) => 0xb54b3a,
                Some(90..) => 0xb16c00,
                Some(_) => 0x02996b,
                None => 0x627487,
            };
            bar = bar
                .child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .mx(px(6.))
                        .h(px(18.))
                        .bg(rgb(0xb9c1c9)),
                )
                .child(
                    row().flex_none().on_children_prepainted(move |bounds,_,_|{
                        if let Some(b)=bounds.first(){signal.set(b.center().x);}
                    }).child(action_area("网络状态", |s, w, c| s.toggle_tool(Tool::Network, w, c), c)
                        .h(px(30.))
                        .px_2()
                        .rounded_md()
                        .gap(px(7.))
                        .flex_none()
                        .hover(|h| h.bg(rgba(0xffffff77)))
                        .child(icon("signal", 16., tint))
                        .when(!compact, |b| {
                            b.child(
                                div()
                                    .text_color(rgb(0x455566))
                                    .child(clock(self.stats.seconds)),
                            )
                        }).when(self.stats.open, |a| a.bg(white()))),
                );
        }
        bar = bar.child(div().flex_1().min_w_0());
        if ready || pending {
            if auto || self.files.running() {
                bar = bar.child(icon(
                    if auto { "clipboard" } else { "folder" },
                    16.,
                    0x007753,
                ));
            }
            bar = bar.child(
                action_area("控制中心", |s, w, c| s.toggle_tool(Tool::Controls, w, c), c)
                    .flex_none()
                    .h(px(31.))
                    .px_2()
                    .mx(px(4.))
                    .gap(px(6.))
                    .rounded_md()
                    .when(self.menu, |b| b.bg(white()))
                    .hover(|h| h.bg(rgba(0xffffffaa)))
                    .child(icon("tune", 17., INK))
                    .child("控制中心"),
            );
            if !fullscreen {
                bar = bar.child(strip_action(
                    "最小化",
                    "minimize",
                    |s, w, _| {
                        s.release_inputs();
                        w.minimize_window()
                    },
                    c,
                ));
            }
            bar = bar.child(strip_action(
                if fullscreen { "退出全屏" } else { "全屏" },
                if fullscreen { "restore" } else { "full" },
                |s, w, _| s.toggle_remote_fullscreen(w),
                c,
            ));
        }
        bar = bar.child(strip_action(
            "断开",
            "close",
            |s, w, c| s.request_disconnect(w, c),
            c,
        ));
        layer.child(bar).when(self.confirm || self.editor, |layer| layer.relative().child(div().absolute().inset_0().occlude()))
    }

    pub(super) fn controls_panel(
        &self,
        c: &Context<Self>,
        p: Palette,
        fullscreen: bool,
        short: bool,
    ) -> Stateful<Div> {
        let sub = |text: &str| {
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(13.))
                .child(text.to_owned())
        };
        let selected = self.bitrate_request.map(|(rate,_)| rate)
            .or_else(|| self.stats.matching_preset());
        let privacy = self.curtain_default;
        let mut panel = column()
            .p(px(if short { 12. } else { 16. }))
            .gap(px(if short { 6. } else { 12. }))
            .w_full()
            .flex_none()
            .child(
                row()
                    .gap_2()
                    .child(icon("tune", 20., p.accent))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("控制中心"),
                    )
                    .child(action_link(
                        if fullscreen {
                            "退出全屏"
                        } else {
                            "进入全屏"
                        },
                        p,
                        |s, w, _| s.toggle_remote_fullscreen(w),
                        c,
                    ))
                    .child(
                        button(
                            "返回桌面",
                            false,
                            |s, w, _| {
                                s.close_panels();
                                w.focus(&s.focus);
                            },
                            c,
                        )
                        .h(px(30.))
                        .px_3()
                        .text_size(px(13.)),
                    ),
            )
            ;
        let typing = !self.view && self.remote_input && self.input_display_ready();
        let multiple = self.displays.len() > 1;
        if typing || multiple || self.exchange.auto.is_some() {
            panel = panel.child(
                row()
                    .gap_2()
                    .when(typing, |b| {
                        b.child(
                            button("输入", false, |s, w, c| s.toggle_tool(Tool::Text, w, c), c)
                                .flex_1()
                                .px_2()
                                .text_size(px(13.))
                                .h(px(32.)),
                        )
                    })
                    .when(multiple, |b| {
                        b.child(
                            button(
                                "切换到下一个屏幕",
                                false,
                                |s, w, _| {
                                    if s.displays.len() > 1 && s.index < s.displays.len() {
                                        s.choose_display((s.index + 1) % s.displays.len(), w);
                                    }
                                },
                                c,
                            )
                            .flex_1()
                            .px_1()
                            .text_size(px(12.))
                            .h(px(32.)),
                        )
                    })
                    .when(self.exchange.auto.is_some(), |b| {
                        b.child(
                            button("停止同步", false, |s, _, _| s.stop_auto("已停止交换"), c)
                                .flex_1()
                                .px_1()
                                .text_size(px(12.))
                                .h(px(32.)),
                        )
                    }),
            );
        }
        if self.viewer_account_tools() {
            panel = panel.child(
                row()
                    .gap_2()
                    .child(
                        button(
                            if self.files.running() {
                                "文件传输中"
                            } else {
                                "文件传输"
                            },
                            self.files.running(),
                            |s, _, _| {
                                if s.tools_ready() && s.viewer_account_tools() {
                                    s.direct_panel = false;
                                    s.show_files(0);
                                }
                            },
                            c,
                        )
                        .h(px(32.))
                        .flex_1()
                        .px_2()
                        .text_size(px(13.)),
                    )
                    .child(
                        button(
                            if self.exchange.auto.is_some() {
                                "文字剪贴板 · 自动同步"
                            } else if self.exchange.enabled {
                                "文字剪贴板 · 已开启"
                            } else {
                                "文字剪贴板"
                            },
                            self.exchange.enabled,
                            |s, _, _| {
                                if s.tools_ready() && s.viewer_account_tools() {
                                    s.direct_panel = false;
                                    s.exchange.open = true;
                                }
                            },
                            c,
                        )
                        .flex_1()
                        .h(px(32.))
                        .px_2()
                        .text_size(px(13.)),
                    ),
            );
        }
        panel = panel
            .child(line(p))
            .child(
                row().justify_between()
                    .child(sub("目标码率"))
                    .child(sub(&selected.map(|n|format!("{n} Mbps")).unwrap_or_else(||"自动".into()))
                        .text_color(rgb(p.accent))),
            )
            .child(row().gap_2().children([8, 15, 20, 30].map(|n| {
                button(
                    &format!("{n} Mbps"),
                    selected == Some(n),
                    move |s, _, _| {
                        if s.tools_ready() {
                            s.request_bitrate(n, s.dims);
                        }
                    },
                    c,
                )
                .flex_1()
                .px_1()
                .h(px(32.))
                .text_size(px(13.))
            })))
            .child(
                row()
                    .justify_between()
                    .child(sub("帧率上限"))
                     .child(sub(&self.stats.frame_limit(self.fps)).text_color(rgb(p.accent))
                        .when(self.fps == 0, |v| v.bg(rgb(BLUE)).text_color(white())
                            .rounded_md().px_2().py_1().text_size(px(12.))))
                    .child(caption(format!("当前解码  {}", self.stats.current_fps()), p).text_size(px(12.))),
            )
            .child(row().gap(px(6.)).children([30, 60, 90, 120, 160].map(|n| {
                button(
                    &format!("{n} FPS"),
                    self.fps == n,
                    move |s, _, _| {
                        if s.tools_ready() {
                            s.set_frame_rate(n);
                        }
                    },
                    c,
                )
                .flex_1()
                .px_1()
                .h(px(32.))
                .text_size(px(12.))
            })));
        if self.viewer_account_tools() {
            if let Some(note) = self.remote_curtain.note() {
                let mut security = row().gap_3().flex_wrap();
                if let Some((label, action)) = self.remote_curtain.action() {
                    security = security.child(
                        button(
                            label,
                            false,
                            move |s, _, c| {
                                if !s.tools_ready()
                                    || !s.viewer_account_tools()
                                    || s.remote_curtain.action() != Some((label, action))
                                {
                                    return;
                                }
                                s.curtain_pending = false;
                                let ok = s.send(json!({"op":"curtain_request","text":action}));
                                s.remote_curtain.submitted(action, ok);
                                c.notify();
                            },
                            c,
                        )
                        .px_3()
                        .h(px(32.))
                        .text_size(px(13.)),
                    );
                }
                panel = panel.child(line(p)).child(security.child(caption(note, p).flex_1().text_size(px(12.))))
                    .child(action_area("默认开启隐私屏", |s,_,_| {
                        if !s.viewer_account_tools() || !s.tools_ready() {return;}
                        let Some(path)=s.privacy_path() else {s.curtain_save_error=true;return;};
                        let result=if s.curtain_default { std::fs::remove_dir(path) }
                            else { std::fs::create_dir(path) };
                        s.curtain_save_error=result.is_err();
                        if result.is_ok() { s.curtain_default=!s.curtain_default; }
                    }, c).w_full().justify_between().h(px(30.))
                    .child(sub("下次控制此设备时默认开启隐私屏"))
                    .child(row().w(px(36.)).h(px(21.)).px(px(3.)).rounded_full()
                        .bg(rgb(if privacy {BLUE} else {0x909bac}))
                        .when(privacy,|d|d.justify_end()).child(div().size(px(15.)).rounded_full().bg(white()))))
                    .when(self.curtain_save_error, |d| d.child(caption("未保存，请检查本机设置目录",p)));
            }
        }
        div()
            .id("session-controls")
            .w(px(430.))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .rounded_xl()
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.paper))
            .shadow_md()
            .child(panel)
    }

    pub(super) fn confirm_disconnect(&self, p: Palette, c: &Context<Self>) -> Div {
        let saving = self.files.committing();
        let note = if saving {
            "文件正在保存，请稍后再断开。"
        } else if self.files.running() {
            "断开将中止当前文件传输。"
        } else {
            "确认后将关闭远控窗口，DeskKite 主界面会保留。"
        };
        let card = column()
            .w(px(386.))
            .max_w_full()
            .bg(rgb(p.paper))
            .rounded_xl()
            .shadow_lg()
            .p_5()
            .gap_3()
            .child(
                row()
                    .gap_2()
                    .child(icon("disconnect", 20., p.danger()))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("断开当前连接？"),
                    ),
            )
            .child(div().w_full().text_size(px(15.)).child(self.viewer_name()))
            .child(caption(note, p))
            .child(
                row()
                    .gap_3()
                    .mt_1()
                    .justify_end()
                    .child(button(
                        "继续连接",
                        false,
                        |s, w, _| {
                            s.confirm = false;
                            w.focus(&s.focus);
                        },
                        c,
                    ))
                    .when(!saving, |d| {
                        d.child(
                            button(
                                "确认断开",
                                true,
                                |s, _, c| {
                                    if s.confirm && !s.files.committing() {
                                        s.leave_viewer(c);
                                    }
                                },
                                c,
                            )
                            .bg(rgb(0xca3844)),
                        )
                    }),
            );
        self.modal_on_video(card)
    }
    pub(super) fn modal_on_video(&self, card: Div) -> Div {
        let mut scene = div().relative().size_full().bg(rgb(VIDEO_BACKGROUND));
        if let Some(frame) = &self.frame {
            scene = scene.child(self.stats.drawing.video(frame.clone()));
        }
        scene.child(
            row()
                .absolute()
                .inset_0()
                .justify_center()
                .bg(rgba(0x0b13245e))
                .p_4()
                .child(card),
        )
    }
    pub(super) fn verify_remote(&mut self, w: &mut Window, c: &mut Context<Self>) {
        if !self.ask
            || self.confirm
            || self.page != Page::Viewer
            || self.interrupted
            || self.fields[4].read(c).composing()
        {
            return;
        }
        let value = self.field(4, c);
        if value.is_empty() {
            self.notice = "请输入远控密码".into();
            w.focus(&self.fields[4].read(c).focus_handle(c));
            return;
        }
        let sent = self.send(json!({"op":"password","text":value}));
        self.fields[4].update(c, |f, c| {
            f.reset();
            c.notify();
        });
        if sent {
            self.ask = false;
            self.frame_wait = Some(FrameWait::new(ViewerStage::Authenticating, Instant::now()));
            self.notice = ViewerStage::Authenticating.pending().into();
            w.focus(&self.focus);
        } else {
            self.notice = "验证请求发送失败，请重试".into();
        }
    }
    pub(super) fn password_dialog(&self, p: Palette, c: &Context<Self>) -> Div {
        let hint = match self.notice.as_str() {
            "远控密码不正确，请重试" | "请输入远控密码" | "验证请求发送失败，请重试" => {
                Some(self.notice.clone())
            }
            _ => None,
        };
        column()
            .w(px(382.))
            .max_w_full()
            .gap_3()
            .bg(rgb(p.paper))
            .border_1()
            .border_color(rgb(p.line))
            .rounded_xl()
            .shadow_sm()
            .p_5()
            .child(
                row().gap_2().child(icon("lock", 20., p.accent)).child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child("验证远端设备"),
                ),
            )
            .child(caption(format!("请输入 {} 的远控密码。", self.viewer_name()), p).w_full())
            .child(self.fields[4].clone())
            .when_some(hint, |d, t| {
                d.child(caption(t, p).text_color(rgb(p.warning)))
            })
            .child(
                row()
                    .justify_end()
                    .gap_3()
                    .mt_1()
                    .child(button("取消", false, |s, _, c| s.leave_viewer(c), c))
                    .child(button("连接", true, |s, w, c| s.verify_remote(w, c), c).min_w(px(92.))),
            )
    }
}
