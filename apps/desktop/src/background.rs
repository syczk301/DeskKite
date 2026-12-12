// Keep the original GPUI window, its directory heartbeat and its receiver alive.
// Only explicit Quit goes through request_exit and tears down the session.
use super::*;

impl Desk {
    pub(super) fn close_to_background(&mut self, w: &mut Window, c: &mut Context<Self>) -> bool {
        if self.exit_prompt {
            return false;
        }
        #[cfg(target_os = "macos")]
        if self.remote_window.is_some() {
            // hide() operates on the entire application, including the viewer.
            w.minimize_window();
            return false;
        }
        self.device_popup = None;
        self.conceal_password(c);
        self.release_inputs();
        self.stop_auto("窗口已隐藏，已停止交换");
        if self.ime_field.is_some() {
            self.reset_editor(c);
        }
        self.in_background = true;
        #[cfg(target_os = "macos")]
        c.hide();
        #[cfg(windows)]
        if !tray::hide() {
            w.minimize_window();
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        w.minimize_window();
        let _ = w;
        c.notify();
        false
    }

    pub(super) fn return_to_desktop(&mut self, c: &mut Context<Self>) {
        if !self.in_background {
            return;
        }
        self.in_background = false;
        #[cfg(windows)]
        tray::show();
        #[cfg(target_os = "macos")]
        c.activate(true);
        c.notify();
    }

    #[cfg(windows)]
    pub(super) fn handle_tray(&mut self, c: &mut Context<Self>) {
        tray::status(!self.incoming.is_empty());
        if tray::take_exit() {
            let id = c.entity_id();
            c.defer(move |cx| {
                for handle in cx.windows() {
                    if let Some(h) = handle.downcast::<Desk>() {
                        let _ = h.update(cx, |s, w, c| {
                            if c.entity_id() == id && s.request_exit(w, c) {
                                w.remove_window();
                            }
                        });
                        break;
                    }
                }
            });
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn reopen(cx: &mut App) {
    cx.activate(true);
    for window in cx.windows() {
        if window.downcast::<Desk>().is_some() {
            let _ = window.update(cx, |_, w, _| w.activate_window());
        }
    }
}

#[cfg(target_os="macos")]
impl Desk {
    pub(super) fn sync_mac_menus(&mut self) {
        let name = self.remote_window.map(|_| self.viewer_name());
        if let Some(menus) = &mut self.mac_menus { menus.update(name); }
    }
}

#[cfg(target_os="macos")]
#[allow(unexpected_cfgs)]
pub(super) mod mac {
    use super::*;
    use objc::{class, msg_send, sel, sel_impl, runtime::{Object, BOOL, YES, NO}, rc::StrongPtr};
    type Id = *mut Object;

    pub(in crate) fn raise(window: AnyWindowHandle, cx: &mut App) {
        cx.activate(true);
        let _ = window.update(cx, |_, w, _| w.activate_window());
    }

    // Desk owns this AppKit state on the GUI thread. Register GPUI actions once,
    // then copy their tagged items into both menus as the window list changes.
    pub(in crate) struct Menus {
        dock: StrongPtr,
        template: StrongPtr,
        status: StrongPtr,
        current: Option<String>,
    }

    fn ns(text: &str) -> Id {
        let clean = std::ffi::CString::new(text.replace(char::from(0)," ")).unwrap();
        unsafe { msg_send![class!(NSString), stringWithUTF8String:clean.as_ptr()] }
    }

    impl Menus {
        pub(in crate) fn install(cx: &App) -> Option<Self> {
            cx.set_dock_menu(vec![
                MenuItem::action("DeskKite 主窗口",ShowHome),
                MenuItem::action("远程桌面",ShowViewer),
                MenuItem::Separator,
                MenuItem::action("退出 DeskKite",ExitPreview),
            ]);
            unsafe {
                let app: Id = msg_send![class!(NSApplication),sharedApplication];
                let delegate: Id = msg_send![app,delegate];
                let dock: Id = msg_send![delegate,applicationDockMenu:app];
                if dock.is_null() { return None; }
                let template=StrongPtr::new(msg_send![dock,copy]);
                let bar: Id = msg_send![class!(NSStatusBar),systemStatusBar];
                let item: Id = msg_send![bar,statusItemWithLength:-1.0_f64];
                if item.is_null() {
                    let _: () = msg_send![dock,removeAllItems];
                    return None;
                }
                let button: Id = msg_send![item,button];
                let _: () = msg_send![button,setToolTip:ns("DeskKite")];
                let symbols: BOOL = msg_send![class!(NSImage),respondsToSelector:sel!(imageWithSystemSymbolName:accessibilityDescription:)];
                let image: Id = if symbols==YES {
                    msg_send![class!(NSImage),imageWithSystemSymbolName:ns("rectangle.on.rectangle")
                        accessibilityDescription:ns("DeskKite")]
                } else { std::ptr::null_mut() };
                if image.is_null() {
                    let _: () = msg_send![button,setTitle:ns("DK")];
                } else {
                    let _: () = msg_send![button,setImage:image];
                }
                let mut menus=Self { dock:StrongPtr::retain(dock), template,
                    status:StrongPtr::retain(item),current:None };
                menus.rebuild();
                Some(menus)
            }
        }

        pub(super) fn update(&mut self, name: Option<String>) {
            if self.current!=name {
                self.current=name;
                self.rebuild();
            }
        }

        fn rebuild(&mut self) {
            unsafe {
                let app: Id = msg_send![class!(NSApplication),sharedApplication];
                let delegate: Id = msg_send![app,delegate];
                let menu = StrongPtr::new(msg_send![class!(NSMenu),new]);
                let _: () = msg_send![*self.dock,removeAllItems];
                for dest in [*self.dock,*menu] {
                    let _: () = msg_send![dest,setAutoenablesItems:NO];
                    for i in 0_isize..4 {
                        if (i==1 && self.current.is_none()) || (dest==*self.dock && i>=2) {continue;}
                        let source:Id=msg_send![*self.template,itemAtIndex:i];
                        let row=StrongPtr::new(msg_send![source,copy]);
                        if i!=2 {
                            let _: () = msg_send![*row,setTarget:delegate];
                            let _: () = msg_send![*row,setEnabled:YES];
                        }
                        if i==1 {
                            let name=self.current.as_deref().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
                            if !name.is_empty() {
                                let _: ()=msg_send![*row,setTitle:ns(&format!("远程桌面 · {name}"))];
                            }
                        }
                        let _: ()=msg_send![dest,addItem:*row];
                    }
                }
                let _: () = msg_send![*self.status,setMenu:*menu];
            }
        }
    }
    impl Drop for Menus {
        fn drop(&mut self) {
            unsafe {
                let bar:Id=msg_send![class!(NSStatusBar),systemStatusBar];
                let _: ()=msg_send![bar,removeStatusItem:*self.status];
            }
        }
    }
}
