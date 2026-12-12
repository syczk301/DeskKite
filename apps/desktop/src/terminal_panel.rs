use super::*;
use dk_core::terminal::{Phase, Size, Terminal};

/// One panel is owned by one session. Only the transport adapter receives input.
pub(super) enum Action {
    Input(Vec<u8>),
    Resize(u16, u16),
    Close,
}
pub(super) struct Panel {
    pub model: Terminal,
    pub(super) field: Entity<TextInput>,
    output: Box<dyn FnMut(Action) -> bool>,
    error: Option<&'static str>,
    bridge: Option<Bridge>,
    stopped: bool,
}

impl Panel {
    pub fn new(model: Terminal, output: impl FnMut(Action) -> bool + 'static, c: &mut App) -> Self {
        Self {
            model,
            field: input::field("输入文字后发送，再按回车", true, c),
            output: Box::new(output),
            error: None,
            bridge: None,
            stopped: false,
        }
    }
    fn stop(&mut self) {
        if !self.stopped {
            self.stopped = true;
            (self.output)(Action::Close);
        }
    }
    fn key(&mut self, key: &str, c: &mut App) {
        let draft = self.field.read(c).content.clone();
        if key == "enter" && !draft.is_empty() {
            self.error = Some("请先发送或清空输入框");
            return;
        }
        let text = if key == "text" { draft.as_ref() } else { "" };
        let Some(data) = self.model.input(key, text) else {
            self.error = Some("请检查输入内容或回到最新输出");
            return;
        };
        if !(self.output)(Action::Input(data)) {
            self.model.interrupt();
            self.stop();
            self.reset_field(c);
            return;
        }
        self.error = None;
        if key == "text" {
            self.field.update(c, |f, c| {
                f.reset();
                c.notify()
            })
        }
    }
    fn scroll(&mut self, offset: usize) {
        if self.model.scroll_to(offset) {
            self.error = None
        }
    }
    fn reset_field(&mut self, c: &mut App) {
        if !self.field.read(c).content.is_empty() {
            self.field.update(c, |f, c| {
                f.reset();
                c.notify()
            });
        }
        self.error = None;
    }
    pub fn render(&mut self, w: &mut Window, c: &mut Context<Desk>) -> Div {
        self.model.expire(Instant::now());
        let phase = self.model.phase();
        let status = match phase {
            Phase::Waiting => "等待对方允许本次终端连接",
            Phase::Opening => "已获准，正在打开终端",
            Phase::Open => "已连接",
            Phase::Expired => "本次授权请求已超时",
            Phase::Denied => "对方未同意或已撤销授权",
            Phase::Closed => "终端已关闭",
            Phase::Error => "终端连接异常，已停止输入",
        };
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .p_4()
            .gap_3()
            .bg(rgb(0x191f2b))
            .text_color(rgb(0xe2e7ef))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("远程终端"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(rgb(0xa4b4ca))
                            .child(status),
                    )
                    .child(button(
                        "关闭终端",
                        false,
                        |s, w, c| {
                            if let Some(mut panel) = s.terminal.take() {
                                panel.reset_field(c);
                            }
                            w.focus(&s.focus);
                        },
                        c,
                    )),
            );
        if !self.model.active() && self.bridge.is_some() {
            self.stop();
        }
        if phase != Phase::Open {
            self.reset_field(c);
            return root;
        }
        let size = w.viewport_size();
        const CW: f32 = 8.5;
        const CH: f32 = 20.;
        let cols = ((f32::from(size.width) - 56.) / CW).floor().clamp(8., 240.) as u16;
        let rows = ((f32::from(size.height) - 220.) / CH)
            .floor()
            .clamp(2., 100.) as u16;
        if let Some(new_size) = Size::new(rows, cols) {
            if self.model.resize(new_size) && !(self.output)(Action::Resize(rows, cols)) {
                self.model.interrupt();
                self.stop();
                self.reset_field(c);
                c.notify();
                return root;
            }
        }
        let Some(frame) = self.model.screen() else {
            return root;
        };
        let mut display = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .rounded_lg()
            .bg(rgb(0x11151d))
            .font_family(if cfg!(windows) { "Consolas" } else { "Menlo" })
            .text_size(px(14.))
            .line_height(px(CH));
        for (y, line) in frame.rows.into_iter().enumerate() {
            for run in line {
                let style = run.style;
                display = display.child(
                    div()
                        .absolute()
                        .top(px(8. + y as f32 * CH))
                        .left(px(10. + run.col as f32 * CW))
                        .w(px(run.width as f32 * CW))
                        .h(px(CH))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_color(rgb(style.fg))
                        .bg(rgb(style.bg))
                        .when(style.bold, |d| d.font_weight(FontWeight::BOLD))
                        .when(style.italic, |d| d.italic())
                        .when(style.underline, |d| d.underline())
                        .child(run.text),
                );
            }
        }
        if let Some((y, x)) = frame.cursor {
            display = display.child(
                div()
                    .absolute()
                    .left(px(10. + x as f32 * CW))
                    .top(px(8. + y as f32 * CH))
                    .w(px(2.))
                    .h(px(CH))
                    .bg(rgb(0x7de0d5)),
            );
        }
        let offset = frame.offset;
        let mut keys = div().flex().flex_wrap().gap_1();
        let page = rows as usize;
        if frame.history > 0 {
            keys = keys.child(button(
                "上翻",
                false,
                move |s, _, _| {
                    if let Some(p) = s.terminal.as_mut() {
                        p.scroll(offset + page)
                    }
                },
                c,
            ));
        }
        if offset > 0 {
            keys = keys
                .child(button(
                    "下翻",
                    false,
                    move |s, _, _| {
                        if let Some(p) = s.terminal.as_mut() {
                            p.scroll(offset.saturating_sub(page))
                        }
                    },
                    c,
                ))
                .child(button(
                    "回到最新",
                    true,
                    |s, _, _| {
                        if let Some(p) = s.terminal.as_mut() {
                            p.scroll(0)
                        }
                    },
                    c,
                ));
            return root.child(display).child(keys);
        }
        for (label, key) in [
            ("Ctrl+C", "ctrl-c"),
            ("Tab", "tab"),
            ("Esc", "escape"),
            ("↑", "up"),
            ("↓", "down"),
            ("←", "left"),
            ("→", "right"),
            ("退格", "backspace"),
            ("Ctrl+D", "ctrl-d"),
            ("Ctrl+L", "ctrl-l"),
        ] {
            keys = keys.child(action(label, key, c));
        }
        root = root.child(display).child(keys);
        if let Some(error) = self.error {
            root = root.child(div().text_sm().text_color(rgb(0xffba92)).child(error))
        }
        root.child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(div().flex_1().min_w_0().child(self.field.clone()))
                .child(action("发送", "text", c))
                .child(action("回车", "enter", c)),
        )
    }
}

