use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Clone)]
pub struct Identity {
    pub id: String,
    pub device: String,
}
impl Identity {
    pub fn generate() -> Self {
        Self::try_generate().expect("OS RNG unavailable")
    }
    fn try_generate() -> std::io::Result<Self> {
        let mut random = [0u8; 36];
        getrandom::getrandom(&mut random).map_err(|_| std::io::Error::other("OS RNG unavailable"))?;
        let n = 1_000_000_000 + u32::from_le_bytes(random[..4].try_into().unwrap()) % 1_000_000_000;
        Ok(Self {
            id: n.to_string(),
            device: random[4..].iter().map(|b| format!("{b:02x}")).collect(),
        })
    }
}

#[cfg(not(target_os = "android"))]
mod identity_file;
#[cfg(not(target_os = "android"))]
pub use identity_file::IdentityRecovery;

#[cfg(not(target_os = "android"))]
mod device_name;
#[cfg(not(target_os = "android"))]
pub use device_name::computer_name;
