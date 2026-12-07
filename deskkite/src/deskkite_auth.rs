// Account tickets are single-use, scoped to one encrypted desktop handshake.
use hbb_common::{config::Config, log};
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{ring, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
    DigitallySignedStruct, Error, SignatureScheme,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};

const HOST: &str = "121.40.53.169";
const PIN: &str = "b81b233f2611b6e7897c331d6d45ca16262a506dd3acc1973327b01b55c65c1e";
const PREFIX: &str = "DK1:";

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

fn enabled() -> bool {
    Config::get_option("custom-rendezvous-server") == HOST
        && Config::get_option("key") == "bwtQR814LHnmy2gpQoJRQQrSH9LYbINDhmaBgoZgmG4="
}

pub fn challenge(default: String) -> String {
    if enabled() {
        format!("{}{}", PREFIX, uuid::Uuid::new_v4().simple())
    } else {
        default
    }
}

fn credentials(target: &str, issue: bool) -> Option<(String, String)> {
    // The installed capture service has a separate OS profile. Only look up
    // the interactive user's DeskKite account, never a path supplied by a peer.
    let home = crate::platform::get_active_user_home()?;
    #[cfg(windows)]
    let path = home.join("AppData/Roaming/DeskKite/config/DeskKite_local.toml");
    #[cfg(target_os = "macos")]
    let path = home.join("Library/Preferences/com.carriez.DeskKite/DeskKite_local.toml");
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 2_000_000 {
        return None;
    }
    let config = std::fs::read_to_string(path)
        .ok()?
        .parse::<hbb_common::toml::Value>()
        .ok()?;
    let opts = config.get("options")?;
    let session: Value = serde_json::from_str(opts.get("deskkite-account-v1")?.as_str()?).ok()?;
    if issue
        && !session["wallpaperPeers"]
            .as_array()?
            .iter()
            .any(|v| v.as_str() == Some(target))
    {
        return None;
    }
    let token = session["token"].as_str()?;
    let device = opts.get("deskkite-installation-v1")?.as_str()?;
    if token.len() != 43 || device.len() != 64 {
        return None;
    }
    Some((token.to_owned(), device.to_owned()))
}

async fn exchange(other: &str, challenge: &str, ticket: Option<&str>) -> Option<Value> {
    if !enabled() || !challenge.starts_with(PREFIX) || challenge.len() != 36 || other.is_empty() {
        return None;
    }
    let me = Config::get_id();
    if me.is_empty() || me == other {
        return None;
    }
    let target = other.to_owned();
    let issue = ticket.is_none();
    let (token, device) =
        hbb_common::tokio::task::spawn_blocking(move || credentials(&target, issue))
            .await
            .ok()??;
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()
        .ok()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned))
        .with_no_client_auth();
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .build()
        .ok()?;
    let body = json!({"desktop": if issue {"issue"} else {"redeem"}, "id":me, "device":device,
        "other":other, "challenge":challenge, "ticket":ticket.unwrap_or("")});
    let response = client
        .post(format!("https://{}/v1/sync", HOST))
        .bearer_auth(token)
        .json(&body)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    response.json().await.ok()
}

pub async fn issue(other: &str, challenge: &str) -> Option<Vec<u8>> {
    let result = exchange(other, challenge, None).await?;
    let ticket = result.get("ticket")?.as_str()?;
    if ticket.len() != 64 || !ticket.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    log::info!("DeskKite issued desktop login ticket");
    Some(format!("{}{}", PREFIX, ticket).into_bytes())
}

pub async fn redeem(other: &str, challenge: &str, proof: &[u8]) -> bool {
    if proof.len() != 68 || !proof.starts_with(PREFIX.as_bytes()) {
        return false;
    }
    let Ok(ticket) = std::str::from_utf8(&proof[4..]) else {
        return false;
    };
    let verified = exchange(other, challenge, Some(ticket))
        .await
        .and_then(|v| v["verified"].as_bool())
        == Some(true);
    if verified {
        log::info!("DeskKite verified same-account desktop login");
    }
    verified
}
