use super::*;
use std::net::IpAddr;

#[derive(Default)]
pub(super) struct LinkStats {
    pub open: bool,
    connected_at: Option<Instant>,
    pub seconds: u64,
    pub drawing: viewer_video::DrawingRate,
    pub route: String,
    attempt: Option<(ViewerRoute, Instant)>,
    setup: Option<String>,
    local: Option<IpAddr>,
    peer: Option<IpAddr>,
    reported: Option<IpAddr>,
    secure: bool,
    relayed: bool,
    deadline_probe: bool,
    received_bytes: Option<u64>,
    peer_fps_limit: Option<u32>,
    ping: Option<(Instant, u32, Option<u32>)>,
    video: Option<(Instant, Video)>,
}

#[derive(Default)]
struct Video {
    fps: Option<u32>,
    speed: Option<String>,
    probe_tenths: Option<u32>,
    codec: Option<String>,
    capture: Option<String>,
    encode: Option<&'static str>,
    decode: Option<&'static str>,
    delay: Option<String>,
}

fn number(v: &Value) -> Option<u32> {
    v.as_str()
        .and_then(|s| s.parse().ok())
        .or_else(|| v.as_u64()?.try_into().ok())
}
fn tag(v: &Value) -> Option<String> {
    let s = v.as_str()?.trim();
    (!s.is_empty() && s != "null" && s.len() <= 42 && !s.chars().any(char::is_control))
        .then(|| s.to_string())
}
fn ip(v: &Value) -> Option<IpAddr> {
    v.as_str()?
        .parse()
        .ok()
        .map(|addr: IpAddr| addr.to_canonical())
        .filter(|addr| !addr.is_unspecified() && !addr.is_loopback() && !addr.is_multicast()
            && !matches!(addr, IpAddr::V4(v) if v.is_broadcast()))
}
fn backend(v: &Value) -> Option<&'static str> {
    match v.as_str()? {
        "hardware" => Some("硬件"),
        "software" => Some("软件"),
        _ => None,
    }
}
fn object(v: &Value) -> Value {
    serde_json::from_str(v.as_str().unwrap_or("")).unwrap_or_default()
}
fn payload_size(bytes: u64) -> String {
    for (unit, scale) in [("GiB", 1u64 << 30), ("MiB", 1 << 20), ("KiB", 1 << 10)] {
        if bytes >= scale {
            return format!("{:.2} {unit}", bytes as f64 / scale as f64);
        }
    }
    format!("{bytes} B")
}

fn rate(kbps: u32) -> String {
    format!("{:.2} Mbps", kbps as f64 / 1000.)
}

