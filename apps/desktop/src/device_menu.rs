//! Device removal is scoped to a single directory login, even if the ID is reused.
use super::*;
use workspace::{device_symbol, os_name};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Removal {
    pub(super) id: String,
    pub(super) name: String,
    os: String,
    pub(super) tag: String,
}

impl Desk {
    pub(super) fn removal_for(&self, id: &str) -> Option<Removal> {
        if self.auth.is_null()
            || self.directory_stale
            || self.pending_login.is_some()
            || !matches!(self.page, Page::Home | Page::Overview)
            || self.id.id == id
            || id.is_empty()
            || self.auth["device"] != self.id.device
        {
            return None;
        }
        let peer = self.peers.iter().find(|peer| peer.id == id)?;
        let tag = self.auth["device_removals"].get(id)?.as_str()?;
        if tag.len() != 64
            || !tag
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        Some(Removal {
            id: id.to_owned(),
            name: display_name(peer).to_owned(),
            os: peer.os.clone(),
            tag: tag.to_owned(),
        })
    }

    pub(super) fn ask_remove(&mut self, id: &str, w: &mut Window) {
        if self.removal.is_some() {
            return;
        }
        self.removal = self.removal_for(id);
        if self.removal.is_none() {
            self.notice = "请刷新设备后再试".into();
        } else {
            w.focus(&self.focus);
        }
    }

    pub(super) fn confirmed_removal(&self) -> Option<Removal> {
        let shown = self.removal.as_ref()?;
        self.removal_for(&shown.id).filter(|now| now == shown)
    }

    pub(super) fn removed(&mut self, item: &Removal, c: &mut Context<Self>) {
        self.removal = None;
        self.notice = format!("已从账号移除「{}」", item.name);
        if self.last == item.id {
            self.last.clear();
            if !self.temporary_session && clear_selection(&self.root).is_err() {
                self.notice.push_str("，但未能清除上次选择");
            }
            self.page = Page::Overview;
        }
        if self.field(3, c).trim() == item.id {
            self.fields[3].update(c, |f, cx| {
                f.reset();
                cx.notify()
            });
        }
        if self.copied_id.as_ref() == Some(&item.id) {
            self.copied_id = None;
        }
        if self.target == item.id {
            self.target.clear();
            self.directory_target = false;
        }
    }

    pub(super) fn removal_dialog(&self, shown: &Removal, p: Palette, c: &Context<Self>) -> Div {
        let actions = row().justify_end().gap_3().mt_1();
        let actions = if self.busy {
            actions.child(muted_button("正在同步…", p))
        } else {
            actions
                .child(
                    button(
                        "取消",
                        false,
                        |s, w, _| {
                            s.removal = None;
                            w.focus(&s.focus);
                        },
                        c,
                    )
                    .min_w(px(86.)),
                )
                .child(
                    button("确认删除", true, |s, _, c| s.account("remove", c), c)
                        .bg(rgb(0xc93440))
                        .min_w(px(108.)),
                )
        };
        let card = column()
            .w(px(420.))
            .max_w_full()
            .p(px(26.))
            .gap_4()
            .rounded(px(18.))
            .bg(rgb(p.paper))
            .border_1()
            .border_color(rgb(p.line))
            .shadow_xl()
            .child(
                row()
                    .gap_3()
                    .child(
                        row()
                            .size(px(36.))
                            .justify_center()
                            .rounded_full()
                            .bg(rgba(0xe4495216))
                            .child(icon("trash", 19., p.danger())),
                    )
                    .child(heading("从账号删除设备？").text_size(px(20.))),
            )
            .child(
                row()
                    .p_3()
                    .gap_3()
                    .bg(rgb(p.side))
                    .rounded_lg()
                    .child(icon(device_symbol(&shown.os), 22., p.accent))
                    .child(
                        column()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(shown.name.clone()),
                            )
                            .child(
                                caption(format!("{}   ·   ID {}", os_name(&shown.os), shown.id), p)
                                    .truncate(),
                            ),
                    ),
            )
            .child(
                div().line_height(px(23.)).child(
                    "这台设备将在下次同步时退出账号，重新登录后才能回来。设备上的文件会保留。",
                ),
            )
            .child(actions);
        row()
            .absolute()
            .inset_0()
            .occlude()
            .justify_center()
            .bg(rgba(0x07122465))
            .px_4()
            .child(card)
    }
}

#[derive(Clone)]
pub(super) struct Popup {
    id: String,
    page: Page,
    anchor: Point<Pixels>,
    shown: Option<Removal>,
}

