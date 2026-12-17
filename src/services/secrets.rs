use base64::{Engine as _, engine::general_purpose::URL_SAFE};
use sha2::{Digest, Sha256};

use crate::error::AppError;

const PREFIX: &str = "fernet:";

fn fernet_for(secret_key: &str) -> Result<fernet::Fernet, AppError> {
    let mut hasher = Sha256::new();
    hasher.update(format!("antrian-secrets:{secret_key}").as_bytes());
    let key = URL_SAFE.encode(hasher.finalize());
    fernet::Fernet::new(&key).ok_or_else(|| AppError::internal("Inisialisasi Fernet gagal"))
}

pub fn encrypt_secret(secret_key: &str, value: Option<&str>) -> Result<Option<String>, AppError> {
    match value {
        None | Some("") => Ok(value.map(str::to_string)),
        Some(v) => {
            let f = fernet_for(secret_key)?;
            let token = f.encrypt(v.as_bytes());
            Ok(Some(format!("{PREFIX}{token}")))
        }
    }
}

pub fn decrypt_secret(secret_key: &str, value: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(v) = value else { return Ok(None) };
    if v.is_empty() || !v.starts_with(PREFIX) {
        return Ok(Some(v.to_string()));
    }
    let f = fernet_for(secret_key)?;
    let raw = f
        .decrypt(&v[PREFIX.len()..])
        .map_err(|_| AppError::internal("Rahasia cabang tidak dapat didekripsi; periksa SECRET_KEY"))?;
    let text = String::from_utf8(raw)
        .map_err(|_| AppError::internal("Rahasia cabang tidak dapat didekripsi; periksa SECRET_KEY"))?;
    Ok(Some(text))
}
