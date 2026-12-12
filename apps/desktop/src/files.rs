use super::*;
use dk_core::transfer::{BlockAction, BlockRecovery, Offer, Received, Receiver, Sender};
use std::io;
const HELLO: &[u8] = b"DKF1\0\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01";

enum Job {
    Pending(Offer),
    Sending(Sender),
    Receiving(Receiver),
}
impl Job {
    fn offer(&self) -> &Offer {
        match self {
            Self::Pending(o) => o,
            Self::Sending(s) => s.offer(),
            Self::Receiving(r) => r.offer(),
        }
    }
    fn bytes(&self) -> u64 {
        match self {
            Self::Pending(_) => 0,
            Self::Sending(s) => s.sent(),
            Self::Receiving(r) => r.received(),
        }
    }
    fn step(self, p: &[u8]) -> io::Result<(Option<Job>, Option<Vec<u8>>)> {
        Ok(match self {
            Self::Sending(s) => match s.advance(p)? {
                Some((tx, b)) => (Some(Self::Sending(tx)), Some(b)),
                None => (None, None),
            },
            Self::Receiving(r) => match r.advance(p)? {
                Received::Continue(rx, b) => (Some(Self::Receiving(rx)), Some(b)),
                Received::Complete(_, b) => (None, Some(b)),
            },
            Self::Pending(_) => return Err(io::ErrorKind::InvalidData.into()),
        })
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Waiting {
    #[default]
    Channel,
    LocalApproval,
    PeerApproval,
    Data,
    Receipt,
}
impl Waiting {
    fn after_packet(kind: u8) -> Self {
        match kind {
            1 => Self::PeerApproval,
            4 => Self::Receipt,
            _ => Self::Data,
        }
    }
    fn expired(self, elapsed: Duration) -> Option<&'static str> {
        let seconds = if self == Self::Channel { 10 } else { 120 };
        (elapsed >= Duration::from_secs(seconds)).then_some(match self {
            Self::Channel => "文件通道未响应，请检查双方版本和文件权限后重新检测",
            Self::LocalApproval => "接收请求已过期，请让对方重新发送",
            Self::PeerApproval => "等待对方接收超时，请确认对方已准备好后重新发送",
            Self::Data => "文件传输超时，请检查连接后重新发送",
            Self::Receipt => UNKNOWN_RECEIPT,
        })
    }
}

// Repeat only the digest-bearing FINISH. A retry must never re-open a
// file, repeat an offer or extend the original peer timeout.
const RETRY_GAPS: [u64; 4] = [3, 7, 15, 25];
const UNKNOWN_RECEIPT: &str = "未收到保存回执，请先确认对方是否已保存";
struct ReceiptWait {
    finish: [u8; 53],
    sent: Instant,
    retries: usize,
}
impl ReceiptWait {
    fn due(&mut self, now: Instant) -> Option<&[u8]> {
        let delay = *RETRY_GAPS.get(self.retries)?;
        if now.saturating_duration_since(self.sent) < Duration::from_secs(delay) {
            return None;
        }
        self.retries += 1;
        self.sent = now;
        Some(&self.finish)
    }
}

// Retain only the last post-commit receipt on this connection. Neither
// the file name nor any file content is needed to answer a repeated FINISH.
struct SavedReceipt {
    route: i32,
    receipt: [u8; 53],
    saved: Instant,
    replies: usize,
}
impl SavedReceipt {
    fn reply(&mut self, route: i32, packet: &[u8], now: Instant) -> Option<&[u8]> {
        if route != self.route || self.replies >= RETRY_GAPS.len()
            || now.saturating_duration_since(self.saved) >= Duration::from_secs(120)
            || packet.len() != 53 || &packet[..5] != b"DKF1\x04"
            || packet[5..] != self.receipt[5..] {
            return None;
        }
        self.replies += 1;
        Some(&self.receipt)
    }
}

#[derive(Default)]
pub(super) struct Tray {
    blocks: BlockRecovery,
    retry_ack: Option<(Instant, usize)>,
    confirming: Option<ReceiptWait>,
    saved: Option<SavedReceipt>,
    waiting: Waiting,
    route: i32,
    pub open: bool,
    channel: bool,
    epoch: u64,
    choosing: bool,
    job: Option<Job>,
    working: Option<Offer>,
    committing: bool,
    progress: u64,
    status: String,
    last: Option<Instant>,
    active_host: Option<i32>,
}
fn size(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1048576 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else {
        format!("{:.2} MiB", n as f64 / 1048576.)
    }
}
impl Tray {
    pub(super) fn committing(&self) -> bool {
        self.committing
    }
    pub(super) fn cancel_on_exit(&mut self, bridge: Option<Bridge>) {
        if self.running() && !self.committing {
            self.stop(bridge, "已取消传输");
        }
    }
    pub fn running(&self) -> bool {
        self.job.is_some() || self.working.is_some() || self.choosing
    }
    pub fn ready_host(&self) -> Option<i32> {
        self.active_host
    }
    fn current(&self) -> Option<&Offer> {
        self.job.as_ref().map(Job::offer).or(self.working.as_ref())
    }
    pub fn logout(&mut self) {
        self.clear();
        self.active_host = None;
        self.channel = false;
        self.open = false;
        self.route = 0;
        self.status.clear();
    }
    fn clear(&mut self) {
        self.blocks = BlockRecovery::default();
        self.retry_ack = None;
        self.confirming = None;
        self.saved = None;
        self.epoch = self.epoch.wrapping_add(1);
        self.committing = false;
        self.progress = 0;
        self.job = None;
        self.working = None;
        self.choosing = false;
        self.waiting = Waiting::Channel;
        self.last = None;
    }
    fn stop(&mut self, b: Option<Bridge>, msg: &str) {
        let msg = if self.confirming.is_some() { UNKNOWN_RECEIPT } else { msg };
        if let (Some(b), Some(file)) = (b, self.current()) {
            b.send_file_packet(self.route, &file.cancel());
        }
        self.clear();
        self.status = msg.into()
    }
    pub(super) fn interruption_note(&self, route: i32) -> Option<&'static str> {
        if self.route != route || self.current().is_none() {
            return None;
        }
        if self.committing || self.waiting == Waiting::Receipt {
            return Some("保存结果尚未确认。重新发送前，请先查看接收端的文件夹。");
        }
        if matches!(self.job, Some(Job::Pending(_))) {
            return Some("接收请求已失效。重连后，请让对方重新发送。");
        }
        Some("文件传输已中断。重连后，请重新发送文件。")
    }
    pub fn disconnect(&mut self, route: i32) {
        if self.active_host == Some(route) {
            self.active_host = None
        }
        if self.route == route {
            self.clear();
            self.open = false;
            self.channel = false;
            self.status.clear()
        }
    }
    fn start(&mut self, b: Bridge, route: i32) {
        self.open = true;
        if self.running() {
            return;
        }
        self.clear();
        self.route = route;
        self.status.clear();
        self.channel = route > 0 && self.active_host == Some(route);
        if route == 0 {
            if b.send_file_packet(0, HELLO) {
                self.last = Some(Instant::now());
                self.status = "正在确认对方的文件权限…".into()
            } else {
                self.status = "当前连接不允许传输文件".into()
            }
        }
    }
    fn sent(&mut self, b: Bridge, p: &[u8]) {
        self.track_packet(p, Instant::now());
        self.after_send(p[4], b.send_file_packet(self.route, p));
    }
    fn track_packet(&mut self, p: &[u8], now: Instant) {
        self.blocks.sent(p);
        self.retry_ack = (p[4] == 2).then_some((now, 0));
        if p[4] == 4 {
            self.confirming = Some(ReceiptWait {
                finish: p.try_into().expect("local FINISH"), sent: now, retries: 0,
            });
            self.status = "等待对方保存回执…".into();
        } else if p[4] == 5 {
            self.saved = Some(SavedReceipt {
                route: self.route, receipt: p.try_into().expect("local RECEIPT"),
                saved: now, replies: 0,
            });
        } else if p[4] == 1 {
            self.saved = None;
        }
    }
    fn ack_due(&mut self, now: Instant) -> Option<Vec<u8>> {
        if !self.channel || self.working.is_some() || self.waiting != Waiting::Data
            || !matches!(self.job, Some(Job::Receiving(_)))
            || self.waiting.expired(now.saturating_duration_since(self.last?)).is_some() {
            return None;
        }
        let (last, count) = self.retry_ack.as_mut()?;
        let gap = Duration::from_secs(*RETRY_GAPS.get(*count)?);
        if now.saturating_duration_since(*last) < gap { return None; }
        let packet = self.blocks.retry_ack()?;
        *last = now;
        *count += 1;
        Some(packet)
    }
    fn retry_due(&mut self, now: Instant) -> Option<&[u8]> {
        if !self.channel || self.working.is_some() || self.waiting != Waiting::Receipt
            || !matches!(self.job, Some(Job::Sending(_)))
            || self.waiting.expired(now.saturating_duration_since(self.last?)).is_some() {
            return None;
        }
        self.confirming.as_mut()?.due(now)
    }
    fn after_send(&mut self, kind: u8, delivered: bool) {
        // The receiver produces RECEIPT only after verifying and publishing the file.
        if !delivered {
            self.channel = false;
            self.stop(None, if kind == 5 {
                "文件已保存并通过校验，未能发送回执"
            } else {
                "连接或文件权限已失效"
            });
        } else if kind == 5 {
            self.last = None;
        } else {
            self.waiting = Waiting::after_packet(kind);
            self.last = Some(Instant::now());
        }
    }
}
fn host_file_allowed(peers: &[Value], route: i32) -> bool {
    peers.iter().any(|peer| peer["id"] == route && peer["authorized"] == true
        && peer["disconnected"] != true && peer["file"] != false
        && peer["keyboard"] != false && peer["preview_input_paused"] != true)
}

