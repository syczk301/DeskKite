// A normal application window per monitor, owned by an independent GUI thread.
// Never hook input, start a helper service, or change display configuration.
use super::*;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use windows::{
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::OSVERSIONINFOW},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{BOOL, PCWSTR, w},
};

const CLASS: PCWSTR = w!("DeskKite2.LocalPrivacy");
const KEY_ID: i32 = 1;
const UNSUPPORTED: &str = "当前桌面不支持防窥，未遮挡屏幕";
const FAILED: &str = "显示器状态已改变，已退出防窥";
const WAIT: &str =
    "15 秒内按 Ctrl + Alt + Shift + P 确认，再按退出。确认期间暂停远端键鼠，最长防窥 10 分钟。";
const ACTIVE: &str = "本机防窥中，按 Ctrl + Alt + Shift + P 退出。";
type Status = Result<bool, &'static str>;

struct Running {
    owner: Owner,
    tx: Sender<Instant>,
    rx: Receiver<Status>,
    visible: bool,
}

#[derive(Default)]
pub(crate) struct Curtain {
    running: Option<Running>,
    failure: Option<&'static str>,
}

impl Curtain {
    pub(crate) fn available(&self, peers: &[Value]) -> bool {
        owner(peers).is_some()
    }
    pub(crate) fn label(&self) -> &'static str {
        match &self.running {
            Some(r) if r.visible => "退出本机防窥",
            Some(_) => "取消防窥",
            None => "本机防窥",
        }
    }
    pub(crate) fn note(&self) -> Option<&'static str> {
        self.running
            .as_ref()
            .map(|r| if r.visible { ACTIVE } else { WAIT })
            .or(self.failure)
    }
    pub(crate) fn start(&mut self, peers: &[Value], remote: bool) {
        self.failure = None;
        if self.running.take().is_some() {
            return;
        }
        let Some(owner) = owner(peers) else { return };
        let (tx, beats) = mpsc::channel();
        let (report, rx) = mpsc::channel();
        let start = Instant::now();
        let task = std::thread::Builder::new()
            .name("local-privacy".into())
            .spawn(move || {
                if let Err(reason) = run(start, beats, &report, remote) {
                    let _ = report.send(Err(reason));
                }
            });
        if task.is_err() {
            self.failure = Some(UNSUPPORTED);
            return;
        }
        self.running = Some(Running {
            owner,
            tx,
            rx,
            visible: false,
        });
    }
    pub(crate) fn refresh(&mut self, peers: &[Value]) -> bool {
        let Some(r) = self.running.as_mut() else {
            return owner(peers).is_none() && self.failure.take().is_some();
        };
        if owner(peers).as_ref() != Some(&r.owner) {
            self.running = None;
            return true;
        }
        let mut changed = false;
        loop {
            match r.rx.try_recv() {
                Ok(Ok(value)) => {
                    r.visible = value;
                    changed = true;
                }
                Ok(Err(reason)) => {
                    self.failure = Some(reason);
                    break;
                }
                Err(TryRecvError::Disconnected) => break,
                Err(TryRecvError::Empty) => {
                    if r.tx.send(Instant::now()).is_ok() {
                        return changed;
                    }
                    break;
                }
            }
        }
        self.running = None;
        true
    }
}

struct Hotkey;
impl Drop for Hotkey {
    fn drop(&mut self) {
        unsafe {
            let _ = UnregisterHotKey(None, KEY_ID);
        }
    }
}

