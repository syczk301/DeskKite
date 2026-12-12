// A dedicated, direction-checked request and acknowledgement channel. Only the
// host UI can confirm. This protocol never invokes upstream privacy plug-ins.
pub(crate) mod curtain {
    use super::*;
    use base::message_proto::{Message,Misc};

    const REQUEST: u64 = 1;
    const CANCEL: u64 = 2;
    const WAITING: u64 = 3;
    const CONFIRM: u64 = 4;
    const ACTIVE: u64 = 5;
    const DENIED: u64 = 6;
    const CLOSED: u64 = 7;
    const FAILED: u64 = 8;
    const MAX_ID: u64 = u32::MAX as u64;

    fn packet(ticket: u64, kind: u64) -> Message {
        let mut misc = Misc::new();
        misc.set_deskkite_curtain((ticket << 4) | kind);
        let mut out = Message::new();
        out.set_misc(misc);
        out
    }

    fn label(kind:u64) -> Option<&'static str> {
        Some(match kind {
            WAITING=>"waiting", CONFIRM=>"confirm", ACTIVE=>"active",
            DENIED=>"denied", CLOSED=>"closed", FAILED=>"failed", _=>return None
        })
    }

    #[derive(Default)]
    struct Viewer { ticket:u64, state:u64 }
    static VIEWER:Mutex<Viewer>=Mutex::new(Viewer{ticket:0,state:0});

    pub fn reset(new_session:bool) {
        let mut v=VIEWER.lock().unwrap();
        if new_session { v.ticket=0; }
        v.state=0;
        EVENT.lock().unwrap().retain(|(k,_)|k!="curtain");
    }
    fn allowed(id:Uuid)->bool {
        CLIP.lock().unwrap().secure && cover_allowed(&id) && INPUT.lock().unwrap().ready()
            && flutter::sessions::get_session_by_session_id(&id)
                .is_some_and(|s| *s.server_keyboard_enabled.read().unwrap())
    }
    pub fn send(action:&str)->bool {
        let sid=SID.lock().unwrap();
        let Some((id,false))=*sid else{return false};
        if !allowed(id) {return false}
        let Some(s)=flutter::sessions::get_session_by_session_id(&id) else {return false};
        let mut v=VIEWER.lock().unwrap();
        let (ticket,kind)=match action {
            "request" if v.state==0 && v.ticket<MAX_ID => (v.ticket+1,REQUEST),
            "cancel" if v.state!=0 => (v.ticket,CANCEL),
            _=>return false,
        };
        let sent=s.sender.read().unwrap().as_ref().is_some_and(|tx|
            tx.send(crate::client::Data::Message(packet(ticket,kind))).is_ok());
        if sent {
            v.ticket=ticket;
            v.state=kind;
            EVENT.lock().unwrap().retain(|(k,_)|k!="curtain");
        }
        sent
    }

    impl Viewer {
        fn receive(&mut self,raw:u64)->Option<&'static str>{
            let kind=raw&15;
            let label=label(kind)?;
            if self.state==0 || raw>>4 != self.ticket {return None}
            if kind>=DENIED { self.state=0; }
            else if self.state==CANCEL || kind<=self.state { return None; }
            else { self.state=kind; }
            Some(label)
        }
    }
    pub fn from_host(id:Uuid, raw:u64) {
        let sid=SID.lock().unwrap();
        if *sid!=Some((id,false)) || !allowed(id){return}
        let Some(state)=VIEWER.lock().unwrap().receive(raw) else {return};
        let mut q=EVENT.lock().unwrap();
        q.retain(|(k,_)|k!="curtain");
        q.push_back(("curtain".into(),json!({"name":"curtain","state":state}).to_string().into_bytes()));
    }

    #[cfg(windows)]
    pub mod host {
        use super::*;
        use std::{collections::BTreeMap,time::{Duration,Instant}};
        type Reply=Box<dyn FnMut(Message)+Send>;
        struct Entry {
            ticket:u64, peer:String, reply:Reply, phase:u64, expires:Instant
        }
        static LINKS:Mutex<BTreeMap<i32,Entry>>=Mutex::new(BTreeMap::new());
        #[derive(Default)]
        pub struct Link { route:Option<i32>, last:u64, requested:Option<Instant> }
        impl Link {
            pub fn incoming(&mut self,id:i32,peer:&str,raw:u64,mut reply:impl FnMut(Message)+Send+'static) {
                let ticket=raw>>4;
                if id<=0 || peer.is_empty() || ticket==0 || ticket>MAX_ID {return}
                let mut map=LINKS.lock().unwrap();
                if raw&15==CANCEL {
                    if map.get(&id).is_some_and(|e|e.ticket==ticket && e.peer==peer) {
                        map.remove(&id);
                        reply(packet(ticket,CLOSED));
                    }
                    return;
                }
                if raw&15!=REQUEST || ticket<=self.last {return}
                self.last=ticket;
                if map.contains_key(&id) || self.requested.is_some_and(|t|t.elapsed()<Duration::from_secs(5))
                    || credentials(peer,true).is_none() {
                    reply(packet(ticket,DENIED));
                    return;
                }
                let now=Instant::now();
                self.route=Some(id);
                self.requested=Some(now);
                reply(packet(ticket,WAITING));
                map.insert(id,Entry{ticket,peer:peer.into(),reply:Box::new(reply),phase:WAITING,
                    expires:now+Duration::from_secs(30)});
            }
            pub fn close(&mut self) {
                if let Some(id)=self.route.take() { LINKS.lock().unwrap().remove(&id); }
            }
        }
        impl Drop for Link {fn drop(&mut self){self.close()}}

        pub fn annotate(raw:String)->String {
            let mut map=LINKS.lock().unwrap();
            if map.is_empty() {return raw}
            let Ok(mut clients)=serde_json::from_str::<Vec<Value>>(&raw) else {return raw};
            map.retain(|id,e| {
                let mut active=clients.iter_mut().filter(|v|v["disconnected"]==false);
                let client=active.next();
                if active.next().is_none() && Instant::now()<e.expires && credentials(&e.peer,true).is_some() {
                    if let Some(c)=client.filter(|c| c["id"]==*id && c["peer_id"]==e.peer
                        && c["authorized"]==true && c["keyboard"]==true && c["preview_input_paused"]==false) {
                        c["curtain_request"]=json!(e.ticket);
                        return true;
                    }
                }
                (e.reply)(packet(e.ticket,if e.phase==ACTIVE {CLOSED}else{DENIED}));
                false
            });
            serde_json::to_string(&clients).unwrap_or_default()
        }
        pub fn answer(v:&Value)->bool {
            let Some(id)=v["id"].as_i64().and_then(|n|i32::try_from(n).ok()) else {return false};
            let mut map=LINKS.lock().unwrap();
            let Some(e)=map.get_mut(&id) else{return false};
            if v["ticket"]!=e.ticket || v["peer"]!=e.peer || Instant::now()>=e.expires {return false}
            let kind=match v["state"].as_str(){
                Some("confirm") if e.phase==WAITING=>CONFIRM,
                Some("active") if e.phase==CONFIRM=>ACTIVE,
                Some("denied") if e.phase!=ACTIVE=>DENIED,
                Some("closed")=>CLOSED,
                Some("failed")=>FAILED,
                _=>return false
            };
            e.phase=kind;
            (e.reply)(packet(e.ticket,kind));
            if kind>=DENIED {map.remove(&id);}
            else {e.expires=Instant::now()+Duration::from_secs(if kind==ACTIVE {605}else{18});}
            true
        }

        // While the local confirmation hotkey is registered, no controller can
        // generate that chord. A missed cleanup cannot leave remote input paused.
        static INPUT_GUARD:Mutex<(Option<Instant>,Option<Instant>)>=Mutex::new((None,None));
        pub fn remote_event()->bool {
            let mut guard=INPUT_GUARD.lock().unwrap();
            let now=Instant::now();
            guard.0=Some(now);
            guard.1.is_some_and(|until|now<until)
        }
        pub fn guard(enable:bool)->bool {
            let mut guard=INPUT_GUARD.lock().unwrap();
            if enable && guard.0.is_some_and(|t|t.elapsed()<Duration::from_millis(600)) {return false}
            guard.1=enable.then(||Instant::now()+Duration::from_secs(18));
            true
        }
    }
}