fn action(label: &str, key: &'static str, c: &Context<Desk>) -> Stateful<Div> {
    button(
        label,
        key == "enter",
        move |s, _, c| {
            if let Some(panel) = s.terminal.as_mut() {
                panel.key(key, c)
            }
        },
        c,
    )
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.model.close();
        self.stop();
    }
}

pub(super) fn supported(peer: &Peer) -> bool {
    peer.online
        && matches!(peer.os.as_str(), "macos" | "windows")
        && !view_only(peer)
        && ["host", "terminal"]
            .iter()
            .all(|cap| peer.caps.iter().any(|s| s == cap))
        && peer.id.len() == 10
        && peer.id.bytes().all(|b| b.is_ascii_digit())
}

fn pump(
    model: &mut Terminal,
    mut read: impl FnMut() -> Option<Vec<u8>>,
    mut open: impl FnMut(i32) -> bool,
) -> bool {
    let mut changed = model.expire(Instant::now());
    let peer = model.peer().to_owned();
    let mut bytes = 0;
    for _ in 0..32 {
        if !model.active() || bytes >= 128 * 1024 {
            break;
        }
        let Some(raw) = read() else { break };
        bytes += raw.len();
        changed = true;
        let Ok(event) = serde_json::from_slice::<Value>(&raw) else {
            model.interrupt();
            break;
        };
        if !model.transport(&peer, &event, Instant::now()) {
            model.interrupt();
            break;
        }
        if event["name"] == "terminal_grant" && !open(model.number()) {
            model.interrupt();
        }
    }
    changed
}

