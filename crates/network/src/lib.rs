pub mod updates;
// Account tickets are single-use, scoped to one encrypted desktop handshake.
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{ring, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
    DigitallySignedStruct, Error, SignatureScheme,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};

const HOST: &str = "121.40.53.169";
const PIN: &str = "b81b233f2611b6e7897c331d6d45ca16262a506dd3acc1973327b01b55c65c1e";

// The directory has a self-signed certificate. Bind to the whole DER, including
// its validity interval, and let rustls verify possession of the signing key.
#[derive(Debug)]
struct Pinned;
impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        _: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if name.to_str() == HOST
            && (1796653806..=1891261806).contains(&now.as_secs())
            && hex::encode(Sha256::digest(cert.as_ref())) == PIN
        {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(Error::General(
                "DeskKite directory certificate mismatch".into(),
            ))
        }
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(
            m,
            c,
            s,
            &ring::default_provider().signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(
            m,
            c,
            s,
            &ring::default_provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub fn request(action: &str, body: &Value, token: &str) -> Result<Value, String> {
    if !matches!(action, "sync" | "register" | "login" | "logout") {
        return Err("未知操作".into());
    }
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|_| "TLS 协议错误")?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned))
        .with_no_client_auth();
    let client = reqwest::blocking::Client::builder()
        .use_preconfigured_tls(tls)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "无法创建安全连接")?;
    let mut req = client
        .post(format!("https://{HOST}/v1/{action}"))
        .json(body);
    if !token.is_empty() {
        req = req.bearer_auth(token)
    }
    let res = req
        .send()
        .map_err(|_| "无法连接账号服务，请检查网络与证书")?;
    let status = res.status();
    let v: Value = res.json().map_err(|_| "账号服务响应异常")?;
    if status.is_success() {
        Ok(v)
    } else {
        Err(v["error"].as_str().unwrap_or("请求失败").into())
    }
}
