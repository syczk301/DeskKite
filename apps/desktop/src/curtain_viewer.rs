use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(Default, PartialEq, Debug, Clone, Copy)]
enum Phase {
    #[default]
    Idle,
    Waiting, Confirm, Active, Cancelling, Closed, Failed, Denied, Unknown,
}

#[derive(Default)]
pub(super) struct Viewer {
    supported: bool,
    phase: Phase,
    deadline: Option<Instant>,
}

impl Viewer {
    pub fn idle(&self) -> bool { self.supported && self.phase==Phase::Idle }
    pub fn advertise(&mut self, peer: &Value) {
        let additions = peer["platform_additions"].as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        self.supported = peer["platform"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("windows"))
            && additions.is_some_and(|v| v["deskkite_curtain"] == 1);
        self.reset();
    }
    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
        self.deadline = None;
    }
    pub fn action(&self) -> Option<(&'static str, &'static str)> {
        use Phase::*;
        if !self.supported { return None; }
        Some(match self.phase {
            Waiting | Confirm => ("取消开启","cancel"),
            Active => ("关闭隐私屏","cancel"),
            Unknown => ("关闭隐私屏","cancel"),
            Cancelling => return None,
            _ => ("开启隐私屏","request"),
        })
    }
    pub fn note(&self) -> Option<&'static str> {
        use Phase::*;
        if !self.supported { return None; }
        Some(match self.phase {
            Idle => "仅遮挡远端实体屏幕，最长 10 分钟",
            Waiting => "正在连接远端隐私屏…",
            Confirm => "正在检查远端显示器…",
            Active => "隐私屏已开启，最长 10 分钟",
            Cancelling => "正在关闭隐私屏…",
            Closed => "隐私屏已关闭",
            Failed => "未能开启隐私屏，请在被控电脑上检查",
            Denied => "当前连接不符合条件或请求已过期",
            Unknown => "未收到最新状态，请在被控电脑上核对",
        })
    }
    pub fn submitted(&mut self, op:&str, ok:bool) {
        self.phase = match (op,ok) {
            ("request",true) => Phase::Waiting,
            ("cancel",true) => Phase::Cancelling,
            ("cancel",false) => Phase::Unknown,
            _ => Phase::Failed,
        };
        self.deadline=ok.then(|| Instant::now()+Duration::from_secs(if op=="request"{55}else{8}));
    }
    pub fn update(&mut self, state:&str) {
        use Phase::*;
        if !self.supported || !matches!(self.phase,Waiting|Confirm|Active|Cancelling|Unknown) {return}
        self.phase = match state {
            "confirm" if self.phase==Waiting => Confirm,
            "active" if matches!(self.phase,Waiting|Confirm) => Active,
            "closed" => Closed,
            "denied" => Denied,
            "failed" => Failed,
            _=>return,
        };
        self.deadline = match self.phase {
            Active => Some(Instant::now()+Duration::from_secs(605)),
            Confirm => Some(Instant::now()+Duration::from_secs(20)),
            _ => None,
        };
    }
    pub fn expire(&mut self, now:Instant)->bool {
        if self.deadline.is_some_and(|d|now>=d) {
            self.phase=Phase::Unknown;
            self.deadline=None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn requires_windows_capability_and_cannot_assume_success() {
        let mut v=Viewer::default();
        for (os,cap,yes) in [("Windows","{}",false),("Mac OS",r#"{"deskkite_curtain":1}"#,false),
            ("Windows",r#"{"deskkite_curtain":1}"#,true)] {
            v.advertise(&json!({"platform":os,"platform_additions":cap}));
            assert_eq!(v.action().is_some(),yes);
        }
        v.update("active");
        assert_eq!(v.phase,Phase::Idle);
        v.submitted("request",true);
        v.update("waiting");
        assert_eq!(v.phase,Phase::Waiting);
        v.update("confirm");
        assert_eq!(v.phase,Phase::Confirm);
        v.update("active");
        assert_eq!(v.phase,Phase::Active);
        v.submitted("cancel",true);
        v.update("active");
        assert_eq!(v.phase,Phase::Cancelling);
        v.update("closed");
        assert_eq!(v.phase,Phase::Closed);
        v.submitted("request",true);
        assert!(v.expire(Instant::now()+Duration::from_secs(56)));
        assert_eq!(v.phase,Phase::Unknown);
        v.reset();
        v.update("active");
        assert_eq!(v.phase,Phase::Idle);
    }
}