impl LinkStats {
    pub fn connecting(route: ViewerRoute, start: Instant) -> Self {
        Self { attempt: Some((route, start)), ..Default::default() }
    }
    pub fn connected(&mut self, msg: &Value, now: Instant) {
        // Only the engine's report establishes the actual path. An explicit
        // relay request is a preference and expires with this attempt.
        let setup = self.attempt.take().and_then(|(policy, start)| {
            let mode = match policy {
                ViewerRoute::Automatic => "自动",
                ViewerRoute::RelayOnce => "指定中继",
            };
            let elapsed = now.checked_duration_since(start)?;
            Some(format!("{mode} · {:.2} 秒", elapsed.as_secs_f64()))
        });
        *self = Self { setup, connected_at: Some(now), ..Self::default() };
        let flag = |value: &Value| value.as_bool().or_else(|| value.as_str()?.parse::<bool>().ok());
        let secure = match flag(&msg["secure"]) {
            Some(true) => "加密",
            Some(false) => "未加密",
            _ => "",
        };
        let route = match flag(&msg["direct"]) {
            Some(true) => "直连",
            Some(false) => "中继",
            _ => "连接",
        };
        self.route = format!("{secure}{route}");
        if let Some(kind) = tag(&msg["stream_type"]) {
            self.route.push_str(" · ");
            self.route.push_str(&kind);
        }
        self.local = ip(&msg["local_ip"]);
        self.secure = flag(&msg["secure"]) == Some(true);
        self.relayed = flag(&msg["direct"]) == Some(false);
        if !self.relayed {
            self.peer = ip(&msg["peer_ip"]);
        }
    }
    pub fn peer_info(&mut self, msg: &Value) {
        // A relay's socket address is never a host address. Keep the authenticated
        // host's own interface separate from any directly observed route.
        self.peer_fps_limit = number(&object(&msg["platform_additions"])["max_custom_fps"])
            .filter(|n| (1..=1000).contains(n));
        if self.secure {
            self.reported = ip(&object(&msg["platform_additions"])["deskkite_peer_ip"]);
        }
    }
    pub fn reset_samples(&mut self) {
        self.video = None;
        self.ping = None;
        self.drawing = Default::default();
    }
    // Ping and video messages are independent. Empty fields on one stream
    // must not discard the last valid reading on the other stream.
    pub fn sample(&mut self, msg: &Value, index: usize, now: Instant) {
        if let Some(delay) = number(&msg["delay"]) {
            self.ping = Some((
                now,
                delay,
                number(&msg["target_bitrate"]).filter(|v| *v > 0),
            ));
        }
        let route = object(&msg["route_diagnostics"]);
        if let Some(total) = route["received_bytes"].as_u64() {
            self.received_bytes = Some(self.received_bytes.unwrap_or(0).max(total));
        }
        let Some(raw) = msg["speed"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        let key = index.to_string();
        let fps = object(&msg["fps"]);
        let local = &object(&msg["display_diagnostics"])[&key];
        let host = &object(&msg["host_display_diagnostics"])[&key];
        if let Some(addr) = ip(&route["local"]) {
            self.local = Some(addr)
        }
        if !self.relayed {
            if let Some(addr) = ip(&route["remote"]) {
                self.peer = Some(addr)
            }
        }
        if route.get("timeout_tenths").is_some() {
            self.deadline_probe = true;
        } else if route.get("loss_tenths").is_some() {
            self.deadline_probe = false;
        }
        let probe = if self.deadline_probe { "timeout_tenths" } else { "loss_tenths" };
        let video = Video {
            fps: number(&fps[&key]).or_else(|| number(&fps)),
            speed: raw
                .strip_suffix("kB/s")
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|x| x.is_finite() && (0.0..=1.0e10).contains(x))
                .map(|k| format!("{:.2} Mbps", k * 8192. / 1_000_000.)),
            probe_tenths: number(&route[probe]).filter(|n| *n <= 1000),
            codec: tag(&msg["codec_format"]),
            capture: tag(&host["capture"]),
            encode: backend(&host["encoder"]),
            decode: backend(&local["decoder"]),
            delay: local["decode_ms"]
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.)
                .map(|ms| format!("{ms:.1} ms")),
        };
        self.video = Some((now, video));
    }
    pub fn expire(&mut self, now: Instant) -> bool {
        let seconds = self.connected_at.map_or(0, |at| now.saturating_duration_since(at).as_secs());
        let tick = self.seconds != seconds;
        self.seconds = seconds;
        let expired_video = self
            .video
            .as_ref()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) > Duration::from_secs(4));
        let expired_ping = self
            .ping
            .is_some_and(|(at, _, _)| now.saturating_duration_since(at) > Duration::from_secs(10));
        if expired_video {
            self.video = None
        }
        if expired_ping {
            self.ping = None
        }
        let changed = self.drawing.advance(now);
        tick || expired_video || expired_ping || (changed && self.open)
    }
    pub fn is_empty(&self) -> bool {
        self.video.as_ref().and_then(|(_, v)| v.fps).is_none()
    }
    pub fn latency_ms(&self) -> Option<u32> {self.ping.map(|(_,ms,_)|ms)}
    pub fn current_bitrate(&self) -> &str {
        self.video.as_ref().and_then(|(_, v)| v.speed.as_deref()).unwrap_or("—")
    }
    pub fn current_fps(&self) -> String {
        self.video.as_ref().and_then(|(_, v)| v.fps)
            .map(|fps| format!("{fps} FPS")).unwrap_or_else(|| "—".into())
    }
    pub fn frame_limit(&self, requested: u32) -> String {
        match (requested, self.peer_fps_limit) {
            (0, Some(max)) => format!("自动 · 设备最高 {max} FPS"),
            (0, None) => "自动".into(),
            (n, Some(max)) if max < n => format!("请求 {n} · 设备最高 {max} FPS"),
            (n, _) => format!("{n} FPS"),
        }
    }
    pub fn matching_preset(&self) -> Option<u32> {
        let kbps = self.ping?.2?;
        // Encoding targets are quantized. Never infer a setting from receive throughput.
        [8_u32,15,20,30].into_iter().find(|n| kbps.abs_diff(n*1000) <= 750)
    }
    pub fn encoder_target(&self) -> Option<String> {
        self.ping.and_then(|(_, _, kbps)| kbps.map(rate))
    }
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some((_, delay, _)) = self.ping {
            parts.push(format!("{delay} ms"))
        }
        if let Some((_, v)) = &self.video {
            if let Some(codec) = &v.codec {
                parts.push(match v.decode {
                    Some(kind) => format!("{codec} {kind}解码"),
                    None => codec.clone(),
                });
            }
            if let Some(fps) = v.fps {
                parts.push(format!("{fps} FPS"))
            }
            if let Some(speed) = &v.speed {
                parts.push(speed.clone())
            }
        }
        parts.join("  ·  ")
    }
    pub fn rows(&self, screen: usize, dims: (u32, u32)) -> [(String, Option<String>); 15] {
        let empty = Video::default();
        let v = self.video.as_ref().map(|(_, v)| v).unwrap_or(&empty);
        [
            (
                "网络延时".into(),
                self.ping.map(|(_, ms, _)| format!("{ms} ms")),
            ),
            (
                if self.deadline_probe { "探测超时率" } else { "探测丢包率" }.into(),
                v.probe_tenths.map(|n| format!("{}.{}%", n / 10, n % 10)),
            ),
            ("当前接收码率".into(), v.speed.clone()),
            ("本次接收量".into(), self.received_bytes.map(payload_size)),
            (
                "编码目标".into(),
                self.encoder_target(),
            ),
            ("控制端 IP".into(), self.local.map(|addr| addr.to_string())),
            (
                if self.peer.is_none() && self.reported.is_some() { "被控端本机 IP" } else { "被控端 IP" }.into(),
                self.peer.or(self.reported).map(|addr| addr.to_string()),
            ),
            (
                format!("显示屏 {}", screen + 1),
                (dims.0 > 0 && dims.1 > 0).then(|| format!("{} × {}", dims.0, dims.1)),
            ),
            ("解码帧率".into(), v.fps.map(|n| format!("{n} FPS"))),
            ("视频编码".into(), v.codec.clone()),
            ("接收至解码".into(), v.delay.clone()),
            (
                "编码 / 解码".into(),
                (v.encode.is_some() || v.decode.is_some())
                    .then(|| format!("{} / {}", v.encode.unwrap_or("—"), v.decode.unwrap_or("—"))),
            ),
            ("采集方式".into(), v.capture.clone()),
            ("本机绘制帧率".into(), self.drawing.fps().map(|n| format!("{n} FPS"))),
            ("最长画面停留".into(), self.drawing.longest_hold_ms().map(|ms| format!("{ms:.1} ms"))),
        ]
    }
    pub fn panel(&self, screen: usize, dims: (u32, u32), from_menu: bool, c: &Context<Desk>, palette: Palette) -> Stateful<Div> {
        let muted = rgb(palette.muted);
        let mut body = div()
            .flex()
            .flex_col()
            .w_full()
            .p_5()
            .rounded_xl()
            .bg(rgb(palette.paper))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("连接统计"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_sm()
                            .text_color(muted)
                            .child(self.route.clone()),
                    )
                    .child(button(
                        if from_menu { "返回控制中心" } else { "关闭统计" },
                        false,
                        |s, _, _| s.stats.open = false,
                        c,
                    )),
            );
        let rows = self.rows(screen, dims);
        let (network, picture) = rows.split_at(7);
        let mut network = network.to_vec();
        network.push(("选路与耗时".into(), self.setup.clone()));
        for (section, fields) in [("网络", network.as_slice()), ("画面", picture)] {
            body = body.child(
                div()
                    .mt_3()
                    .mb_1()
                    .text_sm()
                    .text_color(rgb(palette.accent))
                    .child(section),
            );
            for pair in fields.chunks(2) {
                let mut line = div()
                    .flex()
                    .gap_5()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(palette.line));
                for (label, value) in pair.iter().cloned() {
                    line = line.child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(88.))
                                    .flex_shrink_0()
                                    .text_color(muted)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_right()
                                    .child(value.unwrap_or_else(|| "—".into())),
                            ),
                    );
                }
                body = body.child(line);
            }
        }
        div()
            .id("link-statistics")
            .w_full().occlude().rounded_xl().shadow_lg().border_1().border_color(rgb(palette.line))
            .max_w_full()
            .overflow_y_scroll()
            .max_h_full()
            .text_size(px(14.))
            .child(
                body.child(
                    div()
                        .mt_3()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child("建连耗时从发起连接算到传输通道就绪，不含等待首帧的时间。最长画面停留显示本次采样中本机连续未绘制新帧的最长时间，静止桌面也计入。本次接收量统计此连接收到的应用数据。云服务商另按公网用量计费。— 表示暂无有效采样。WebRTC 显示探测丢包率。可靠连接显示 2 秒内未收到回复的探测占比，含排队和重传时间。被控端本机 IP 由对方报告，可能是内网地址。"),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    #[::core::prelude::v1::test]
    fn current_receive_rate_is_not_the_target_or_frame_limit() {
        let mut s=LinkStats::default();
        let t=Instant::now();
        s.peer_info(&json!({"platform_additions":r#"{"max_custom_fps":160}"#}));
        s.sample(&json!({"delay":"12","target_bitrate":"20000","speed":"1000kB/s","fps":"47"}),0,t);
        assert_eq!(s.current_bitrate(),"8.19 Mbps");
        assert_eq!(s.matching_preset(),Some(20));
        s.sample(&json!({"delay":"12","target_bitrate":"30520"}),0,t);
        assert_eq!(s.matching_preset(),Some(30));
        s.sample(&json!({"delay":"12","target_bitrate":"20000"}),0,t);
        assert_eq!(s.encoder_target().as_deref(),Some("20.00 Mbps"));
        assert_eq!(s.current_fps(),"47 FPS");
        assert_eq!(s.frame_limit(120),"120 FPS");
        assert!(s.frame_limit(0).contains("160 FPS"));
        s.expire(t+Duration::from_secs(5));
        assert_eq!(s.current_bitrate(),"—");
        assert_eq!(s.current_fps(),"—");
        assert_eq!(s.frame_limit(120),"120 FPS");
    }
    use super::*;

    fn video() -> Value {
        json!({"speed":"1024.00kB/s","fps":"{\"0\":1,\"1\":97}","codec_format":"H265",
            "delay":"","target_bitrate":"",
            "display_diagnostics":"{\"0\":{\"decoder\":\"software\"},\"1\":{\"decoder\":\"hardware\",\"decode_ms\":2.5}}",
            "host_display_diagnostics":"{\"1\":{\"encoder\":\"hardware\",\"capture\":\"DXGI\"}}",
            "route_diagnostics":"{\"received_bytes\":1536,\"remote\":\"192.0.2.7\",\"local\":\"2001:db8::3\",\"loss_tenths\":13}"})
    }
    #[::core::prelude::v1::test]
    fn independent_expiration_and_zero_latency() {
        let at = Instant::now();
        let mut s = LinkStats::default();
        s.sample(&video(), 1, at);
        s.sample(
            &json!({"delay":"0","target_bitrate":"15000","fps":"null","speed":""}),
            1,
            at,
        );
        let rows = s.rows(1, (3840, 2160));
        let (network_and_decoder, drawing) = rows.split_at(13);
        assert_eq!(drawing, &[("本机绘制帧率".into(), None), ("最长画面停留".into(), None)]);
        let fields: Vec<_> = network_and_decoder.iter().map(|(_, v)| v.as_deref().unwrap()).collect();
        assert_eq!(
            fields,
            [
                "0 ms",
                "1.3%",
                "8.39 Mbps",
                "1.50 KiB",
                "15.00 Mbps",
                "2001:db8::3",
                "192.0.2.7",
                "3840 × 2160",
                "97 FPS",
                "H265",
                "2.5 ms",
                "硬件 / 硬件",
                "DXGI"
            ]
        );
        assert!(!s.expire(at + Duration::from_secs(4)));
        assert!(s.expire(at + Duration::from_secs(5)));
        assert_eq!(s.summary(), "0 ms");
        assert!(s.expire(at + Duration::from_secs(11)));
        assert!(s.summary().is_empty());
        assert!(!s.expire(at + Duration::from_secs(12)));
    }
    #[::core::prelude::v1::test]
    fn no_stale_monitor_or_route_after_switch_and_reconnect() {
        let mut s = LinkStats::default();
        let at = Instant::now();
        s.sample(&json!({"delay":"6","target_bitrate":"30000"}), 1, at);
        s.sample(&video(), 1, at);
        assert!(s.summary().contains("6 ms"));
        assert_eq!(s.encoder_target().as_deref(), Some("30.00 Mbps"));
        s.reset_samples();
        assert!(s.encoder_target().is_none());
        assert!(s.summary().is_empty());
        s.sample(&video(), 0, at);
        let rows = s.rows(0, (1920, 1080));
        assert_eq!(rows[8].1.as_deref(), Some("1 FPS"));
        assert_eq!(rows[11].1.as_deref(), Some("— / 软件"));
        assert!(rows[12].1.is_none());
        s.connected(&json!({"direct":"false","secure":"true","stream_type":"TCP"}), at);
        assert_eq!(s.route, "加密中继 · TCP");
        assert!(s.rows(0, (0, 0)).iter().all(|(_, value)| value.is_none()));
    }
    #[::core::prelude::v1::test]
    fn setup_policy_is_separate_from_reported_route_and_reset_per_attempt() {
        let at = Instant::now();
        let mut stats = LinkStats::connecting(ViewerRoute::Automatic, at);
        stats.connected(&json!({"direct":false,"secure":true}), at + Duration::from_millis(3719));
        stats.reset_samples();
        assert_eq!(stats.setup.as_deref(), Some("自动 · 3.72 秒"));
        assert_eq!(stats.route, "加密中继");
        stats = LinkStats::connecting(ViewerRoute::RelayOnce, at);
        assert!(stats.setup.is_none() && stats.route.is_empty());
        stats.connected(&json!({"direct":"invalid"}), at + Duration::from_millis(250));
        assert_eq!(stats.setup.as_deref(), Some("指定中继 · 0.25 秒"));
        assert_eq!(stats.route, "连接");
        stats.connected(&json!({"direct":"true"}), at);
        assert!(stats.setup.is_none());
        assert_eq!(stats.route, "直连");
    }
    #[::core::prelude::v1::test]
    fn lifetime_bytes_survive_display_switch_and_skip_missing_samples() {
        let at = Instant::now();
        let mut stats = LinkStats::default();
        for (input, expected) in [("null", None), ("0", Some("0 B")), ("4294967296", Some("4.00 GiB")),
                                  ("12", Some("4.00 GiB")), ("-1", Some("4.00 GiB"))] {
            stats.sample(&json!({"route_diagnostics":format!("{{\"received_bytes\":{input}}}")}), 0, at);
            stats.reset_samples();
            assert_eq!(stats.rows(1, (0, 0))[3].1.as_deref(), expected);
        }
        stats.connected(&json!({}), at);
        assert_eq!(stats.received_bytes, None);
    }
    #[::core::prelude::v1::test]
    fn reported_host_is_distinct_from_relay_and_direct_addresses() {
        let now = Instant::now();
        let mut stats = LinkStats::default();
        let hello = |ip: &str| json!({"platform_additions":json!({"deskkite_peer_ip":ip}).to_string()});
        let ready = |direct: bool, secure: bool| json!({"direct":direct,"secure":secure,"peer_ip":"192.0.2.4"});
        stats.connected(&ready(false, true), now);
        for invalid in ["127.0.0.1","::ffff:127.0.0.1","::","224.0.0.2","255.255.255.255","bad.host","192.0.2.1:80"] {
            stats.peer_info(&hello(invalid));
            assert_eq!(stats.rows(0,(0,0))[6].1, None);
        }
        stats.peer_info(&hello("10.1.2.3"));
        let sample = |v: Value| json!({"speed":"0kB/s","route_diagnostics":json!({
            "timeout_tenths":v,"remote":"192.0.2.4"}).to_string()});
        stats.sample(&sample(Value::Null),0,now);
        assert_eq!(stats.rows(0,(0,0))[1],("探测超时率".into(), None));
        stats.sample(&sample(json!(125)),0,now);
        assert_eq!(stats.rows(0,(0,0))[1].1.as_deref(), Some("12.5%"));
        stats.reset_samples();
        assert_eq!(stats.rows(0,(0,0))[1],("探测超时率".into(), None));
        assert_eq!(stats.rows(0,(0,0))[6],("被控端本机 IP".into(),Some("10.1.2.3".into())));
        stats.connected(&ready(false,false),now);
        stats.peer_info(&hello("10.1.2.3"));
        assert_eq!(stats.rows(0,(0,0))[6].1,None);
        stats.connected(&ready(true,true),now);
        stats.peer_info(&hello("10.1.2.3"));
        assert_eq!(stats.rows(0,(0,0))[6],("被控端 IP".into(), Some("192.0.2.4".into())));
        stats.sample(&video(),1,now);
        assert_eq!(stats.rows(1,(0,0))[1],("探测丢包率".into(), Some("1.3%".into())));
    }
    #[::core::prelude::v1::test]
    fn invalid_fields_are_not_measurements() {
        let mut s = LinkStats::default();
        s.sample(&json!({"delay":"-1","speed":"NaNkB/s","fps":"{","route_diagnostics":"{\"loss_tenths\":1001,\"remote\":\"bad\"}","codec_format":"null"}),0,Instant::now());
        assert!(s.rows(0, (0, 0)).iter().all(|(_, value)| value.is_none()));
        s.sample(
            &json!({"speed":"0kB/s","fps":"0","route_diagnostics":"{\"loss_tenths\":0}"}),
            0,
            Instant::now(),
        );
        let rows = s.rows(0, (0, 0));
        assert_eq!(rows[8].1.as_deref(), Some("0 FPS"));
        assert_eq!(rows[1].1.as_deref(), Some("0.0%"));
        assert_eq!(rows[2].1.as_deref(), Some("0.00 Mbps"));
    }
}
