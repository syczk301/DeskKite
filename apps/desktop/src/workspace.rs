//! Desktop shell, device selection and one-off assistance.
use super::*;

pub(super) fn row() -> Div {
    div().flex().items_center()
}
pub(super) fn column() -> Div {
    div().flex().flex_col()
}
pub(super) fn line(p: Palette) -> Div {
    div().w_full().flex_none().h(px(1.)).bg(rgb(p.line))
}
pub(super) fn caption(t: impl Into<String>, p: Palette) -> Div {
    div()
        .text_color(rgb(p.muted))
        .text_size(px(13.))
        .line_height(px(20.))
        .child(t.into())
}
pub(super) fn heading(t: impl Into<String>) -> Div {
    div()
        .text_size(px(23.))
        .line_height(px(32.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(t.into())
}
pub(super) fn dot(color: u32) -> Div {
    div().flex_none().size(px(7.)).rounded_full().bg(rgb(color))
}
pub(super) fn action_link(
    label: &str,
    p: Palette,
    cb: impl Fn(&mut Desk, &mut Window, &mut Context<Desk>) + 'static,
    c: &Context<Desk>,
) -> Stateful<Div> {
    button(label, false, cb, c)
        .h(px(30.))
        .px_2()
        .bg(rgba(0))
        .text_size(px(13.))
        .text_color(rgb(p.accent))
}
pub(super) fn muted_button(label: &str, p: Palette) -> Stateful<Div> {
    row()
        .id(SharedString::from(label.to_owned()))
        .justify_center()
        .h(px(36.))
        .px_4()
        .rounded_lg()
        .bg(rgba(0x8090a016))
        .text_size(px(14.))
        .text_color(rgb(p.muted))
        .opacity(0.76)
        .child(label.to_string())
}
pub(super) fn os_name(os: &str) -> &str {
    match os {
        "macos" | "Mac OS" => "macOS",
        "windows" => "Windows",
        "android" => "Android",
        "ios" => "iOS",
        "linux" => "Linux",
        "" => "其他系统",
        other => other,
    }
}
pub(super) fn device_symbol(os: &str) -> &'static str {
    match os {
        "windows" | "Windows" => "windows",
        "android" | "ios" => "mobile",
        "macos" | "Mac OS" => "monitor",
        _ => "laptop",
    }
}
pub(super) fn display_name(peer: &Peer) -> &str {
    let name = peer.name.trim();
    let name = name.strip_suffix(" · Preview").unwrap_or(name).trim();
    if name.is_empty() { &peer.id } else { name }
}
fn initials(user: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    user.trim().graphemes(true).next().unwrap_or("D").to_uppercase()
}

impl Palette {
    pub(super) fn dark(self) -> bool {
        self.paper < 0x808080
    }
    pub(super) fn good(self) -> u32 {
        if self.dark() { 0x63dcab } else { 0x088360 }
    }
    pub(super) fn clear_blue(self) -> u32 {
        if self.dark() { 0x233a5b } else { 0xe7f0ff }
    }
    pub(super) fn danger(self) -> u32 {
        if self.dark() { 0xff9898 } else { 0xc7323a }
    }
    pub(super) fn dim(self) -> u32 {
        if self.dark() { 0x899bb4 } else { 0x71819b }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Availability {
    Stale,
    Offline,
    Waiting,
    Watch,
    Ready,
}
impl Availability {
    fn of(peer: &Peer, stale: bool) -> Self {
        if stale {
            Self::Stale
        } else if !peer.online {
            Self::Offline
        } else if unavailable(peer).is_some() {
            Self::Waiting
        } else if view_only(peer) {
            Self::Watch
        } else {
            Self::Ready
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Stale => "待刷新",
            Self::Offline => "离线",
            Self::Waiting => "在线 · 暂不可被控",
            Self::Watch => "在线 · 仅可观看",
            Self::Ready => "在线",
        }
    }
    fn color(self, p: Palette) -> u32 {
        match self {
            Self::Stale | Self::Waiting => p.warning,
            Self::Offline => p.muted,
            Self::Watch => p.accent,
            Self::Ready => p.good(),
        }
    }
    fn description(self, peer: &Peer) -> &'static str {
        match self {
            Self::Stale => "同步失败，请刷新设备后再连接。",
            Self::Offline => "请确认对方已开机、联网并登录 DeskKite。",
            Self::Waiting if peer.os == "android" => "请先在手机上开启屏幕共享。",
            Self::Waiting if peer.os == "macos" => "请在对方 Mac 登录并授予屏幕录制权限，再刷新设备。",
            Self::Waiting => "请确认对方已登录新版 DeskKite，等待同步后刷新设备。",
            Self::Watch => "可以查看画面，不能操作对方的键盘和鼠标。",
            Self::Ready => "",
        }
    }
}
fn nav_item(
    label: &str,
    selected: bool,
    p: Palette,
    cb: impl Fn(&mut Desk, &mut Window, &mut Context<Desk>) + 'static,
    c: &Context<Desk>,
) -> Stateful<Div> {
    button(label, false, cb, c)
        .h(px(39.))
        .flex_none()
        .px_3()
        .justify_start()
        .gap_2()
        .bg(if selected { rgb(p.clear_blue()) } else { rgba(0) })
        .text_color(rgb(if selected { p.accent } else { p.ink }))
        .when(selected, |b| b.font_weight(FontWeight::SEMIBOLD))
}
impl Desk {
    pub(super) fn copy_id(&self, id: &str, p: Palette, c: &Context<Self>) -> Stateful<Div> {
        let value = id.to_owned();
        let done = self.copied_id.as_deref() == Some(id);
        action_link(
            if done { "已复制" } else { "复制 ID" },
            p,
            move |s, _, c| {
                c.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                s.copied_id = Some(value.clone());
                s.copy_revision = s.copy_revision.wrapping_add(1);
                let revision = s.copy_revision;
                c.spawn(async move |weak, c| {
                    Timer::after(Duration::from_millis(1700)).await;
                    let _ = weak.update(c, |s, c| {
                        if s.copy_revision == revision {
                            s.copied_id = None;
                            c.notify();
                        }
                    });
                })
                .detach();
            },
            c,
        )
        .px_2()
        .h(px(27.))
        .text_size(px(12.))
    }

    pub(super) fn open_assist(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.page = Page::Assist;
        self.notice.clear();
        if self.auth.is_null() {
            self.clear_sign_in_secrets(c);
        }
        w.focus(&self.fields[3].read(c).focus_handle(c));
    }
    pub(super) fn go_to_sign_in(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.page = Page::Account;
        self.sign_out_prompt = false;
        self.notice.clear();
        self.register = false;
        if self.auth.is_null() && !self.busy && self.pending_login.is_none() {
            w.focus(&self.fields[0].read(c).focus_handle(c));
        }
    }
    pub(super) fn refresh_action(&self, p: Palette, c: &Context<Self>) -> Stateful<Div> {
        if self.busy {
            muted_button("正在同步…", p).h(px(32.)).px_3().text_size(px(13.))
        } else {
            button("刷新设备", false, |s, _, c| s.account("sync", c), c)
                .h(px(32.))
                .px_3()
                .text_size(px(13.))
        }
    }
    pub(super) fn status_note(&self, p: Palette) -> Div {
        let removed = self.notice.starts_with("已从账号移除") && !self.notice.ends_with("未能清除上次选择");
        let tint = if removed { p.good() } else { p.warning };
        row()
            .flex_none()
            .gap_2()
            .rounded_lg()
            .bg(rgba(if removed { 0x17b58515 } else { 0xe58e1912 }))
            .px_3()
            .py_2()
            .child(icon(if removed { "check" } else { "info" }, 16., tint))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(rgb(tint))
                    .child(self.notice.clone()),
            )
    }

    fn navigation(&self, p: Palette, compact: bool, c: &Context<Self>) -> Div {
        let signed = !self.auth.is_null();
        let settings = matches!(self.page, Page::Settings | Page::Keyboard);
        let user = self.auth["user"]
            .as_str()
            .unwrap_or(if self.pending_login.is_some() {
                "恢复登录"
            } else {
                "登录账号"
            });
        let mut nav = column()
            .h_full()
            .w(px(if compact { 198. } else { 218. }))
            .flex_none()
            .bg(rgb(p.side))
            .border_r_1()
            .border_color(rgb(p.line))
            .px_3()
            .pb_3()
            .gap_1()
            .child(
                row()
                    .h(px(if compact { 64. } else { 78. }))
                    .flex_none()
                    .px_2()
                    .gap_2()
                    .child(img(self.logo.clone()).size(px(34.)))
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_weight(FontWeight::BOLD)
                            .child("DeskKite"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.accent))
                            .child("2"),
                    ),
            );
        if signed {
            let dup = duplicate_names(&self.peers);
            let mut seen = std::collections::HashSet::new();
            let collisions = self
                .peers
                .iter()
                .map(display_name)
                .filter(|&name| !seen.insert(name))
                .collect::<std::collections::HashSet<_>>();
            let mut peers = column()
                .id("peers")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap(px(3.));
            for peer in &self.peers {
                let id = peer.id.clone();
                let active = self.page == Page::Home && id == self.last;
                let status = Availability::of(peer, self.directory_stale);
                let name = display_name(peer);
                let disambiguate = dup.contains(peer.name.trim()) || collisions.contains(name);
                let mark = if active { p.accent } else { p.muted };
                peers = peers.child(
                    row()
                        .id(SharedString::from(format!("peer-{id}")))
                        .flex_none()
                        .gap(px(10.))
                        .rounded_lg()
                        .px_3()
                        .h(px(if disambiguate { 53. } else { 42. }))
                        .cursor_pointer()
                        .when(active, |d| d.bg(rgb(p.clear_blue())))
                        .hover(move |d| {
                            d.bg(if active {
                                rgb(p.clear_blue())
                            } else {
                                rgba(0x5387d712)
                            })
                        })
                        .child(icon(device_symbol(&peer.os), 17., mark))
                        .child(
                            column()
                                .min_w_0()
                                .flex_1()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_color(rgb(if active { p.accent } else { p.ink }))
                                        .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                                        .child(name.to_owned()),
                                )
                                .when(disambiguate, |d| {
                                    d.child(
                                        caption(format!("ID {}", peer.id), p)
                                            .text_size(px(11.))
                                            .truncate(),
                                    )
                                }),
                        )
                        .child(dot(status.color(p)))
                        .on_click(c.listener(move |s, _, _, c| s.show_peer(&id, c))),
                );
            }
            nav = nav
                .child(caption("我的设备", p).px_3().mb_1().text_size(px(12.)))
                .child(
                    nav_item(
                        "设备总览",
                        self.page == Page::Overview || self.page == Page::Home && self.peers.is_empty(),
                        p,
                        |s, _, _| {
                            s.page = Page::Overview;
                            s.notice.clear();
                        },
                        c,
                    )
                    .child(div().flex_1())
                    .child(caption((self.peers.len() + 1).to_string(), p).text_size(px(12.))),
                )
                .child(peers);
        } else {
            nav = nav.child(div().flex_1());
        }
        nav = nav.child(nav_item(
            "远程协助",
            self.page == Page::Assist,
            p,
            |s, w, c| s.open_assist(w, c),
            c,
        ));
        let (status, tint) = self.access_summary(p);
        nav.child(nav_item("设置", settings, p, |s, _, _| s.open_settings(), c))
            .child(line(p).my_1())
            .child(
                row()
                    .id("account-nav")
                    .px_2()
                    .h(px(46.))
                    .flex_none()
                    .gap_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .when(self.page == Page::Account, |d| d.bg(rgb(p.clear_blue())))
                    .hover(|d| d.bg(rgba(0x5085d71a)))
                    .child(
                        row()
                            .justify_center()
                            .size(px(30.))
                            .bg(rgb(p.clear_blue()))
                            .rounded_full()
                            .flex_none()
                            .text_color(rgb(p.accent))
                            .when(signed, |d| {
                                d.font_weight(FontWeight::SEMIBOLD).child(initials(user))
                            })
                            .when(!signed, |d| d.child(icon("user", 17., p.accent))),
                    )
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(px(1.))
                            .child(div().truncate().child(user.to_owned()))
                            .when(signed, |d| {
                                d.child(
                                    row().gap(px(5.)).child(dot(tint).size(px(6.))).child(
                                        caption(status, p)
                                            .text_size(px(11.))
                                            .line_height(px(16.))
                                            .truncate(),
                                    ),
                                )
                            }),
                    )
                    .child(icon("right", 15., p.muted))
                    .on_click(c.listener(|s, _, w, c| {
                        s.go_to_sign_in(w, c);
                        c.notify();
                    })),
            )
    }

    fn device_overview(&self, p: Palette, c: &Context<Self>) -> Div {
        let mut page = column().gap_4().child(
            row()
                .justify_between()
                .child(heading("设备总览"))
                .child(self.refresh_action(p, c)),
        );
        if self.directory_stale {
            page = page.child(caption("同步失败，以下为上次同步的设备。", p).text_color(rgb(p.warning)));
        }
        let device = |symbol, name: String, detail: String| {
            row()
                .gap_3()
                .min_w_0()
                .flex_1()
                .child(
                    row()
                        .size(px(42.))
                        .flex_none()
                        .rounded_lg()
                        .bg(rgb(p.side))
                        .justify_center()
                        .child(icon(symbol, 21., p.accent)),
                )
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(name))
                        .child(caption(detail, p).truncate().text_size(px(12.))),
                )
        };
        let (local, _) = self.access_summary(p);
        page = page.child(
            row()
                .gap_2()
                .py_3()
                .px_3()
                .border_1()
                .border_color(rgb(p.line))
                .rounded_xl()
                .child(device(
                    "laptop",
                    format!("{}  ·  本机", self.local_name),
                    format!("{}   ·   ID {}", os_name(std::env::consts::OS), self.id.id),
                ))
                .child(caption(local, p).max_w(px(152.)))
                .child(action_link("连接与权限", p, |s, _, _| s.open_settings(), c)),
        );
        if self.peers.is_empty() {
            page = page.child(self.no_devices(p, c));
        } else {
            let mut list = column().id("overview-devices").gap_1();
            for peer in &self.peers {
                let id = peer.id.clone();
                let status = Availability::of(peer, self.directory_stale);
                list = list.child(
                    row()
                        .id(SharedString::from(format!("device-row-{id}")))
                        .gap_1()
                        .child(
                            row()
                                .flex_1()
                                .min_w_0()
                                .id(SharedString::from(format!("overview-{id}")))
                                .gap_3()
                                .px_3()
                                .py_3()
                                .rounded_lg()
                                .cursor_pointer()
                                .hover(|d| d.bg(rgba(0x5085d711)))
                                .child(device(
                                    device_symbol(&peer.os),
                                    display_name(peer).to_owned(),
                                    format!("{}   ·   ID {}", os_name(&peer.os), id),
                                ))
                                .child(dot(status.color(p)))
                                .child(caption(
                                    if self.directory_stale {
                                        online_label(peer.online, true)
                                    } else {
                                        status.label()
                                    },
                                    p,
                                ))
                                .child(icon("right", 16., p.muted))
                                .on_click(c.listener(move |s, _, _, c| s.show_peer(&id, c))),
                        )
                        .child(self.more_devices(peer, p, c)),
                );
            }
            page = page.child(list);
        }
        page
    }
    fn no_devices(&self, p: Palette, c: &Context<Self>) -> Div {
        column()
            .items_center()
            .justify_center()
            .gap_3()
            .py_6()
            .child(icon("devices", 50., p.accent))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(18.))
                    .child("还没有其他设备"),
            )
            .child(caption("在另一台设备登录同一账号，就能在这里看到它。", p))
            .child(button("输入设备 ID", true, |s, w, c| s.open_assist(w, c), c).mt_2())
    }
    fn home(&self, peer: &Peer, p: Palette, width: f32, height: f32, c: &Context<Self>) -> Div {
        let status = Availability::of(peer, self.directory_stale);
        let blocked = resolve_target(Page::Home, "", &peer.id, &self.id.id, &self.peers).err();
        let enabled = blocked.is_none() && !self.directory_stale;
        let watch = view_only(peer);
        let details = if status == Availability::Ready {
            blocked.unwrap_or("")
        } else {
            status.description(peer)
        };
        let available = height
            - if details.is_empty() { 209. } else { 241. }
            - if self.notice.is_empty() { 0. } else { 55. };
        #[cfg(target_os = "macos")]
        let available = available
            - if self.permissions.is_some_and(|(a, b)| !a || !b) {
                42.
            } else {
                0.
            };
        let monitor = (available * 16. / 9.).clamp(268., 860.).min(width - 22.);
        let ph = (monitor * 9. / 16.).round();
        let selected_id = peer.id.clone();
        let picture = self
            .covers
            .iter()
            .find(|(id, _)| *id == peer.id)
            .map(|(_, pic)| pic)
            .unwrap_or(&self.cover);
        let cover = column()
            .id("cover")
            .w(px(monitor))
            .h(px(ph))
            .flex_none()
            .rounded(px(14.))
            .shadow_md()
            .bg(rgb(0x1a2435))
            .relative()
            .child(
                div().size_full().overflow_hidden().rounded(px(14.)).child(
                    img(picture.clone())
                        .rounded(px(14.))
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .when(status == Availability::Offline, |i| i.opacity(0.55)),
                ),
            )
            .when(enabled, move |d| {
                d.cursor_pointer()
                    .hover(|h| h.shadow_lg())
                    .on_click(c.listener(move |s, _, w, c| {
                        if s.last == selected_id {
                            s.connect(watch, w, c);
                            c.notify();
                        }
                    }))
            });
        let platform = os_name(&peer.os).to_owned();
        let head = column()
            .gap(px(3.))
            .child(
                row()
                    .gap_2().min_w_0()
                    .child(
                        row()
                            .flex_none()
                            .gap(px(6.))
                            .px(px(9.))
                            .h(px(24.))
                            .rounded_full()
                            .bg(rgba(match status {
                                Availability::Ready => 0x14b68117,
                                Availability::Watch => 0x477ffe17,
                                Availability::Offline => 0x8090a017,
                                _ => 0xe58e1914,
                            }))
                            .text_size(px(12.))
                            .text_color(rgb(status.color(p)))
                            .child(dot(status.color(p)).size(px(6.)))
                            .child(status.label()),
                    )
                    .child(heading(display_name(peer)).min_w_0().truncate())
                    .child(self.more_devices(peer, p, c)),
            )
            .child(
                row()
                    .gap_2()
                    .child(icon(device_symbol(&peer.os), 14., p.muted))
                    .child(caption(platform, p).max_w(px(100.)).truncate())
                    .child(caption("·", p))
                    .child(caption(format!("ID  {}", peer.id), p).min_w_0().truncate())
                    .child(self.copy_id(&peer.id, p, c)),
            );
        let mut actions = row()
            .justify_center()
            .flex_wrap()
            .gap_3()
            .when(!watch, |d| {
                d.child(
                    connect_button(false, enabled, c)
                        .h(px(46.))
                        .min_w(px(174.))
                        .text_size(px(15.))
                        .rounded(px(11.)),
                )
            })
            .child(
                connect_button(true, enabled, c)
                    .h(px(46.))
                    .rounded(px(11.))
                    .min_w(px(140.))
                    .when(watch && enabled, |b| b.bg(rgb(BLUE)).text_color(white())),
            );
        if !self.directory_stale && accepts_files(peer) {
            actions =
                actions.child(button("发送文件", false, |s, _, c| s.connect_android_inbox(c), c).h(px(42.)));
        }
        if !self.directory_stale && terminal_panel::supported(peer) {
            let id = peer.id.clone();
            actions = actions
                .child(button("远程终端", false, move |s, _, c| s.connect_terminal(&id, c), c).h(px(42.)));
        }
        column().flex_grow().child(head).child(
            column()
                .flex_grow()
                .py_4()
                .justify_center()
                .items_center()
                .child(cover)
                .when(!details.is_empty(), |d| {
                    d.child(caption(details, p).mt_3().text_center())
                })
                .child(actions.mt(px(if height < 580. { 18. } else { 24. }))),
        )
    }

    fn assistance(&self, p: Palette, c: &Context<Self>) -> Div {
        let manual = self.field(3, c);
        let typed = manual.trim();
        let peer = self.peers.iter().find(|peer| peer.id == typed);
        let watch = peer.is_some_and(view_only);
        let blocked = if self.auth.is_null() && self.busy {
            Some("正在核对登录状态，请稍后再试")
        } else if peer.is_some() && self.directory_stale {
            Some("请先刷新设备，确认对方当前可接收连接")
        } else {
            resolve_target(Page::Assist, typed, &self.last, &self.id.id, &self.peers).err()
        };
        let hint = if typed.is_empty() {
            "设备 ID 为 4 至 32 位，支持直接粘贴。"
        } else if let Some(msg) = blocked {
            msg
        } else if watch {
            "对方仅允许观看。"
        } else {
            "临时连接不会更改你在首页选择的设备。"
        };
        column()
            .gap_4()
            .child(heading("远程协助"))
            .child(
                column()
                    .w_full()
                    .max_w(px(560.))
                    .border_1()
                    .rounded_xl()
                    .border_color(rgb(p.line))
                    .gap_3()
                    .p_5()
                    .child(
                        row().gap_2().child(icon("swap", 19., p.accent)).child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("连接其他设备"),
                        ),
                    )
                    .child(caption("先征得对方同意，再输入对方提供的设备 ID。", p))
                    .child(self.fields[3].clone())
                    .child(
                        caption(hint, p).when(!typed.is_empty() && blocked.is_some(), |d| {
                            d.text_color(rgb(p.warning))
                        }),
                    )
                    .child(
                        row()
                            .gap_3()
                            .when(!watch, |r| r.child(connect_button(false, blocked.is_none(), c)))
                            .child(connect_button(true, blocked.is_none(), c))
                            .when(peer.is_some() && self.directory_stale, |r| {
                                r.child(self.refresh_action(p, c))
                            }),
                    ),
            )
            .child(caption(
                "观看模式只接收画面。如需验证，请在连接后输入远端密码。",
                p,
            ))
            .child(line(p).mt_2().max_w(px(560.)))
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .max_w(px(560.))
                    .child(icon("monitor", 18., p.muted))
                    .child(div().child("本机 ID"))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.id.id.clone()))
                    .child(self.copy_id(&self.id.id, p, c))
                    .child(div().flex_1())
                    .child(action_link("连接与权限", p, |s, _, _| s.open_settings(), c)),
            )
    }

    pub(super) fn workspace(&mut self, w: &mut Window, c: &mut Context<Self>, p: Palette) -> Div {
        let viewport = w.viewport_size();
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        let compact = width < 874. || height < 570.;
        let pad = if compact { 22. } else { 34. };
        let root = div()
            .size_full()
            .flex()
            .bg(rgb(p.paper))
            .text_color(rgb(p.ink))
            .text_size(px(14.))
            .track_focus(&self.focus);
        if self.auth.is_null()
            && !self.host
            && self.incoming.is_empty()
            && matches!(self.page, Page::Home | Page::Overview | Page::Account)
        {
            return root.child(self.sign_in_page(w, c, p, width, height));
        }
        let selected = dk_core::select(&self.peers, &self.last);
        if let Some(current) = &selected {
            self.last = current.id.clone();
        }
        let nav = self.navigation(p, compact, c);
        let mut area = column()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(pad))
            .pt(px(if compact { 20. } else { 30. }))
            .pb_4()
            .gap_3();
        if self.host && (!self.incoming.is_empty() || self.files.ready_host().is_some()) {
            area = area.child(self.inbound(p,c));
        }
        if self.files.open && self.files.ready_host().is_some() {
            area = area.child(
                div()
                    .id("received-files")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(self.files_panel(c, false, p)),
            );
            return root.child(nav).child(area);
        }
        if !self.notice.is_empty() {
            area = area.child(self.status_note(p));
        }
        #[cfg(target_os = "macos")]
        if !self.auth.is_null()
            && !matches!(self.page, Page::Settings | Page::Keyboard)
            && self.permissions.is_some_and(|(screen, input)| !screen || !input)
        {
            let text = if !self.permissions.unwrap_or_default().0 {
                "缺少屏幕录制权限，其他设备暂时看不到本机。"
            } else {
                "其他设备只能观看本机，键鼠控制需要辅助功能权限。"
            };
            area = area.child(
                row()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .rounded_lg()
                    .bg(rgba(0xe58e1912))
                    .flex_none()
                    .child(icon("shield", 17., p.warning))
                    .child(caption(text, p).flex_1().text_color(rgb(p.warning)))
                    .child(action_link("查看权限", p, |s, _, _| s.open_settings(), c)),
            );
        }
        if matches!(self.page, Page::Settings | Page::Keyboard) {
            area = area.child(self.preferences_view(p, c, compact));
        } else {
            let (key, page) = match self.page {
                Page::Home if selected.is_some() => (
                    "device",
                    self.home(
                        selected.as_ref().unwrap(),
                        p,
                        width - if compact { 242. } else { 286. },
                        height,
                        c,
                    ),
                ),
                Page::Home | Page::Overview => ("overview", self.device_overview(p, c)),
                Page::Assist => ("assist", self.assistance(p, c)),
                Page::Account => ("my-account", self.account_view(p, c)),
                _ => unreachable!(),
            };
            area = area.child(
                column()
                    .id(key)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(page.flex_none().min_h_full().w_full()),
            );
        }
        root.when(self.page == Page::Assist, |d| {
            d.on_key_down(c.listener(|s, e: &KeyDownEvent, w, c| {
                let field = s.fields[3].read(c);
                if e.is_held
                    || e.keystroke.modifiers != Modifiers::default()
                    || !matches!(e.keystroke.key.as_str(), "enter" | "return")
                    || !field.focus_handle(c).is_focused(w)
                    || field.composing()
                {
                    return;
                }
                let watch = s
                    .peers
                    .iter()
                    .find(|peer| peer.id == field.content.trim())
                    .is_some_and(view_only);
                s.connect(watch, w, c);
                c.stop_propagation();
                c.notify();
            }))
        })
        .child(nav)
        .child(area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn status_requires_a_current_available_host() {
        let mut peer = Peer {
            id: "1000000123".into(),
            name: "工作室 · Preview".into(),
            os: "windows".into(),
            online: true,
            version: "2".into(),
            kind: "desktop".into(),
            caps: Vec::new(),
        };
        assert_eq!(display_name(&peer), "工作室");
        assert_eq!(Availability::of(&peer, false), Availability::Waiting);
        assert!(Availability::of(&peer, false).description(&peer).contains("登录"));
        peer.os = "android".into();
        assert!(
            Availability::of(&peer, false)
                .description(&peer)
                .contains("屏幕共享")
        );
        peer.caps = vec!["host".into(), "view_only".into()];
        assert_eq!(Availability::of(&peer, false), Availability::Watch);
        peer.caps.pop();
        assert_eq!(Availability::of(&peer, false), Availability::Ready);
        assert_eq!(Availability::of(&peer, true), Availability::Stale);
        peer.online = false;
        assert_eq!(Availability::of(&peer, false), Availability::Offline);
    }
    #[::core::prelude::v1::test]
    fn device_names_keep_real_names_and_ids() {
        let peers = overview_peers(
            &json!([
                {"name":"  ","id":"abc1","os":"windows","online":false},
                {"name":"Preview Lab · Preview","id":"abc2","os":"macos","online":true},
                {"name":"Lab · Preview 2","id":"abc3","os":"macos","online":true}
            ]),
            "local",
        );
        assert_eq!(
            peers.iter().map(display_name).collect::<Vec<_>>(),
            vec!["abc1", "Preview Lab", "Lab · Preview 2"]
        );
    }
}