impl Desk {
    pub(super) fn more_devices(&self, peer: &Peer, p: Palette, c: &Context<Self>) -> Stateful<Div> {
        let id = peer.id.clone();
        let selected = self.device_popup.as_ref().is_some_and(|m| m.id == id);
        let origin = std::rc::Rc::new(std::cell::Cell::new(None::<Point<Pixels>>));
        let pos = origin.clone();
        row()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(b) = bounds.first() {
                    pos.set(Some(b.center()));
                }
            })
            .id(SharedString::from(format!("more-{id}")))
            .size(px(32.))
            .flex_none()
            .justify_center()
            .rounded_lg()
            .cursor_pointer()
            .when(selected, |d| d.bg(rgb(p.side)))
            .hover(|d| d.bg(rgba(0x7086a51c)))
            .child(icon("more-vertical", 19., p.ink))
            .on_click(c.listener(move |s, e: &ClickEvent, w, c| {
                if s.id.id == id || s.auth.is_null() {
                    return;
                }
                s.device_popup = Some(Popup {
                    id: id.clone(),
                    page: s.page,
                    anchor: origin.get().unwrap_or_else(|| e.position()),
                    shown: s.removal_for(&id),
                });
                w.focus(&s.focus);
                c.stop_propagation();
                c.notify();
            }))
    }

    pub(super) fn check_device_actions(&mut self) {
        if self.device_popup.as_ref().is_some_and(|m| {
            self.page != m.page
                || self.auth.is_null()
                || self.files.open
                || (self.page == Page::Home && self.last != m.id)
                || !self.peers.iter().any(|p| p.id == m.id)
                || m.shown != self.removal_for(&m.id)
        }) {
            self.device_popup = None;
        }
        if self
            .rename
            .as_ref()
            .is_some_and(|m| self.removal_for(&m.id).as_ref() != Some(m))
        {
            self.rename = None;
            if !self.auth.is_null() && !self.directory_stale {
                self.notice = "设备状态已变化，请重新选择设备".into();
            }
        }
    }

    fn menu_item(
        &self,
        label: &'static str,
        symbol: &'static str,
        enabled: bool,
        p: Palette,
        c: &Context<Self>,
    ) -> Stateful<Div> {
        let color = if enabled { p.ink } else { p.muted };
        row()
            .id(label)
            .w_full()
            .h(px(36.))
            .px_3()
            .gap(px(12.))
            .rounded_md()
            .text_size(px(14.))
            .text_color(rgb(color))
            .child(icon(symbol, 17., color))
            .child(label)
            .when(!enabled, |d| d.opacity(0.55))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(move |d| d.bg(rgb(p.side)))
                    .on_click(c.listener(move |s, _, w, c| {
                        c.stop_propagation();
                        let Some(m) = s.device_popup.take() else {
                            return;
                        };
                        w.focus(&s.focus);
                        c.notify();
                        if label == "刷新" {
                            if !s.busy {
                                s.account("sync", c);
                            }
                            return;
                        }
                        let Some(shown) = m
                            .shown
                            .filter(|shown| s.removal_for(&m.id).as_ref() == Some(shown))
                        else {
                            s.notice = "设备状态已变化，请刷新后再试".into();
                            return;
                        };
                        if label == "重命名" {
                            if s.auth["rename_version"] != 1 {
                                return;
                            }
                            s.fields[6].update(c, |f, c| {
                                f.select_name(&shown.name);
                                c.notify()
                            });
                            s.rename_error = false;
                            s.rename = Some(shown);
                            w.focus(&s.fields[6].read(c).focus_handle(c));
                        } else if label == "删除设备" {
                            s.ask_remove(&shown.id, w);
                        }
                    }))
            })
    }

    pub(super) fn popup_layer(&self, base: Div, p: Palette, w: &Window, c: &Context<Self>) -> Div {
        let Some(m) = self.device_popup.as_ref() else {
            return base;
        };
        let can_manage = m.shown.is_some();
        let menu = column()
            .w(px(166.))
            .p(px(5.))
            .gap(px(1.))
            .occlude()
            .bg(rgb(p.paper))
            .rounded(px(10.))
            .shadow_lg()
            .border_1()
            .border_color(rgb(p.line))
            .child(self.menu_item("刷新", "refresh", !self.busy, p, c))
            .child(self.menu_item(
                "重命名",
                "rename",
                can_manage && self.auth["rename_version"] == 1,
                p,
                c,
            ))
            .child(self.menu_item("删除设备", "trash", can_manage, p, c));
        let above = m.anchor.y + px(150.) > w.viewport_size().height;
        let x = if m.page == Page::Overview {
            m.anchor.x - px(149.)
        } else {
            m.anchor.x - px(17.)
        };
        let y = m.anchor.y + px(if above { -140. } else { 18. });
        base.relative()
            .on_key_down(c.listener(|s, e: &KeyDownEvent, w, c| {
                if e.keystroke.key == "escape" {
                    s.device_popup = None;
                    w.focus(&s.focus);
                    c.notify();
                }
                c.stop_propagation();
            }))
            .child(div().absolute().inset_0().occlude().on_mouse_down(
                MouseButton::Left,
                c.listener(|s, _, _, c| {
                    s.device_popup = None;
                    c.stop_propagation();
                    c.notify();
                }),
            ))
            .child(
                anchored()
                    .position(point(x, y))
                    .snap_to_window_with_margin(px(10.))
                    .child(menu),
            )
    }

    pub(super) fn rename_dialog(&self, item: &Removal, p: Palette, c: &Context<Self>) -> Div {
        let mut buttons = row().justify_end().gap_2();
        if self.busy {
            buttons = buttons.child(muted_button("正在同步…", p));
        } else {
            buttons = buttons
                .child(button(
                    "取消",
                    false,
                    |s, w, _| {
                        s.rename = None;
                        w.focus(&s.focus)
                    },
                    c,
                ))
                .child(button("保存", true, |s, _, c| s.account("rename", c), c));
        }
        let card = column()
            .w(px(392.))
            .max_w_full()
            .p_5()
            .gap_3()
            .rounded_xl()
            .bg(rgb(p.paper))
            .border_1()
            .border_color(rgb(p.line))
            .shadow_xl()
            .child(heading("重命名设备").text_size(px(19.)))
            .child(caption(
                format!("{}   ·   ID {}", os_name(&item.os), item.id),
                p,
            ))
            .child(self.fields[6].clone())
            .child(caption(
                "名称会同步到同账号的设备。最多 32 个字符，留空恢复原名。",
                p,
            ))
            .when(self.rename_error, |d| {
                d.child(caption("名称过长或含有不支持的字符", p).text_color(rgb(p.danger())))
            })
            .child(buttons);
        row()
            .absolute()
            .inset_0()
            .occlude()
            .justify_center()
            .bg(rgba(0x07122455))
            .px_4()
            .child(card)
    }
}
