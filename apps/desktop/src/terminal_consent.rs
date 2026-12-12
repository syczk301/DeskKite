use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    Armed,
    Pending,
    Approved,
    Live,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub(super) struct Invitation {
    state: Stage,
    id: i32,
    key: String,
    peer: String,
    seconds: u64,
}
impl Invitation {
    fn parse(raw: &[u8]) -> Option<Self> {
        let i: Self = serde_json::from_slice(raw).ok()?;
        if i.key.len() != 36 || !i.key.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return None;
        }
        if i.state == Stage::Armed {
            if !i.peer.is_empty() || i.id != 0 || !(1..=120).contains(&i.seconds) {
                return None;
            }
        } else if i.id <= 0
            || i.peer.len() != 10
            || !i.peer.bytes().all(|b| b.is_ascii_digit())
            || i.state != Stage::Live && !(1..=25).contains(&i.seconds)
        {
            return None;
        }
        Some(i)
    }
    fn answer(&self, key: &str, allow: bool) -> Option<Value> {
        if key != self.key || (allow && self.state != Stage::Pending) {
            return None;
        }
        Some(
            json!({"op":"terminal_answer","key":self.key,"id":self.id,"peer":self.peer,"allow":allow}),
        )
    }
    fn can_approve(&self, rows: &[Value]) -> bool {
        self.state == Stage::Pending
            && rows.len() == 1
            && rows[0]["id"] == self.id
            && rows[0]["peer_id"] == self.peer
            && rows[0]["authorized"] == false
            && rows[0]["is_terminal"] == true
            && rows[0]["disconnected"] != true
            && rows[0]["from_switch"] != true
    }
    pub(super) fn render(&self, desk: &Desk, c: &Context<Desk>) -> Div {
        let (title, explanation, cancel) = match self.state {
            Stage::Armed => (
                "等待终端申请",
                "请在另一台同账号设备上刷新设备列表，选择本机并点击「远程终端」。等待期间暂停其他接入。",
                "停止等待",
            ),
            Stage::Pending => (
                "允许这台设备打开终端？",
                "对方将能以你当前的用户身份执行命令、读取和修改文件。仅在你认识这台设备并确认有人操作时允许。",
                "拒绝",
            ),
            Stage::Approved => (
                "正在打开终端",
                "你已同意本次连接。关闭后对方需要重新申请。",
                "撤销授权",
            ),
            Stage::Live => (
                "远程终端已连接",
                "对方可以使用本机终端。结束连接会停止后续输入，已执行的操作仍然有效。",
                "结束终端",
            ),
        };
        let cancel_key = self.key.clone();
        let approve_key = self.key.clone();
        let allow = self.can_approve(&desk.incoming) && !desk.directory_stale && dk_core::terminal_directory(&desk.auth);
        let mut content = div()
            .w_full()
            .max_w(px(528.))
            .flex()
            .flex_col()
            .p_6()
            .gap_4()
            .rounded_xl()
            .bg(rgb(0x1c2638))
            .text_color(rgb(0xe5eaf3))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x85c8ff))
                    .child("DeskKite   /   本机终端"),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            );
        if self.state != Stage::Armed {
            content = content.child(
                div()
                    .text_lg()
                    .child(format!("申请设备 ID    {}", self.peer)),
            );
        }
        content = content.child(div().text_sm().child(explanation));
        if self.state != Stage::Live {
            content = content.child(
                div()
                    .text_sm()
                    .text_color(rgb(0xb9c5db))
                    .child(format!("剩余 {} 秒，到期自动取消", self.seconds)),
            );
        }
        let actions = div()
            .flex()
            .gap_3()
            .items_center()
            .justify_end()
            .child(button(
                cancel,
                false,
                move |s, _, c| s.answer_terminal(&cancel_key, false, c),
                c,
            ))
            .when(allow, |row| {
                row.child(button(
                    "仅允许这次",
                    true,
                    move |s, _, c| s.answer_terminal(&approve_key, true, c),
                    c,
                ))
            });
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .bg(rgb(0x111722))
            .child(content.child(actions))
    }
}

