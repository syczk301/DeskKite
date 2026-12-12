"""Limit incoming connections in the isolated Android engine to account-authenticated viewing."""
def install(patch):
    file='server/connection.rs'
    patch(file,b'#[cfg(any(target_os = "macos", target_os = "windows"))]\n        let challenge = crate::deskkite_auth::challenge(challenge);',
          b'#[cfg(any(target_os = "macos", target_os = "windows", target_os = "android"))]\n        let challenge = crate::deskkite_auth::challenge(challenge);')
    patch(file,b'pub struct Connection {',b'pub struct Connection {\n    #[cfg(target_os="android")]\n    preview_view_verified: bool,')
    patch(file,b'            authorized: false,\n            unauthorized_id:',b'            #[cfg(target_os="android")]\n            preview_view_verified: false,\n            authorized: false,\n            unauthorized_id:')
    patch(file,b'    async fn send_logon_response_and_keep_alive(&mut self) -> bool {',b'''    async fn send_logon_response_and_keep_alive(&mut self) -> bool {
        #[cfg(target_os="android")]
        if !self.preview_view_verified || !crate::preview::mobile_host_open() { return false; }''')
    patch(file,b'        use hbb_common::rendezvous_proto::control_permissions::Permission;',b'''        #[cfg(target_os="android")]
        if enable_prefix_option != keys::OPTION_ENABLE_AUDIO || !crate::preview::playback_enabled() { return false; }
        use hbb_common::rendezvous_proto::control_permissions::Permission;''')
    patch(file, b'    tx_to_cm: mpsc::UnboundedSender<ipc::Data>,', b'''    #[cfg(target_os="android")]
    preview_view_close: mpsc::UnboundedSender<ipc::Data>,
    tx_to_cm: mpsc::UnboundedSender<ipc::Data>,''')
    patch(file, b'            tx_to_cm,', b'''            #[cfg(target_os="android")]
            preview_view_close: tx_from_cm_holder.clone(),
            tx_to_cm,''')
    # Publish a connection only after account authentication and any second factor.
    patch(file, b'        self.authorized = true;\n        self.unauthorized_id = None;',
          b'        self.authorized = true;\n        #[cfg(target_os="android")]\n        crate::preview::viewer_joined(self.inner.id(), &self.lr.my_id, self.preview_view_close.clone());\n        self.unauthorized_id = None;')
    patch(file, b'impl Drop for Connection {\n    fn drop(&mut self) {',
          b'impl Drop for Connection {\n    fn drop(&mut self) {\n        #[cfg(target_os="android")]\n        if self.authorized { crate::preview::viewer_left(self.inner.id()); }')
    marker=b'    async fn on_message(&mut self, msg: Message) -> bool {'
    patch(file,marker,b'''    #[cfg(target_os="android")]
    async fn preview_view_login(&mut self, lr: &LoginRequest) -> bool {
        if self.authorized { return true; }
        if !self.stream.is_secured() || lr.union.is_some() || lr.username != Config::get_id()
            || !self.check_login_scope(lr).await { return false; }
        let mut safe=LoginRequest {
            username:lr.username.clone(), my_id:lr.my_id.clone(), my_name:lr.my_name.clone(),
            my_platform:lr.my_platform.clone(), version:lr.version.clone(), session_id:lr.session_id,
            video_ack_required:lr.video_ack_required, ..Default::default()
        };
        let mut o=OptionMessage::default();
        if let Some(original)=lr.option.as_ref(){o.supported_decoding=original.supported_decoding.clone();}
        o.disable_audio=lr.option.as_ref().map(|opts| opts.disable_audio).unwrap_or_default();
        o.disable_clipboard=option_message::BoolOption::Yes.into();
        o.disable_keyboard=option_message::BoolOption::Yes.into();
        safe.option=Some(o).into();
        self.handle_login_request_without_validation(&safe).await;
        if !self.check_id_whitelist().await { return false; }
        let (failure,allowed)=self.check_failure(0).await;
        if !allowed {return false;}
        let ok=crate::deskkite_auth::redeem(&lr.my_id,&self.hash.challenge,&lr.password).await;
        self.update_failure_with_scope(failure,ok,0,FailureScope::Default);
        if !ok || !crate::preview::mobile_host_open() {
            self.send_login_error("Encrypted same-account viewing required").await;
            return false;
        }
        self.require_2fa=crate::auth_2fa::get_2fa(None);
        if !self.begin_trusted_device().await {return false;}
        self.preview_view_verified=true;
        self.send_logon_response_and_keep_alive().await
    }

'''+marker+b'''
        #[cfg(target_os="android")]
        {
            if !crate::preview::mobile_host_open() {return false;}
            match msg.union.as_ref() {
                Some(message::Union::LoginRequest(lr)) => return self.preview_view_login(lr).await,
                Some(message::Union::TestDelay(_)) => {},
                Some(message::Union::Misc(m)) if matches!(m.union.as_ref(),Some(misc::Union::CloseReason(_))) => {},
                Some(message::Union::Misc(m)) if self.authorized && self.preview_view_verified &&
                    matches!(m.union.as_ref(),Some(misc::Union::VideoReceived(_))) => {},
                _ => return true,
            }
        }''')
