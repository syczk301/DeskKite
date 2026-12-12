//! Keep the engine and the system credential store closed until an identity is available.
use super::{open_desktop, Palette};
use dk_core::{Identity, IdentityRecovery};
use gpui::{prelude::*, *};
use std::path::PathBuf;

struct Recovery {
    root: Option<PathBuf>,
    snapshot: Option<IdentityRecovery>,
    confirm: bool,
    notice: &'static str,
}

pub(super) fn begin(root: Option<PathBuf>, cx: &mut App) {
    if let Some(dir) = &root {
        if let Ok(id) = Identity::load(dir) {
            if !open_desktop(dir.clone(), id, cx) {
                cx.quit();
            }
            return;
        }
    }
    let snapshot = root
        .as_deref()
        .and_then(|dir| IdentityRecovery::inspect(dir).ok());
    let bounds = Bounds::centered(None, size(px(580.), px(370.)), cx);
    let result = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(540.), px(350.))),
            titlebar: Some(TitlebarOptions {
                title: Some("DeskKite · 设备身份".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        |_, cx| {
            cx.new(|_| Recovery {
                root,
                snapshot,
                confirm: false,
                notice: "",
            })
        },
    );
    if result.is_ok() {
        cx.activate(true)
    } else {
        cx.quit()
    }
}

impl Recovery {
    fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = &self.root else { return };
        self.confirm = false;
        if let Ok(id) = Identity::load(root) {
            self.continue_with(id, window, cx);
        } else {
            self.snapshot = IdentityRecovery::inspect(root).ok();
            self.notice = "仍无法读取设备身份。请检查文件或选择下方的恢复操作。";
        }
    }

    fn continue_with(&mut self, id: Identity, window: &mut Window, cx: &mut Context<Self>) {
        self.snapshot = None;
        self.confirm = false;
        if let Some(root) = self.root.clone() {
            if open_desktop(root, id, cx) {
                window.remove_window();
                return;
            }
        }
        self.notice = "已读取设备身份，但无法打开主窗口。请重新启动 DeskKite。";
    }

    fn repair(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.confirm {
            self.confirm = true;
            self.notice = "";
            return;
        }
        self.confirm = false;
        let Some(plan) = self.snapshot.take() else {
            return;
        };
        match plan.apply() {
            Ok(id) => self.continue_with(id, window, cx),
            Err(_) => self.notice = "文件已变化或无法写入。请先检查配置文件夹，再点「重试」。",
        }
    }

    fn action(
        label: &'static str,
        primary: bool,
        cx: &Context<Self>,
        callback: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        div()
            .id(label)
            .flex()
            .items_center()
            .justify_center()
            .h(px(36.))
            .px_4()
            .rounded_lg()
            .cursor_pointer()
            .text_size(px(14.))
            .bg(if primary {
                rgb(0x2461cd)
            } else {
                rgba(0x8090a018)
            })
            .when(primary, |el| el.text_color(white()))
            .hover(move |el| {
                el.bg(if primary {
                    rgb(0x154da8)
                } else {
                    rgba(0x8090a039)
                })
            })
            .child(label)
            .on_click(cx.listener(move |s, _: &ClickEvent, w, c| {
                callback(s, w, c);
                c.notify();
            }))
    }
}

impl Render for Recovery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::resolve(0, window.appearance());
        let backup = self.snapshot.as_ref().and_then(IdentityRecovery::backup_id);
        let (heading, detail) = match (self.root.is_some(), self.snapshot.is_some(), &backup, self.confirm) {
            (false, ..) => ("找不到个人配置目录", "请检查系统用户目录设置，然后重新启动 DeskKite。".into()),
            (_, _, Some(id), true) => ("确认恢复原设备？", format!("将使用本机备份恢复设备 ID {id}，并保留损坏的文件。恢复后会尝试继续登录。")),
            (_, true, None, true) => ("确认创建新设备身份？", "设备 ID 将改变，原有文件会单独保存。需要重新登录，账号中的旧设备记录将保留。".into()),
            (_, _, Some(id), false) => ("无法读取设备身份", format!("找到设备 ID {id} 的本机备份。可以从备份恢复，也可以自行修复 identity.json 后重试。")),
            (_, true, None, false) => ("设备身份文件已损坏", "没有可用的本机备份。若有原始 identity.json，请先放回配置文件夹并重试。也可以创建新身份。".into()),
            _ => ("无法访问设备身份", "请检查配置文件夹的读写权限，确认身份文件不是链接，且没有其他 DeskKite 进程 正在更改它。".into()),
        };
        let mut actions = div().flex().items_center().gap_2().justify_end();
        if self.confirm {
            actions = actions.child(Self::action("取消", false, cx, |s, _, _| {
                s.confirm = false
            }));
        } else if self.root.is_some() {
            actions = actions
                .child(Self::action(
                    "查看配置文件夹",
                    false,
                    cx,
                    |s, _, c| {
                        if let Some(root) = &s.root {
                            c.reveal_path(root);
                        }
                    },
                ))
                .child(Self::action(
                    "重试",
                    self.snapshot.is_none(),
                    cx,
                    Self::retry,
                ));
        } else {
            actions = actions.child(Self::action("退出", false, cx, |_, w, _| {
                w.remove_window()
            }));
        }
        if self.snapshot.is_some() {
            let label = match (backup.is_some(), self.confirm) {
                (true, false) => "从备份恢复",
                (true, true) => "确认恢复",
                (false, false) => "创建新身份",
                (false, true) => "确认创建",
            };
            actions = actions.child(Self::action(label, true, cx, Self::repair));
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .p_8()
            .gap_4()
            .bg(rgb(colors.paper))
            .text_color(rgb(colors.ink))
            .text_size(px(14.))
            .child(
                div()
                    .text_color(rgb(colors.accent))
                    .child("DeskKite"),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(23.))
                    .child(heading),
            )
            .child(div().line_height(px(23.)).child(detail))
            .child(
                div()
                    .text_color(rgb(colors.muted))
                    .child("尚未读取登录凭据，也未启动远控服务。"),
            )
            .child(
                div()
                    .flex_1()
                    .text_color(rgb(colors.warning))
                    .child(self.notice),
            )
            .child(actions)
    }
}