impl Desk {
    pub(super) fn advertise_terminal(&self) -> bool {
        self.terminal_invite
            .as_ref()
            .is_some_and(|i| i.state == Stage::Armed)
            && self.host_availability() == HostAvailability::Control
            && !self.directory_stale
            && dk_core::terminal_directory(&self.auth)
    }
    fn clear_invitation(&mut self, c: &mut Context<Self>) {
        if self.terminal_invite.take().is_some() {
            self.send(json!({"op":"terminal_disarm"}));
            self.directory_refresh.due = Instant::now();
            c.notify()
        }
    }
    pub(super) fn arm_terminal(&mut self, c: &mut Context<Self>) {
        if self.busy
            || self.directory_stale
            || self.host_availability() != HostAvailability::Control
            || !dk_core::terminal_directory(&self.auth)
            || self.page != Page::Settings
            || self.terminal.is_some()
            || self.terminal_invite.is_some()
            || !self.incoming.is_empty()
            || self.files.running()
        {
            self.notice = "请检查登录状态和系统权限，刷新设备并结束其他会话和文件传输".into();
            return;
        }
        if !self.send(json!({"op":"terminal_arm"})) {
            self.notice =
                "无法等待终端申请。请在本机解锁后以普通用户运行，并确认没有其他连接".into();
            return;
        }
        let current = self
            .engine
            .and_then(|b| b.take(6))
            .and_then(|v| Invitation::parse(&v));
        if !current.as_ref().is_some_and(|i| i.state == Stage::Armed) {
            self.send(json!({"op":"terminal_disarm"}));
            self.notice = "无法确认本机授权状态，已取消等待".into();
            return;
        }
        self.terminal_invite = current;
        self.poll = Instant::now();
        self.account("sync", c);
        c.notify()
    }
    fn answer_terminal(&mut self, key: &str, allow: bool, c: &mut Context<Self>) {
        let Some(invite) = self.terminal_invite.as_ref() else {
            return;
        };
        let Some(msg) = invite.answer(key, allow) else {
            return;
        };
        if allow
            && (self.directory_stale || !dk_core::terminal_directory(&self.auth) || !invite.can_approve(&self.incoming))
        {
            return;
        }
        let sent = self.send(msg);
        if !sent || !allow {
            self.clear_invitation(c);
            self.notice = if allow {
                "申请已失效，请重新申请".into()
            } else {
                "本次终端授权已结束".into()
            };
        } else {
            if let Some(i) = self.terminal_invite.as_mut() {
                i.state = Stage::Approved
            }
            self.poll = Instant::now();
        }
        c.notify()
    }
    pub(super) fn invite_tick(&mut self, c: &mut Context<Self>) {
        if self.terminal_invite.is_none() {
            return;
        }
        let current = self
            .engine
            .and_then(|b| b.take(6))
            .and_then(|v| Invitation::parse(&v));
        if !dk_core::terminal_directory(&self.auth)
            || self.directory_stale
            || self.host_availability() != HostAvailability::Control
            || self.page != Page::Settings
            || current.is_none()
        {
            self.clear_invitation(c);
            self.notice = "终端申请或连接已结束，重新连接需要再次允许".into();
        } else if self.terminal_invite != current {
            let advertised = self.advertise_terminal();
            self.terminal_invite = current;
            if self.advertise_terminal() != advertised {
                self.directory_refresh.due = Instant::now()
            }
            c.notify()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn confirmation_matches_current_request_and_route_only() {
        let key = "d7799d1b-ec59-4c30-b3d0-e6da0b7a6b11";
        let mut msg = json!({"state":"pending","peer":"1234567890","id":12,"key":key,"seconds":15});
        let decode = |m: &Value| Invitation::parse(m.to_string().as_bytes());
        let invite = decode(&msg).unwrap();
        let row = json!({"id":12,"peer_id":"1234567890","is_terminal":true,"authorized":false});
        assert!(invite.can_approve(&[row.clone()]));
        assert!(!invite.can_approve(&[row.clone(), row.clone()]));
        for field in ["is_terminal", "authorized", "id", "peer_id"] {
            let mut other = row.clone();
            other[field] = Value::Null;
            assert!(!invite.can_approve(&[other]));
        }
        assert!(invite.answer("stale", true).is_none());
        assert_eq!(invite.answer(key, true).unwrap()["id"], 12);
        msg["state"] = json!("live");
        assert!(decode(&msg).unwrap().answer(key, true).is_none());
        msg["state"] = json!("pending");
        msg["seconds"] = json!(0);
        assert!(decode(&msg).is_none());
        msg["seconds"] = json!(1);
        msg["peer"] = json!("bad");
        assert!(decode(&msg).is_none());
    }
}