fn run(
    start: Instant,
    beats: Receiver<Instant>,
    report: &Sender<Status>,
    remote: bool,
) -> Result<(), &'static str> {
    let mut lease = Lease::new(start);
    let class = Class::register().ok_or(UNSUPPORTED)?;
    let mut windows: Vec<Panel> = vec![];
    let mut layout = vec![];
    let mut confirmed_peer = false;
    let mut next_check = start;
    unsafe {
        RegisterHotKey(
            None,
            KEY_ID,
            MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            b'P' as u32,
        )
        .map_err(|_| "快捷键已占用，未开启防窥")?;
    }
    let _key = Hotkey;
    loop {
        let beat = match beats.recv_timeout(Duration::from_millis(40)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Ok(t) => Some(t),
        };
        confirmed_peer |= beat.is_some();
        let mut pressed = false;
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                match msg.message {
                    WM_HOTKEY if msg.wParam.0 == KEY_ID as usize => {
                        if pressed {
                            return Ok(());
                        }
                        pressed = true;
                    }
                    WM_QUIT | WM_CLOSE | WM_DISPLAYCHANGE => return Ok(()),
                    _ => {
                        let _ = DispatchMessageW(&msg);
                    }
                }
            }
        }
        let now = Instant::now();
        match lease.poll(now, beat, pressed, remote) {
            Action::Stop => return Ok(()),
            Action::Show => {
                layout = monitors().ok_or(UNSUPPORTED)?;
                for rect in &layout {
                    windows.push(Panel::prepare(&class, *rect).ok_or(UNSUPPORTED)?);
                }
                // No screen is covered until every monitor passed the checks.
                // A quick keypress can arrive before the first fresh session list.
                if !confirmed_peer {
                    let Ok(t) = beats.recv_timeout(Duration::from_secs(1)) else {
                        return Ok(());
                    };
                    lease.last = t;
                }
                if beats.try_recv() == Err(TryRecvError::Disconnected)
                    || lease.last.elapsed() >= STALE
                {
                    return Ok(());
                }
                for panel in &windows {
                    unsafe {
                        let _ = ShowWindow(panel.0, SW_SHOWNOACTIVATE);
                    }
                }
                if !windows
                    .iter()
                    .zip(&layout)
                    .all(|(panel, rect)| panel.intact(*rect))
                {
                    return Err(FAILED);
                }
                if report.send(Ok(true)).is_err() {
                    return Ok(());
                }
            }
            Action::Wait => {}
        }
        if lease.visible && now >= next_check {
            if monitors().as_ref() != Some(&layout)
                || !windows
                    .iter()
                    .zip(&layout)
                    .all(|(panel, rect)| panel.intact(*rect))
            {
                return Err(FAILED);
            }
            next_check = now + Duration::from_millis(500);
        }
    }
}

type Bounds = (i32, i32, i32, i32);
fn monitors() -> Option<Vec<Bounds>> {
    unsafe extern "system" fn append(_: HMONITOR, _: HDC, rect: *mut RECT, data: LPARAM) -> BOOL {
        let out = unsafe { &mut *(data.0 as *mut Vec<Bounds>) };
        let r = unsafe { *rect };
        out.push((r.left, r.top, r.right, r.bottom));
        BOOL(1)
    }
    let mut out: Vec<Bounds> = vec![];
    let data = LPARAM((&mut out as *mut Vec<Bounds>) as isize);
    unsafe {
        EnumDisplayMonitors(None, None, Some(append), data)
            .ok()
            .ok()?;
    }
    out.sort_unstable();
    (!out.is_empty()).then_some(out)
}

// GetVersionExW may report the manifest's compatibility version even on new desktops.
#[link(name = "ntdll")]
unsafe extern "system" {
    fn RtlGetVersion(version: *mut OSVERSIONINFOW) -> i32;
}

struct Class(HINSTANCE);
impl Class {
    fn register() -> Option<Self> {
        unsafe {
            let mut version = OSVERSIONINFOW {
                dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
                ..Default::default()
            };
            if RtlGetVersion(&mut version) != 0 {
                return None;
            }
            #[cfg(test)]
            eprintln!("Windows build {}", version.dwBuildNumber);
            if version.dwBuildNumber < 19041 {
                return None;
            }
            let instance = HINSTANCE(GetModuleHandleW(None).ok()?.0);
            let class = WNDCLASSW {
                hInstance: instance,
                lpfnWndProc: Some(paint),
                lpszClassName: CLASS,
                ..Default::default()
            };
            (RegisterClassW(&class) != 0).then(|| Self(instance))
        }
    }
}
impl Drop for Class {
    fn drop(&mut self) {
        unsafe {
            let _ = UnregisterClassW(CLASS, Some(self.0));
        }
    }
}

unsafe extern "system" fn paint(win: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if message == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(win, &mut ps);
            let mut rect = RECT::default();
            let _ = GetClientRect(win, &mut rect);
            let brush = CreateSolidBrush(COLORREF(0x24170e));
            FillRect(dc, &rect, brush);
            let _ = DeleteObject(brush.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xffffff));
            let mut text: Vec<u16> = "DeskKite 正在远程连接    ·    本机防窥中    ·    按 Ctrl + Alt + Shift + P 退出防窥".encode_utf16().collect();
            DrawTextW(
                dc,
                &mut text,
                &mut rect,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );
            let _ = EndPaint(win, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(win, message, wp, lp)
    }
}