impl Desk {
    pub(super) fn show_files(&mut self, route: i32) {
        let Some(b) = self.engine else { return };
        if route == 0 && !matches!(self.android_inbox, Some(InboxPhase::Ready))
            && (!self.viewer_account_tools() || self.frame.is_none()) {
            return;
        }
        if route > 0 && (!self.host || !host_file_allowed(&self.incoming, route)) {
            return;
        }
        self.files.start(b, route)
    }
    fn choose_file(&mut self, receive: bool, c: &mut Context<Self>) {
        let f = &mut self.files;
        if f.choosing
            || !f.channel
            || f.working.is_some()
            || (receive && !matches!(f.job, Some(Job::Pending(_))))
            || (!receive && f.job.is_some())
        {
            return;
        }
        f.choosing = true;
        let epoch = f.epoch;
        let ask = c.prompt_for_paths(PathPromptOptions {
            files: !receive,
            directories: receive,
            multiple: false,
            prompt: Some(
                if receive {
                    "接收到此文件夹"
                } else {
                    "发送文件"
                }
                .into(),
            ),
        });
        c.spawn(async move |weak, c| {
            let result = ask.await;
            let _ = weak.update(c, |s, c| {
                let f = &mut s.files;
                if f.epoch != epoch || !f.choosing {
                    return;
                }
                f.choosing = false;
                c.notify();
                let path = match result {
                    Ok(Ok(Some(mut paths))) if paths.len() == 1 => paths.remove(0),
                    Ok(Ok(None)) => return,
                    _ => {
                        f.status = "无法打开系统文件选择器".into();
                        return;
                    }
                };
                let Some(b) = s.engine else { return };
                let result = if receive {
                    let Some(Job::Pending(o)) = f.job.as_ref() else {
                        return;
                    };
                    o.clone().accept(&path).map(|(r, p)| (Job::Receiving(r), p))
                } else {
                    Sender::open(&path).map(|t| {
                        let p = t.offer().request();
                        (Job::Sending(t), p)
                    })
                };
                match result {
                    Ok((job, p)) => {
                        f.job = Some(job);
                        f.status = if receive {
                            "接收中"
                        } else {
                            "等待对方接收"
                        }
                        .into();
                        f.sent(b, &p);
                    }
                    Err(e) => {
                        f.status = if e.kind() == io::ErrorKind::AlreadyExists {
                            "已有同名文件，请选择其他文件夹"
                        } else if receive {
                            "无法写入，请换一个文件夹"
                        } else {
                            "无法读取文件，请检查文件名和访问权限"
                        }
                        .into()
                    }
                }
            });
        })
        .detach()
    }
    pub(super) fn files_tick(&mut self, c: &mut Context<Self>) {
        let Some(b) = self.engine else { return };
        let viewer_allowed = self.viewer_account_tools() || matches!(self.android_inbox, Some(InboxPhase::Ready));
        let f = &mut self.files;
        if let Some(route) = f.active_host {
            if !host_file_allowed(&self.incoming, route) {
                if let Some(note) = f.interruption_note(route) {
                    self.notice = note.into();
                }
                f.disconnect(route);
                c.notify()
            }
        }
        // A local read, hash or commit must not expire as a peer timeout.
        if f.working.is_none() {
            if let Some(reason) = f.last.and_then(|last| f.waiting.expired(last.elapsed())) {
                f.stop(Some(b), reason);
                c.notify()
            }
        }
        let route = f.route;
        let allowed = if route == 0 { viewer_allowed } else {
            self.host && host_file_allowed(&self.incoming, route)
        };
        if !allowed || self.auth.is_null() {
            f.saved = None;
        } else if let Some(ack) = f.ack_due(Instant::now()) {
            // An older local engine may reject the extension. Leave the
            // original transfer and deadline intact in that case.
            if b.send_file_packet(route, &ack) {
                f.status = "正在重新确认接收进度…".into();
                c.notify();
            }
        } else if let Some(packet) = f.retry_due(Instant::now()) {
            if b.send_file_packet(route, packet) {
                f.status = "正在重新确认对方是否已保存…".into();
            } else {
                f.stop(None, UNKNOWN_RECEIPT);
            }
            c.notify();
        }
        let Some((route, p)) = b.file_packet() else {
            return;
        };
        if self.auth.is_null() {
            return;
        }
        if route == 0 {
            if !viewer_allowed { return; }
        } else if !self.host || !host_file_allowed(&self.incoming, route) {
            return;
        }
        if let Some(receipt) = f.saved.as_mut().and_then(|s| s.reply(route, &p, Instant::now())) {
            b.send_file_packet(route, receipt);
            return;
        }
        if p == HELLO {
            if f.running() && route != f.route {
                return;
            }
            if route > 0 {
                f.active_host = Some(route)
            }
            if route == f.route && !f.running() {
                f.channel = true;
                f.status.clear();
                f.last = None
            }
            c.notify();
            return;
        }
        if let Ok(o) = Offer::parse(&p) {
            if f.running()
                || (route > 0 && self.page == Page::Viewer)
                || (route == 0 && (!f.channel || self.editor || self.confirm || self.ask))
            {
                b.send_file_packet(route, &o.cancel());
                return;
            }
            f.clear();
            f.route = route;
            f.channel = true;
            f.open = true;
            if route > 0 {
                f.active_host = Some(route)
            } else {
                self.menu = true;
                self.exchange.open = false
            }
            f.status = "对方希望发送文件，确认后才会保存".into();
            f.job = Some(Job::Pending(o));
            f.waiting = Waiting::LocalApproval;
            f.last = Some(Instant::now());
            if route == 0 {
                self.release_inputs()
            }
            c.notify();
            return;
        }
        if route != f.route {
            return;
        }
        let Some(offer) = f.current().cloned() else {
            return;
        };
        if p[5..21] != offer.cancel()[5..21] {
            return;
        }
        if f.committing {
            return;
        }
        if p == offer.cancel() {
            f.stop(None, "对方已取消传输");
            c.notify();
            return;
        }
        if p[4] == 7 && !matches!(f.job, Some(Job::Sending(_))) { return; }
        let Some(job) = f.job.take() else { return };
        if matches!(job, Job::Pending(_)) {
            f.job = Some(job);
            f.stop(Some(b), "文件请求无效");
            c.notify();
            return;
        }
        let p = match f.blocks.incoming(&p) {
            BlockAction::Deliver => p,
            BlockAction::DeliverAck(ack) => ack,
            BlockAction::Ignore => {
                f.job = Some(job);
                return;
            }
            BlockAction::Resend(data) => {
                f.job = Some(job);
                // Do not reset the deadline, re-read or advance the hash.
                if b.send_file_packet(route, &data) {
                    f.status = "正在补发未收到的数据…".into();
                } else {
                    f.stop(None, "连接或文件权限已失效");
                }
                c.notify();
                return;
            }
        };
        let sending = matches!(job, Job::Sending(_));
        f.committing = !sending && p[4] == 4;
        f.progress = job.bytes();
        f.working = Some(offer);
        let epoch = f.epoch;
        let task = c.background_executor().spawn(async move { job.step(&p) });
        c.spawn(async move |weak, c| {
            let result = task.await;
            let _ = weak.update(c, |s, c| {
                let f = &mut s.files;
                if f.epoch != epoch {
                    return;
                }
                c.notify();
                match result {
                    Err(e) => f.stop(
                        Some(b),
                        if e.kind() == io::ErrorKind::AlreadyExists {
                            "已有同名文件，未覆盖"
                        } else {
                            "传输失败，请检查文件完整性和剩余空间"
                        },
                    ),
                    Ok((next, p)) => {
                        f.committing = false;
                        f.working = None;
                        f.job = next;
                        f.status = match (f.job.is_some(), sending) {
                            (true, true) => "发送中",
                            (true, false) => "接收中",
                            (false, true) => "对方已保存，校验通过",
                            (false, false) => "文件已保存，校验通过",
                        }
                        .into();
                        if let Some(p) = p {
                            f.sent(b, &p)
                        }
                        if f.job.is_none() {
                            f.confirming = None;
                            f.blocks = BlockRecovery::default();
                            f.retry_ack = None;
                            f.last = None
                        }
                    }
                }
            });
        })
        .detach()
    }
    pub(super) fn files_panel(&self, c: &Context<Self>, viewer: bool, palette: Palette) -> Div {
        let f = &self.files;
        let mut panel = div()
            .w(px(424.)).max_w_full()
            .rounded_xl()
            .bg(rgb(palette.side))
            .text_color(rgb(palette.ink))
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(if viewer {
                        "文件传输".to_owned()
                    } else {
                        format!("文件传输 · 连接 #{}", f.route)
                    })
                    .when(self.android_inbox.is_none(), |row| row.child(button(
                        if viewer {
                            if self.direct_panel { "返回桌面" } else { "返回控制中心" }
                        } else {
                            "收起"
                        },
                        false,
                        move |s, _, _| if viewer { s.back_from_tool(); } else { s.files.open = false; },
                        c,
                    ))),
            );
        if let Some(o) = f.current() {
            let n = f.job.as_ref().map_or(f.progress, Job::bytes);
            panel = panel
                .child(
                    div()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(o.name().to_owned()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(palette.muted))
                        .child(size(o.size())),
                );
            if !matches!(f.job, Some(Job::Pending(_))) {
                panel = panel.child(
                    div().rounded_full().bg(rgb(palette.line)).h(px(4.)).child(
                        div()
                            .rounded_full()
                            .bg(rgb(palette.accent))
                            .h_full()
                            .w(relative(n as f32 / o.size().max(1) as f32)),
                    ),
                );
            }
        }
        if !f.status.is_empty() {
            panel = panel.child(div().text_sm().child(f.status.clone()))
        }
        if f.committing {
            return panel.child("正在校验并保存文件…");
        }
        if f.choosing {
            return panel.child("请在系统窗口中选择");
        }
        if f.running() {
            panel = panel.child(
                div()
                    .flex()
                    .gap_2()
                    .when(matches!(f.job, Some(Job::Pending(_))), |r| {
                        r.child(button(
                            "选择接收文件夹",
                            true,
                            |s, _, c| s.choose_file(true, c),
                            c,
                        ))
                    })
                    .child(button(
                        if f.confirming.is_some() { "停止等待" } else { "取消传输" },
                        false,
                        |s, _, _| s.files.stop(s.engine, "已取消传输"),
                        c,
                    )),
            );
        } else if f.channel {
            panel = panel
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(palette.muted))
                        .child(if self.android_inbox.is_some() { "手机确认接收后开始传输。" } else { "仅发送选中的文件。接收时不会覆盖同名文件。" }),
                )
                .child(button(
                    "选择文件并发送",
                    true,
                    |s, _, c| s.choose_file(false, c),
                    c,
                ));
        } else if f.last.is_none() && viewer {
            panel = panel.child(button("重新检测", true, |s, _, _| s.show_files(0), c))
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn lost_finish_and_receipt_recover_without_rewriting() {
        use std::{fs, time::{SystemTime, UNIX_EPOCH}};
        let root = std::env::temp_dir().join(format!("dk-receipt-{}-{}", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let dir = root.join("out");
        fs::create_dir(&dir).unwrap();
        for size in [0, 2 * 131072 + 7] {
            let src = root.join("sample.bin");
            let dst = dir.join("sample.bin");
            let content: Vec<u8> = (0..size).map(|n| (n % 251) as u8).collect();
            fs::write(&src, &content).unwrap();
            let sender = Sender::open(&src).unwrap();
            let (receiver, mut ack) = sender.offer().clone().accept(&dir).unwrap();
            let mut tx = Tray { job: Some(Job::Sending(sender)), channel: true, ..Default::default() };
            let mut rx = Tray { route: 73, job: Some(Job::Receiving(receiver)), ..Default::default() };
            let now = Instant::now();
            let at = |s| now + Duration::from_secs(s);
            let finish = loop {
                let (job, packet) = tx.job.take().unwrap().step(&ack).unwrap();
                tx.job = job;
                let packet = packet.unwrap();
                tx.track_packet(&packet, now);
                tx.after_send(packet[4], true);
                if packet[4] == 4 { break packet; }
                assert!(tx.retry_due(at(30)).is_none());
                let (job, packet) = rx.job.take().unwrap().step(&packet).unwrap();
                rx.job = job;
                ack = packet.unwrap();
            };
            assert_eq!(finish.len(), 53);
            assert!(!dst.exists() && rx.saved.is_none());
            assert_eq!(tx.status, "等待对方保存回执…");
            let deadline_origin = tx.last;
            assert!(tx.retry_due(at(2)).is_none());
            let first = tx.retry_due(at(3)).unwrap();
            assert_eq!(first, finish);
            let (job, packet) = rx.job.take().unwrap().step(first).unwrap();
            assert!(job.is_none());
            let receipt = packet.unwrap();
            rx.track_packet(&receipt, at(3));
            rx.after_send(5, true);
            assert_eq!(fs::read(&dst).unwrap(), content);
            let saved = rx.saved.as_mut().unwrap();
            assert!(saved.reply(74, &finish, at(4)).is_none());
            for index in [0, 4, 6, 52] {
                let mut wrong = finish.clone();
                wrong[index] ^= 1;
                assert!(saved.reply(73, &wrong, at(4)).is_none());
            }
            assert!(tx.retry_due(at(9)).is_none());
            for s in [10, 25, 50] {
                let duplicate = tx.retry_due(at(s)).unwrap();
                assert_eq!(duplicate, finish);
                assert_eq!(saved.reply(73, duplicate, at(s)).unwrap(), receipt);
            }
            assert!(tx.retry_due(at(90)).is_none());
            assert_eq!(tx.last, deadline_origin);
            assert!(saved.reply(73, &finish, at(51)).is_some());
            assert!(saved.reply(73, &finish, at(52)).is_none());
            let (done, no_more) = tx.job.take().unwrap().step(&receipt).unwrap();
            assert!(done.is_none() && no_more.is_none());
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
            assert_eq!(fs::read(&dst).unwrap(), content);
            rx.disconnect(73);
            assert!(rx.saved.is_none());
            fs::remove_file(dst).unwrap();
            fs::remove_file(src).unwrap();
        }
        fs::remove_dir(dir).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[::core::prelude::v1::test]
    fn late_queries_expire_and_cancelling_confirmation_preserves_uncertainty() {
        let now = Instant::now();
        let mut tray = Tray::default();
        let mut packet = *b"DKF1\x05................................................";
        tray.track_packet(&packet, now);
        packet[4] = 4;
        assert!(tray.saved.as_mut().unwrap().reply(0, &packet, now + Duration::from_secs(120)).is_none());
        tray.logout();
        assert!(tray.saved.is_none());
        tray.track_packet(&packet, now);
        tray.after_send(4, true);
        tray.stop(None, "已取消传输");
        assert_eq!(tray.status, UNKNOWN_RECEIPT);
        assert!(tray.confirming.is_none());
    }

    #[::core::prelude::v1::test]
    fn committed_file_survives_receipt_delivery_failure() {
        let mut tray = Tray { channel: true, last: Some(Instant::now()), ..Default::default() };
        tray.after_send(5, true);
        assert!(tray.channel && tray.last.is_none());
        tray.after_send(5, false);
        assert!(!tray.channel && !tray.running() && tray.last.is_none());
        assert_eq!(tray.status, "文件已保存并通过校验，未能发送回执");

        tray.channel = true;
        tray.after_send(3, false);
        assert!(!tray.channel);
        assert_eq!(tray.status, "连接或文件权限已失效");
    }
    #[::core::prelude::v1::test]
    fn deadlines_distinguish_approval_data_and_receipts() {
        use Waiting::*;
        assert_eq!(Waiting::after_packet(1), PeerApproval);
        assert_eq!(Waiting::after_packet(2), Data);
        assert_eq!(Waiting::after_packet(3), Data);
        assert_eq!(Waiting::after_packet(4), Receipt);
        let mut messages = std::collections::HashSet::new();
        for stage in [Channel, LocalApproval, PeerApproval, Data, Receipt] {
            let at = Duration::from_secs(if stage == Channel { 10 } else { 120 });
            assert!(stage.expired(at - Duration::from_millis(1)).is_none());
            assert!(messages.insert(stage.expired(at).unwrap()));
        }
        let mut tray = Tray { waiting: Receipt, last: Some(Instant::now()), ..Default::default() };
        tray.clear();
        assert_eq!(tray.waiting, Channel);
        assert!(tray.last.is_none());
    }
    #[::core::prelude::v1::test]
    fn exit_drops_partial_file_but_keeps_committing_receiver() {
        use std::{fs, time::{SystemTime, UNIX_EPOCH}};
        let root = std::env::temp_dir().join(format!("dk-exit-{}-{}", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let receive = root.join("receive");
        fs::create_dir(&receive).unwrap();
        let source = root.join("测试.bin");
        let bytes = b"DeskKite exit guard";
        fs::write(&source, bytes).unwrap();
        for commit in [false, true] {
            let sender = Sender::open(&source).unwrap();
            let (rx, ready) = sender.offer().clone().accept(&receive).unwrap();
            let (sender, data) = sender.advance(&ready).unwrap().unwrap();
            let (job, ack) = Job::Receiving(rx).step(&data).unwrap();
            let mut f = Tray { job, committing: commit, ..Default::default() };
            assert!(f.interruption_note(123).is_none());
            assert_eq!(f.interruption_note(0), Some(if commit {
                "保存结果尚未确认。重新发送前，请先查看接收端的文件夹。"
            } else {
                "文件传输已中断。重连后，请重新发送文件。"
            }));
            assert_eq!(f.job.as_ref().unwrap().bytes(), bytes.len() as u64);
            assert_eq!(fs::read_dir(&receive).unwrap().count(), 1);
            let epoch = f.epoch;
            f.cancel_on_exit(None);
            if commit {
                assert!(f.committing() && f.running() && f.epoch == epoch);
                let (sender, end) = sender.advance(&ack.unwrap()).unwrap().unwrap();
                let (done, receipt) = f.job.take().unwrap().step(&end).unwrap();
                assert!(done.is_none() && sender.advance(&receipt.unwrap()).unwrap().is_none());
                let saved = receive.join("测试.bin");
                assert_eq!(fs::read(&saved).unwrap(), bytes);
                fs::remove_file(saved).unwrap();
            } else {
                assert!(!f.running() && f.epoch != epoch);
            }
            assert_eq!(fs::read_dir(&receive).unwrap().count(), 0);
            assert_eq!(fs::read(&source).unwrap(), bytes);
        }
        fs::remove_file(source).unwrap();
        fs::remove_dir(receive).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[::core::prelude::v1::test]
    fn stale_picker_does_not_survive_logout_or_disconnect() {
        let mut t = Tray {
            open: true,
            channel: true,
            choosing: true,
            epoch: 8,
            route: 11,
            active_host: Some(11),
            ..Default::default()
        };
        t.disconnect(12);
        assert!(t.running() && t.epoch == 8);
        t.disconnect(11);
        assert!(!t.running() && !t.channel && !t.open && t.ready_host().is_none() && t.epoch != 8);
        t.choosing = true;
        let prior = t.epoch;
        t.logout();
        assert!(!t.running() && !t.channel && t.epoch != prior);
    }
    #[::core::prelude::v1::test]
    fn host_file_access_tracks_the_selected_session() {
        let mut peers = vec![
            json!({"id":1, "authorized":true, "keyboard":true, "file":true}),
            json!({"id":2, "authorized":true, "keyboard":true, "file":true, "preview_input_paused":true}),
        ];
        assert!(host_file_allowed(&peers, 1));
        assert!(!host_file_allowed(&peers, 2));
        peers[1]["preview_input_paused"] = false.into();
        assert!(host_file_allowed(&peers, 2));
        for (key, value) in [("file",false), ("keyboard",false), ("authorized",false), ("disconnected",true)] {
            let mut changed = peers.clone();
            changed[1][key] = value.into();
            assert!(!host_file_allowed(&changed, 2));
            assert!(host_file_allowed(&changed, 1));
        }
    }

    #[::core::prelude::v1::test]
    fn pending_request_cannot_write_without_picker() {
        let mut wire = HELLO.to_vec();
        wire[4] = 1;
        wire.extend_from_slice(&0u64.to_be_bytes());
        wire.extend_from_slice(b"test.bin");
        let offer = Offer::parse(&wire).unwrap();
        assert!(Job::Pending(offer).step(&wire).is_err());
    }
}