impl Desk {
    pub(super) fn connect_terminal(&mut self, expected: &str, c: &mut Context<Self>) {
        let Some(peer) = dk_core::select(&self.peers, &self.last) else {
            return;
        };
        if self.page != Page::Home
            || self.auth.is_null()
            || self.directory_stale
            || self.terminal.is_some()
            || peer.id != expected
            || peer.id == self.id.id
            || !supported(&peer)
        {
            self.notice = "设备不可用，请刷新后重新选择".into();
            return;
        }
        if !self.incoming.is_empty() || self.files.running() {
            self.notice = "请先结束接入本机的会话和文件传输".into();
            return;
        }
        let Some(b) = self.engine else {
            self.notice = "请检查远控引擎".into();
            return;
        };
        use ring::rand::{SecureRandom, SystemRandom};
        let mut bytes = [0u8; 4];
        if SystemRandom::new().fill(&mut bytes).is_err() {
            self.notice = "无法建立新的终端会话".into();
            return;
        }
        let number = (i32::from_ne_bytes(bytes) & i32::MAX).max(1);
        let Some(model) =
            Terminal::request(&peer.id, number, Size::new(24, 80).unwrap(), Instant::now())
        else {
            return;
        };
        if !b.send(json!({"op":"terminal_connect","text":peer.id,"terminal_id":number})) {
            self.notice = "无法请求终端连接，请刷新设备并检查双方版本".into();
            return;
        }
        let mut panel = Panel::new(
            model,
            move |action| {
                b.send(match action {
                    Action::Input(bytes) => {
                        let Ok(text) = String::from_utf8(bytes) else {
                            return false;
                        };
                        json!({"op":"terminal_input","text":text,"terminal_id":number})
                    }
                    Action::Resize(rows, cols) => {
                        json!({"op":"terminal_resize","rows":rows,"cols":cols,"terminal_id":number})
                    }
                    Action::Close => json!({"op":"terminal_stop","terminal_id":number}),
                })
            },
            c,
        );
        panel.bridge = Some(b);
        self.terminal = Some(panel);
        self.notice.clear();
        c.notify();
    }

    pub(super) fn terminal_tick(&mut self, c: &mut Context<Self>) -> Option<u64> {
        let panel = self.terminal.as_mut()?;
        let b = panel.bridge?;
        if !self.incoming.is_empty() || self.page != Page::Home || self.auth.is_null() {
            self.terminal.take();
            self.notice = "终端已断开".into();
            c.notify();
            return Some(120);
        }
        if panel.stopped {
            return Some(120);
        }
        if self.directory_stale
            || !self
                .peers
                .iter()
                .any(|p| p.id == panel.model.peer() && supported(p))
        {
            panel.model.interrupt();
        }
        let changed = pump(
            &mut panel.model,
            || b.take(5),
            |id| b.send(json!({"op":"terminal_open","terminal_id":id})),
        );
        if !panel.model.active() {
            panel.stop();
            panel.reset_field(c);
            c.notify();
            return Some(120);
        }
        if changed {
            c.notify()
        }
        Some(if panel.model.phase() == Phase::Open {
            16
        } else {
            60
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PEER: &str = "1234567890";
    #[::core::prelude::v1::test]
    fn only_online_full_desktop_hosts_with_terminal_can_be_selected() {
        let mut p:Peer=serde_json::from_value(json!({"id":PEER,"name":"fixture","os":"windows","online":true,"caps":["host","terminal"]})).unwrap();
        assert!(supported(&p));
        p.os = "macos".into();
        assert!(supported(&p));
        p.online = false;
        assert!(!supported(&p));
        p.online = true;
        p.os = "android".into();
        assert!(!supported(&p));
        p.os = "windows".into();
        p.caps.push("view_only".into());
        assert!(!supported(&p));
        p.caps.truncate(1);
        assert!(!supported(&p));
    }
    #[::core::prelude::v1::test]
    fn pump_opens_once_paints_in_order_and_revokes() {
        let mut t = Terminal::request(PEER, 7, Size::new(24, 80).unwrap(), Instant::now()).unwrap();
        let mut events = [
            json!({"name":"terminal_grant","terminal_id":7}),
            json!({"name":"terminal_response","type":"opened","terminal_id":7,"success":true}),
            json!({"name":"terminal_response","type":"data","terminal_id":7,"data":"QQ=="}),
            json!({"name":"terminal_response","type":"data","terminal_id":7,"data":"Qg=="}),
        ]
        .into_iter();
        let mut opened = vec![];
        assert!(pump(
            &mut t,
            || events.next().map(|e| e.to_string().into_bytes()),
            |id| {
                opened.push(id);
                true
            }
        ));
        assert_eq!(opened, [7]);
        assert_eq!(t.screen().unwrap().rows[0][0].text, "AB");
        assert!(pump(
            &mut t,
            || Some(br#"{"name":"terminal_end","terminal_id":7,"reason":"denied"}"#.to_vec()),
            |_| panic!()
        ));
        assert_eq!(t.phase(), Phase::Denied);
        assert!(t.screen().is_none());
    }
    #[::core::prelude::v1::test]
    fn failed_open_and_invalid_bytes_disable_input() {
        for bytes in [
            br#"{"name":"terminal_grant","terminal_id":7}"#.to_vec(),
            vec![255],
        ] {
            let mut t =
                Terminal::request(PEER, 7, Size::new(24, 80).unwrap(), Instant::now()).unwrap();
            assert!(pump(&mut t, || Some(bytes.clone()), |_| false));
            assert_eq!(t.phase(), Phase::Error);
            assert!(t.input("enter", "").is_none());
        }
    }
}
