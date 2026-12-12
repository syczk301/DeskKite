"""Bind terminal logins to an independent same-account proof and local consent."""
def install(patch):
    def change(name, old, new):
        patch(name, old.encode(), new.encode())
    def after(name, anchor, extra):
        change(name, anchor, anchor+'\n'+extra)
    def before(name, anchor, extra):
        change(name, anchor, extra+'\n'+anchor)
    server='server/connection.rs'
    client='client.rs'
    auth='deskkite_auth.rs'
    both='#[cfg(any(target_os="macos",windows))]'
    after('../libs/base/protos/message.proto',
        '  bool deskkite_receive_files = 44; // independent, explicitly opened Android inbox',
        '  string deskkite_terminal_identity = 45; // ephemeral account proof, never a grant')
    # Reuse the pinned HTTPS transport, not the desktop ticket namespace.
    after(auth,'async fn exchange(other: &str, challenge: &str, ticket: Option<&str>) -> Option<Value> {',
        '''    exchange_for(other,challenge,ticket,false).await
}

fn terminal_body(challenge:&str, proof:Option<&str>)->Option<Value> {
    let raw=challenge.strip_prefix(PREFIX)?;
    if raw.len()!=32 || !raw.bytes().all(|b|b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) ||
        proof.is_some_and(|p|!terminal_proof(p)){return None}
    Some(json!({"terminal_identity":if proof.is_some() {"redeem"} else {"issue"},
        "challenge":format!("DKT:{}",raw),"identity_proof":proof.unwrap_or("")}))
}
fn terminal_proof(s:&str)->bool{
    s.len()==64 && s.bytes().all(|b|b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
pub(crate) async fn terminal_issue(other:&str,challenge:&str)->Option<String>{
    let value=exchange_for(other,challenge,None,true).await?;
    value["identity_proof"].as_str().filter(|p|terminal_proof(p)).map(str::to_owned)
}
#[cfg(any(target_os="macos",windows))]
pub(crate) async fn terminal_verify(other:&str,challenge:&str,proof:&str)->bool{
    terminal_proof(proof) && exchange_for(other,challenge,Some(proof),true).await.is_some_and(|v|v["same_account"]==true)
}
#[test]
fn terminal_proof_uses_a_separate_namespace(){
    let raw="a".repeat(32);
    let challenge=format!("DK1:{raw}");
    let body=terminal_body(&challenge,None).unwrap();
    assert!(body.get("desktop").is_none() && body.get("ticket").is_none());
    assert_eq!(body["terminal_identity"],"issue");
    assert_eq!(body["challenge"],format!("DKT:{raw}"));
    assert_eq!(terminal_body(&challenge,Some(&"f".repeat(64))).unwrap()["terminal_identity"],"redeem");
    for proof in ["","not valid",&"X".repeat(64),&"b".repeat(65)]{
        assert!(terminal_body(&challenge,Some(proof)).is_none());
    }
    assert!(terminal_body("DK1:invalid",None).is_none());
}
async fn exchange_for(other:&str,challenge:&str,ticket:Option<&str>,terminal:bool)->Option<Value>{''')
    change(auth,'''    let body = json!({"desktop": if issue {"issue"} else {"redeem"}, "id":me, "device":device,
        "other":other, "challenge":challenge, "ticket":ticket.unwrap_or("")});''',
        '''    let mut body = if terminal {
        terminal_body(challenge,ticket)?
    } else {
        json!({"desktop": if issue {"issue"} else {"redeem"}, "challenge":challenge, "ticket":ticket.unwrap_or("")})
    };
    body["id"]=json!(me);
    body["other"]=json!(other);
    body["device"]=json!(device);''')
    after(client,'    account_desktop: bool,','    pub(crate) preview_terminal_owner: Option<uuid::Uuid>,')
    after(client,'    let msg_out = trust.login(msg_out).await?;', '''    let mut msg_out=msg_out;
    let terminal={
        let state=lc.read().unwrap();
        state.preview_terminal_owner.map(|owner|
            (owner,state.id.clone(),state.hash.challenge.clone(),state.skips_saved_password()))
    };
    if let Some((owner,other,challenge,approval))=terminal {
        let Some(message::Union::LoginRequest(lr))=msg_out.union.as_mut() else {
            hbb_common::bail!("Missing terminal request");
        };
        if !approval || !peer.is_secured() || !lr.password.is_empty()
            || !matches!(lr.union.as_ref(),Some(login_request::Union::Terminal(_)))
            || !crate::preview::terminal_client::current(Some(owner)) {
            hbb_common::bail!("Invalid terminal channel");
        }
        let Some(proof)=crate::deskkite_auth::terminal_issue(&other,&challenge).await else {
            hbb_common::bail!("Terminal identity check failed");
        };
        if !crate::preview::terminal_client::current(Some(owner)) {
            hbb_common::bail!("Terminal request expired");
        }
        lr.hwid.clear();
        lr.trusted_device_v2_token.clear();
        lr.trusted_device_v2_supported=false;
        lr.deskkite_terminal_identity=proof;
    }''')
    before('client/io_loop.rs','                            if !self.check_terminal_support(&peer_version) {',
        '''                            if !serde_json::from_str::<serde_json::Value>(&pi.platform_additions)
                                .is_ok_and(|v|v["deskkite_terminal_once"]==1) {
                                self.handler.on_error("Terminal approval was not confirmed");
                                return false;
                            }''')
    before('platform/windows.rs','fn is_session_prelogin(session_id: u32) -> Option<bool> {',
        '''pub(crate) fn preview_terminal_console()->bool {
    let Some(id)=get_current_process_session_id() else {return false};
    !is_root() && matches!(is_elevated(None),Ok(false))
        && is_session_prelogin(id)==Some(false) && is_session_locked_flag(id)==Some(false)
        && matches!(is_logon_ui(),Ok(false))
}
''')
    # Hold an exclusive lease from the start of each inbound connection. While
    # the invitation is pending another viewer cannot click the local prompt.
    after(server,'    terminal: bool,','    '+both+'\n    dk_terminal:crate::preview::terminal_host::Lease,')
    before(server,'        let _raii_id = raii::ConnectionID::new(id);','        '+both+'''
        let Some(dk_terminal)=crate::preview::terminal_host::Lease::enter(id) else{return};''')
    after(server,'            terminal: false,','            '+both+'\n            dk_terminal,')
    after(server,'        if let Some(message::Union::LoginRequest(lr)) = msg.union {','''            let mut lr=lr;
            let identity=std::mem::take(&mut lr.deskkite_terminal_identity);
            #[cfg(any(target_os="macos",windows))]
            {
                let terminal=matches!(lr.union.as_ref(),Some(login_request::Union::Terminal(_)));
                if !self.dk_terminal.accepts(terminal) || (!terminal && !identity.is_empty()){
                    return false;
                }
            }''')
    before(server,'                    #[cfg(target_os = "windows")]\n                    if !lr.os_login.username.is_empty() && !crate::platform::is_installed() {', '''                    #[cfg(any(target_os="macos",windows))]
                    if self.require_2fa.is_some() || self.from_switch || lr.username!=Config::get_id()
                        || lr.deskkite_receive_files || !lr.trusted_device_v2_token.is_empty()
                        || !lr.hwid.is_empty() || self.lr.option.is_some()
                        || !crate::deskkite_auth::terminal_verify(&lr.my_id,&self.hash.challenge,&identity).await
                        || !self.dk_terminal.pending(&lr.my_id) {
                        self.send_login_error("Terminal approval unavailable").await;
                        return false;
                    }''')
    after(server,'                        ipc::Data::Authorize => {','''                            #[cfg(any(target_os="macos",windows))]
                            if conn.terminal && (!conn.dk_terminal.permitted() || !conn.dk_terminal.present()
                                || conn.require_2fa.is_some()) {break}''')
    before(server,'        if self.require_2fa.is_some() && !self.is_recent_session(true) && !self.from_switch {',
        '''        #[cfg(any(target_os="macos",windows))]
        if self.terminal && (!self.dk_terminal.permitted() || !self.dk_terminal.present() || self.require_2fa.is_some()) {
            return false;
        }''')
    before(server,'        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]\n        if !platform_additions.is_empty() {','''        #[cfg(any(target_os="macos",windows))]
        if self.terminal {
            if !self.dk_terminal.permitted() {return false}
            platform_additions.insert("deskkite_terminal_once".into(),json!(1));
        }''')
    after(server,'                _ = second_timer.tick() => {','''                    #[cfg(any(target_os="macos",windows))]
                    if conn.terminal && !conn.dk_terminal.present(){
                        conn.on_close("Terminal consent ended",true).await;
                        break;
                    }''')
    # Deny any attempt to upgrade the channel into a persistent terminal.
    before(server,'        if let Some(message::Union::LoginRequest(lr)) = msg.union {',
        '''        #[cfg(any(target_os="macos",windows))]
        if self.terminal {
            match msg.union.as_ref(){
                Some(message::Union::TestDelay(_))=>{}
                Some(message::Union::TerminalAction(_)) if self.authorized && self.dk_terminal.permitted()=>{}
                _=>return false,
            }
        }''')
