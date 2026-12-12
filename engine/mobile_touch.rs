// A control grant belongs to a single projection and one authenticated route.
// Pointer coordinates and scroll deltas arrive in separate protocol messages.
use std::{collections::VecDeque, sync::Mutex, time::{Duration, Instant}};

#[derive(Default)]
struct Input {
    enabled: bool,
    route: Option<i32>,
    generation: i64,
    pointer: Option<(i32, i32)>,
    pressed: Option<Press>,
    queue: VecDeque<(Instant, Action)>,
}

#[derive(PartialEq)]
struct Press {
    origin: (i32, i32),
    max_distance_squared: i64,
}

#[derive(PartialEq)]
enum Action {
    Release { press: Press, end: (i32, i32) },
    Scroll { x: i32, y: i32, direction: &'static str },
    Edit { operation: &'static str, extend: bool },
    Text(String),
}

impl Input {
    fn clear_route(&mut self) {
        self.route = None;
        self.pointer = None;
        self.pressed = None;
        self.queue.clear();
    }

    fn sync_surface(&mut self, generation: i64) {
        if self.generation != generation {
            self.generation = generation;
            self.pointer = None;
            self.pressed = None;
            self.queue.clear();
        }
    }

    fn push(&mut self, action: Action) {
        // Drop new input under backpressure instead of replaying a long delayed burst.
        if self.queue.len() < 32 { self.queue.push_back((Instant::now(), action)); }
    }

    fn pointer(&mut self, mask: i32, x: i32, y: i32, size: (usize, usize)) {
        match mask {
            0 => {
                self.pointer = (x >= 0 && y >= 0 && (x as usize) < size.0 && (y as usize) < size.1)
                    .then_some((x, y));
                if self.pointer.is_none() {
                    self.pressed = None;
                } else if let Some(press) = &mut self.pressed {
                    let dx = i64::from(x) - i64::from(press.origin.0);
                    let dy = i64::from(y) - i64::from(press.origin.1);
                    press.max_distance_squared = press.max_distance_squared.max(dx * dx + dy * dy);
                }
            }
            9 => self.pressed = self.pointer.map(|origin| Press { origin, max_distance_squared: 0 }),
            10 => {
                if let (Some(press), Some(end)) = (self.pressed.take(), self.pointer) {
                    self.push(Action::Release { press, end });
                }
            }
            3 | 4 => { // wheel or trackpad; x and y are signed deltas
                self.pressed = None;
                let Some((at_x, at_y)) = self.pointer else { return };
                if x == 0 && y == 0 { return; }
                let direction = if y.unsigned_abs() >= x.unsigned_abs() {
                    if y < 0 { "down" } else { "up" }
                } else if x < 0 { "right" } else { "left" };
                let action = Action::Scroll { x: at_x, y: at_y, direction };
                // A native accessibility scroll advances a page. Collapse adjacent
                // ticks in the same pending burst before delivery to the app.
                if !self.queue.back().is_some_and(|(at, previous)|
                    at.elapsed() < Duration::from_millis(50) && previous == &action) {
                    self.push(action);
                }
            }
            _ => { self.pressed = None; }
        }
    }

    fn take(&mut self) -> Option<Action> {
        while let Some((when, action)) = self.queue.pop_front() {
            if when.elapsed() <= Duration::from_millis(250) { return Some(action); }
        }
        None
    }
}

fn state() -> &'static Mutex<Input> {
    static INPUT: std::sync::OnceLock<Mutex<Input>> = std::sync::OnceLock::new();
    INPUT.get_or_init(Default::default)
}
pub(super) fn enable(enabled: bool) {
    let mut input=state().lock().unwrap();
    input.clear_route();
    input.enabled=enabled;
}
pub(crate) fn enabled() -> bool { state().lock().unwrap().enabled }
pub(crate) fn join(route: i32) -> bool {
    let mut input=state().lock().unwrap();
    if !input.enabled || input.route.is_some() {return false;}
    input.route=Some(route);
    true
}
pub(crate) fn leave(route: i32) {
    let mut input=state().lock().unwrap();
    if input.route==Some(route) {input.clear_route();}
}
fn receive(route:i32, handle:impl FnOnce(&mut Input,(usize,usize))) {
    let mut input=state().lock().unwrap();
    if !input.enabled || input.route!=Some(route) {return;}
    if let Some((owner,size))=scrap::preview_capture::layout() {
        input.sync_surface(owner);
        handle(&mut input,size);
    }
}
pub(crate) fn mouse(route:i32,mask:i32,x:i32,y:i32) {
    receive(route,|input,size| input.pointer(mask,x,y,size));
}
pub(crate) fn key(route: i32, event: &base::message_proto::KeyEvent) {
    use base::message_proto::{key_event::Union, ControlKey as K, KeyboardMode};

    if let Some(Union::Seq(value)) = event.union.as_ref() {
        text(route, value);
        return;
    }
    if !event.down && !event.press { return; }
    if let Some(Union::Unicode(code)) = event.union.as_ref() {
        if let Some(c) = char::from_u32(*code) {
            text(route, c.encode_utf8(&mut [0;4]));
        }
        return;
    }
    let mut extend = false;
    let mut shortcut = false;
    for modifier in &event.modifiers {
        match modifier.enum_value() {
            Ok(K::Shift | K::RShift) => extend = true,
            Ok(K::Control | K::RControl | K::Meta | K::RWin) => shortcut = true,
            Ok(K::CapsLock | K::NumLock | K::Scroll) => {}
            _ => return,
        }
    }
    let operation = match event.union.as_ref() {
        Some(Union::Chr(65 | 97)) if shortcut && !extend &&
            event.mode.enum_value() == Ok(KeyboardMode::Legacy) => "all",
        Some(Union::ControlKey(code)) if !shortcut => match code.enum_value() {
            Ok(K::Backspace) if !extend => "backspace",
            Ok(K::Delete) if !extend => "delete",
            Ok(K::LeftArrow) => "left",
            Ok(K::RightArrow) => "right",
            Ok(K::Home) => "home",
            Ok(K::End) => "end",
            _ => return,
        },
        _ => return,
    };
    receive(route, |input,_| input.push(Action::Edit { operation, extend }));
}

pub(crate) fn text(route:i32,text:&str) {
    if !text.is_empty() && text.len()<=4096 && !text.contains('\0') {
        receive(route,|input,_| input.push(Action::Text(text.to_owned())));
    }
}
#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_PhoneActions_take(
    env:jni::JNIEnv,_:jni::objects::JObject
)->jni::sys::jstring {
    let mut input=state().lock().unwrap();
    let packet=(||{
        if !input.enabled {return None;}
        let route=input.route?;
        let (owner,(w,h))=scrap::preview_capture::layout()?;
        input.sync_surface(owner);
        let mut item=serde_json::json!({"route":route,"width":w,"height":h});
        match input.take()? {
            Action::Release { press, end } => {
                item["x"] = press.origin.0.into();
                item["y"] = press.origin.1.into();
                item["endX"] = end.0.into();
                item["endY"] = end.1.into();
                item["maxDistanceSquared"] = press.max_distance_squared.into();
            }
            Action::Scroll { x, y, direction } => {
                item["x"] = x.into();
                item["y"] = y.into();
                item["scroll"] = direction.into();
            }
            Action::Edit { operation, extend } => {
                item["edit"] = operation.into();
                item["extend"] = extend.into();
            }
            Action::Text(t)=>{item["text"]=t.into();}
        }
        Some(item.to_string())
    })();
    packet.and_then(|s|env.new_string(s).ok()).map(|s|s.into_raw()).unwrap_or(std::ptr::null_mut())
}
