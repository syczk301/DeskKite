use super::{button, Desk, Page};
use dk_core::updates::DownloadProgress;
use gpui::{prelude::*, Context, Div};
use std::sync::Arc;

pub(super) enum InstallerStatus {
    Idle,
    Working { progress: Arc<DownloadProgress>, shown: u8, opening: bool },
    Ready(String),
    Failed(String),
}

impl InstallerStatus {
    pub(super) fn busy(&self) -> bool { matches!(self, Self::Working { .. }) }

    pub(super) fn refresh_progress(&mut self) -> bool {
        if let Self::Working { progress, shown, .. } = self {
            let value = progress.percent();
            if *shown != value { *shown = value; return true; }
        }
        false
    }
}

impl Desk {
    fn fetch_installer(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.checking_update || self.update_download.busy() { return; }
        let Some(asset) = self.update_result.as_ref().and_then(|r| r.as_ref().ok())
            .and_then(|v| v.installer.clone()) else { return; };
        let prior_notice = match &self.update_download { InstallerStatus::Ready(msg) => Some(msg.clone()), _ => None };
        let root = self.root.clone();
        let progress = Arc::new(DownloadProgress::default());
        self.update_download = InstallerStatus::Working { progress: progress.clone(), shown: 0, opening: open };
        cx.notify();
        let worker = progress.clone();
        let task = cx.background_executor().spawn(async move {
            if open { asset.prepare_open(&root, &worker) } else { asset.download(&root, &worker) }
                .and_then(|file| {
                    #[cfg(any(target_os = "macos", windows))]
                    let notice = asset.installer_notice(&file)?;
                    #[cfg(not(any(target_os = "macos", windows)))]
                    let notice = String::from("安装包已校验");
                    Ok((file, notice))
                })
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |desk, cx| {
                // A cancelled request may finish after a subsequent download has started.
                if !matches!(&desk.update_download, InstallerStatus::Working { progress: active, .. } if Arc::ptr_eq(active, &progress)) { return; }
                desk.update_download = match result {
                    Ok((file, notice)) => {
                        if open && prior_notice.as_ref() == Some(&notice) && desk.page == Page::Settings { cx.open_with_system(&file); }
                        InstallerStatus::Ready(notice)
                    }
                    Err(msg) => InstallerStatus::Failed(msg),
                };
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn installer_controls(&self, mut row: Div, cx: &mut Context<Self>) -> Div {
        match &self.update_download {
            InstallerStatus::Working { shown, opening, .. } => {
                row.child(if *opening { "正在复核安装包…".to_owned() } else { format!("正在下载 {shown}%") })
                    .child(button("取消", false, |s, _, cx| {
                        if let InstallerStatus::Working { progress, .. } = &s.update_download { progress.cancel(); }
                        s.update_download = InstallerStatus::Idle;
                        cx.notify();
                    }, cx))
            }
            InstallerStatus::Ready(notice) => row.child(notice.clone())
                .child(button("打开安装包", true, |s, _, c| s.fetch_installer(true, c), cx)),
            other => {
                let label = if let InstallerStatus::Failed(reason) = other {
                    row = row.child(reason.clone());
                    "重新下载"
                } else { "下载更新" };
                row.child(button(label, true, |s, _, c| s.fetch_installer(false, c), cx))
            }
        }
    }
}
