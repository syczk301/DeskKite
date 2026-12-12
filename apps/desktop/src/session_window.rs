//! Keep the display strip outside the video hit area, including in fullscreen.
use super::*;

pub(super) const BAR_HEIGHT: f32 = 42.;

pub(super) fn video_position(pos: Point<Pixels>, size: Size<Pixels>)
    -> Option<(Point<Pixels>, Size<Pixels>)> {
    let top = px(BAR_HEIGHT);
    if pos.y < top || size.height <= top { return None; }
    Some((point(pos.x, pos.y - top), gpui::size(size.width, size.height - top)))
}

// Keep one account, engine and input owner. The distinct root also keeps tray
// actions bound to the workspace regardless of which window is frontmost.
pub(super) struct RemoteWindow(Entity<Desk>);
impl Render for RemoteWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

impl Desk {
    pub(super) fn open_remote_window(&self, home: &Window, c: &mut Context<Self>) {
        let display_id = home.display(c).map(|d| d.id());
        let bounds = Bounds::centered(display_id, size(px(1060.),px(680.)), c);
        let desk = c.entity();
        c.defer(move |cx| {
            let state = desk.read(cx);
            if state.page != Page::Viewer || state.remote_window.is_some() { return; }
            let result = cx.open_window(WindowOptions {
                display_id,
                window_bounds: Some(WindowBounds::Maximized(bounds)),
                window_min_size: Some(size(px(760.),px(500.))),
                titlebar: Some(TitlebarOptions { title: Some("DeskKite · 远程桌面".into()), ..Default::default() }),
                ..Default::default()
            }, |w,cx| {
                let handle = w.window_handle();
                desk.update(cx, |s,c| {
                    s.remote_window=Some(handle);
                    #[cfg(target_os="macos")]
                    s.sync_mac_menus();
                    w.focus(&s.focus);
                    c.notify();
                });
                let weak = desk.downgrade();
                w.on_window_should_close(cx, move |w,cx| {
                    weak.update(cx, |s,c| s.close_remote_window(w,c)).unwrap_or(true)
                });
                cx.new(|c: &mut Context<RemoteWindow>| {
                    c.observe_window_activation(w, |root,w,c| {
                        if !w.is_window_active() {
                            root.0.update(c, |s,c| {
                                if s.remote_window != Some(w.window_handle()) {return;}
                                s.release_inputs();
                                if s.ime_field.is_some() {s.reset_editor(c);}
                                s.stop_auto("远控窗口已失焦，已停止交换");
                                c.notify();
                            });
                        }
                    }).detach();
                    RemoteWindow(desk.clone())
                })
            });
            if result.is_err() {
                desk.update(cx, |s,c| {
                    s.leave_viewer(c);
                    s.notice="无法打开远控窗口，已断开连接，请重试".into();
                });
            }
        });
    }

    pub(super) fn close_remote_window(&mut self, w:&mut Window,c:&mut Context<Self>) -> bool {
        if self.remote_window != Some(w.window_handle()) {return true;}
        if self.exit_prompt {return false;}
        self.request_disconnect(w,c);
        c.notify();
        // Removal runs once in leave_viewer, after the native callback returns.
        false
    }

    pub(super) fn session_home(&self, w:&Window,c:&Context<Self>) -> Div {
        let p=Palette::resolve(self.theme,w.appearance());
        let remote=self.remote_window.expect("active viewer");
        let name=self.peers.iter().find(|d| d.id==self.target)
            .map(|d| d.name.as_str()).filter(|s| !s.is_empty()).unwrap_or(&self.target);
        let status=if self.interrupted {"连接已中断"} else if self.frame.is_none() {"正在连接"}
            else if self.view {"正在观看"} else {"正在远程控制"};
        let mut page=column().size_full().bg(rgb(p.side)).text_color(rgb(p.ink)).p_6().gap_4()
            .child(row().gap_2().child(icon("monitor",21.,p.accent)).child(heading("DeskKite")));
        if self.host && !self.incoming.is_empty() { page=page.child(self.inbound(p,c)); }
        page.child(column().flex_1().items_center().justify_center().rounded_xl().border_1()
            .border_color(rgb(p.line)).bg(rgb(p.paper)).gap_3().px_6()
            .child(icon("monitor",44.,p.accent))
            .child(div().max_w_full().truncate().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
            .child(row().gap_2().child(dot(if self.interrupted {0xe9a335}else{0x14b889})).child(caption(status,p)))
            .child(row().gap_2().mt_3()
                .child(button("返回远控",true,move |_,_,c| {
                    c.defer(move |cx| { let _=remote.update(cx,|_,w,_| w.activate_window()); });
                },c))
                .child(button("断开连接",false,move |_,_,c| {
                        let desk=c.entity();
                        c.defer(move |cx| {let _=remote.update(cx,|_,w,cx|{
                            w.activate_window();
                            desk.update(cx,|s,c| {s.close_remote_window(w,c);});
                        });});

                },c))))
    }

    pub(super) fn restore_workspace_window(&mut self, w: &mut Window) {
        if !self.fullscreen_from_session {
            return;
        }
        // AppKit queues fullscreen. A quick cancellation may arrive before it
        // changes the window style, or while a transition is still animating.
        if let Some(started) = self.fullscreen_requested {
            let elapsed = started.elapsed();
            if (cfg!(target_os = "macos") && elapsed < Duration::from_millis(650))
                || (!w.is_fullscreen() && elapsed < Duration::from_secs(2))
            {
                w.request_animation_frame();
                return;
            }
        }
        self.fullscreen_from_session = false;
        self.fullscreen_requested = None;
        if w.is_fullscreen() {
            w.toggle_fullscreen();
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn pinned_toolbar_excludes_input_and_preserves_remote_edges() {
        let area = size(px(960.), px(540. + BAR_HEIGHT));
        let display = json!({"x":-1920,"y":10});
        let at = |x,y| {
            let (local,video) = video_position(point(px(x),px(y)),area)?;
            remote_point(local,video,(1920,1080),&display)
        };
        assert!(at(100., BAR_HEIGHT - 0.1).is_none());
        assert_eq!(at(0., BAR_HEIGHT),Some((-1920,10)));
        assert_eq!(at(480., BAR_HEIGHT+270.),Some((-960,550)));
        assert_eq!(at(959.9, BAR_HEIGHT+539.9),Some((-1,1089)));
    }
}