struct Panel(HWND);
impl Panel {
    fn prepare(class: &Class, (l, t, r, b): Bounds) -> Option<Self> {
        unsafe {
            let panel = Self(
                CreateWindowExW(
                    WS_EX_NOACTIVATE
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST
                        | WS_EX_TRANSPARENT
                        | WS_EX_LAYERED,
                    CLASS,
                    w!("DeskKite 本机防窥"),
                    WS_POPUP,
                    l,
                    t,
                    r - l,
                    b - t,
                    None,
                    None,
                    Some(class.0),
                    None,
                )
                .ok()?,
            );
            SetLayeredWindowAttributes(panel.0, COLORREF(0), 255, LWA_ALPHA).ok()?;
            let result = SetWindowDisplayAffinity(panel.0, WDA_EXCLUDEFROMCAPTURE);
            #[cfg(test)]
            eprintln!("display affinity result: {result:?}");
            result.ok()?;
            panel.excluded().then_some(panel)
        }
    }
    fn excluded(&self) -> bool {
        unsafe {
            let mut affinity = 0;
            GetWindowDisplayAffinity(self.0, &mut affinity).is_ok()
                && affinity == WDA_EXCLUDEFROMCAPTURE.0
        }
    }
    fn intact(&self, expected: Bounds) -> bool {
        unsafe {
            let mut rect = RECT::default();
            GetWindowRect(self.0, &mut rect).is_ok()
                && (rect.left, rect.top, rect.right, rect.bottom) == expected
                && IsWindowVisible(self.0).as_bool()
                && !IsIconic(self.0).as_bool()
                && GetWindowLongW(self.0, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
                && self.excluded()
        }
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revocation_closes_the_worker_channel_without_renewing_it() {
        let p = controller();
        let mut paused = p.clone();
        paused["preview_input_paused"] = true.into();
        let mut other = p.clone();
        other["peer_id"] = "new".into();
        for peers in [
            vec![],
            vec![paused],
            vec![other],
            vec![p.clone(), p.clone()],
        ] {
            let (tx, beats) = mpsc::channel();
            let (report, rx) = mpsc::channel();
            let mut curtain = Curtain {
                running: Some(Running {
                    owner: owner(std::slice::from_ref(&p)).unwrap(),
                    tx,
                    rx,
                    visible: false,
                }),
                failure: None,
            };
            report.send(Ok(true)).unwrap();
            assert!(curtain.refresh(std::slice::from_ref(&p)));
            assert_eq!(curtain.note(), Some(ACTIVE));
            assert!(beats.try_recv().is_ok());
            assert!(curtain.refresh(&peers));
            assert_eq!(beats.try_recv(), Err(TryRecvError::Disconnected));
            assert_eq!(curtain.note(), None);
        }
    }

    #[test]
    #[ignore = "requires a Windows desktop with a compositor"]
    fn hidden_panel_can_be_prepared_and_released_twice() {
        assert!(monitors().is_some());
        for _ in 0..2 {
            let class = Class::register().expect("register window");
            let panel = Panel::prepare(&class, (0, 0, 96, 96)).expect("configure hidden panel");
            assert!(panel.excluded());
            assert!(!unsafe { IsWindowVisible(panel.0) }.as_bool());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Request(Owner, u64);
impl Request {
    fn read(peers: &[Value]) -> Option<Self> {
        let owner = owner(peers)?;
        let ticket = peers[0]["curtain_request"].as_u64()?;
        (1..=u32::MAX as u64)
            .contains(&ticket)
            .then_some(Self(owner, ticket))
    }
    fn reply(&self, state: &str) -> Value {
        let Owner(id, peer) = &self.0;
        serde_json::json!({"op":"curtain_reply","id":id,"peer":peer,"ticket":self.1,"state":state})
    }
}

// The native worker starts only after the engine has revalidated the exact request.
#[derive(Default)]
pub(crate) struct Host {
    panel: Curtain,
    accepted: Option<Request>,
    guarding: bool,
}

impl Host {
    pub(crate) fn available(&self, peers: &[Value]) -> bool {
        self.panel.available(peers)
    }
    pub(crate) fn label(&self) -> &'static str {
        self.panel.label()
    }
    pub(crate) fn note(&self) -> Option<&'static str> {
        if self.accepted.is_some() && self.panel.running.as_ref().is_some_and(|r| !r.visible) {
            return Some("正在开启隐私屏，按 Ctrl + Alt + Shift + P 可退出");
        }
        self.panel.note()
    }
    fn finish(&mut self, state: &str, send: &mut impl FnMut(Value) -> bool) {
        self.panel.running = None;
        if let Some(req) = self.accepted.take() {
            send(req.reply(state));
        }
        self.release(send);
    }
    fn release(&mut self, send: &mut impl FnMut(Value) -> bool) {
        if std::mem::take(&mut self.guarding) {
            send(serde_json::json!({"op":"curtain_guard","enable":false}));
        }
    }
    pub(crate) fn local_toggle(&mut self, peers: &[Value], mut send: impl FnMut(Value) -> bool) {
        if self.panel.running.is_some() {
            self.finish("closed", &mut send);
            return;
        }
        if owner(peers).is_none() || Request::read(peers).is_some() { return; }
        if !send(serde_json::json!({"op":"curtain_guard","enable":true})) {
            self.panel.failure = Some("请让对方停止操作片刻，再由本机确认");
            return;
        }
        self.guarding = true;
        self.panel.start(peers, false);
        if self.panel.running.is_none() {
            self.finish("failed", &mut send);
        }
    }
    pub(crate) fn refresh(&mut self, peers: &[Value], trusted: bool, send: impl FnMut(Value) -> bool) -> bool {
        self.refresh_with(peers, trusted, send, |panel| panel.start(peers, true))
    }

    fn refresh_with(&mut self, peers: &[Value], trusted: bool, mut send: impl FnMut(Value) -> bool,
                    start: impl FnOnce(&mut Curtain)) -> bool {
        let request = Request::read(peers);
        if self.accepted.is_some() && (!trusted || self.accepted != request) {
            self.finish("closed", &mut send);
            return true;
        }
        if self.accepted.is_none() {
            if let Some(r) = request {
                // Never replace a local curtain or take over another session.
                if !trusted || self.panel.running.is_some() {
                    send(r.reply("denied"));
                } else {
                    if !send(r.reply("confirm")) { return false; }
                    self.accepted = Some(r);
                    start(&mut self.panel);
                    if self.panel.running.is_none() {
                        self.finish("failed", &mut send);
                        return true;
                    }
                }
            }
        }
        let was_visible = self.panel.running.as_ref().is_some_and(|r| r.visible);
        let changed = self.panel.refresh(peers);
        if self.panel.running.is_none() {
            let end = if self.panel.failure.is_some() {
                "failed"
            } else {
                "closed"
            };
            self.finish(end, &mut send);
        } else if !was_visible && self.panel.running.as_ref().is_some_and(|r| r.visible) {
            self.release(&mut send);
            if self
                .accepted
                .as_ref()
                .is_some_and(|r| !send(r.reply("active")))
            {
                self.finish("closed", &mut send);
            }
        }
        changed
    }
}

#[cfg(test)]
mod request_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn remote_start_needs_account_and_current_ticket_then_stops_on_revocation() {
        let mut host = Host::default();
        let mut p = controller();
        p["curtain_request"] = 9.into();
        let peers = [p];
        host.refresh_with(&peers, false, |m| {
            assert_eq!(m["state"], "denied"); true
        }, |_| panic!("untrusted peer"));
        host.refresh_with(&peers, true, |m| {
            assert_eq!(m["state"], "confirm"); false
        }, |_| panic!("stale ticket"));
        assert!(host.accepted.is_none());
        let (tx, beats) = mpsc::channel();
        let (report, rx) = mpsc::channel();
        let mut sent = vec![];
        host.refresh_with(&peers, true, |m| {sent.push(m);true}, |panel| {
            panel.running = Some(Running {owner: owner(&peers).unwrap(), tx, rx, visible:false});
        });
        assert_eq!(sent,[json!({"op":"curtain_reply","id":74,"peer":"a","ticket":9,"state":"confirm"})]);
        assert!(beats.try_recv().is_ok());
        report.send(Ok(true)).unwrap();
        host.refresh(&peers,true,|m|{sent.push(m);true});
        assert_eq!(sent[1]["state"],"active");
        host.refresh(&peers,true,|_|panic!("duplicate ack"));
        host.refresh(&peers,false,|m|{sent.push(m);true});
        assert_eq!(sent[2]["state"],"closed");
        assert!(host.panel.running.is_none() && host.accepted.is_none());
    }

    #[test]
    fn active_ack_requires_visible_worker_and_revocation_closes_it() {
        let mut p = controller();
        p["curtain_request"] = 42.into();
        let mut peers = [p];
        let (tx, beats) = mpsc::channel();
        let (report, rx) = mpsc::channel();
        let mut host = Host {
            accepted: Request::read(&peers),
            guarding: true,
            panel: Curtain {
                failure: None,
                running: Some(Running {
                    owner: owner(&peers).unwrap(),
                    tx,
                    rx,
                    visible: false,
                }),
            },
        };
        let mut log = vec![];
        host.refresh(&peers, true, |m| {
            log.push(m);
            true
        });
        assert!(log.is_empty());
        report.send(Ok(true)).unwrap();
        host.refresh(&peers, true, |m| {
            log.push(m);
            true
        });
        assert_eq!(log[0]["enable"], false);
        assert_eq!(log[1]["state"], "active");
        peers[0]["curtain_request"] = Value::Null;
        host.refresh(&peers, true, |m| {
            log.push(m);
            true
        });
        assert!(host.panel.running.is_none());
        assert_eq!(log[2]["state"], "closed");
        assert_eq!(beats.into_iter().count(), 2);
    }
}
