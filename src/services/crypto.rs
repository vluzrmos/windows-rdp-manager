use std::path::Path;

use aes_gcm::aead::AeadInPlace;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, Tag};
use anyhow::{Context, Result, anyhow};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use scrypt::{Params as ScryptParams, scrypt};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde::{Deserialize};
use sha2::Sha256;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use zeroize::Zeroizing;

const PBKDF2_ITERATIONS: u32 = 100_000;

#[derive(Debug, Serialize, Deserialize)]
struct BackupEnvelope {
    salt: String,
    iv: String,
    tag: String,
    data: String,
    version: String,
}

#[derive(Debug, Deserialize)]
struct LocalState {
    os_crypt: Option<OsCryptState>,
}

#[derive(Debug, Deserialize)]
struct OsCryptState {
    encrypted_key: Option<String>,
}

/// Criptografa uma string usando a Windows DPAPI (`CryptProtectData`).
/// Em caso de string vazia, retorna vazio sem erro.
pub fn encrypt_dpapi(plain_text: &str) -> Result<String> {
    if plain_text.is_empty() {
        return Ok(String::new());
    }
    let encrypted = dpapi_protect(plain_text.as_bytes())?;
    Ok(format!("dpapi:{}", BASE64_STANDARD.encode(&encrypted)))
}

/// Descriptografa uma string salva em `dpapi:` (raw DPAPI ou Chromium OSCrypt `v10`)
/// ou no formato legado `fallback:`. Qualquer outro formato é rejeitado.
pub fn decrypt_dpapi(cipher_text: &str, user_data_dir: Option<&Path>) -> Result<Zeroizing<String>> {
    if cipher_text.is_empty() {
        return Ok(Zeroizing::new(String::new()));
    }

    if let Some(b64) = cipher_text.strip_prefix("dpapi:") {
        let raw = BASE64_STANDARD
            .decode(b64.trim())
            .context("Base64 inválido em senha dpapi:")?;

        // Suporte ao formato Chromium OSCrypt v10 (usado pelo Electron safeStorage)
        if raw.starts_with(b"v10")
            && raw.len() >= 3 + 12 + 16
            && let Some(dir) = user_data_dir
            && let Ok(plain) = try_decrypt_os_crypt_v10(&raw, dir)
        {
            return Ok(plain);
        }

        // Blob DPAPI direto (CryptProtectData)
        let bytes = dpapi_unprotect(&raw)?;
        let text = String::from_utf8(bytes.to_vec())
            .context("Conteúdo DPAPI não é UTF-8 válido")?;
        return Ok(Zeroizing::new(text));
    }

    if cipher_text.starts_with("fallback:") {
        return legacy_fallback_decrypt(cipher_text);
    }

    Ok(Zeroizing::new(String::new()))
}

fn try_decrypt_os_crypt_v10(raw: &[u8], user_data_dir: &Path) -> Result<Zeroizing<String>> {
    let local_state_path = user_data_dir.join("Local State");
    let content = std::fs::read_to_string(&local_state_path)
        .context("Local State ausente")?;
    let parsed: LocalState = serde_json::from_str(&content)?;
    let enc_key_b64 = parsed
        .os_crypt
        .and_then(|o| o.encrypted_key)
        .ok_or_else(|| anyhow!("os_crypt.encrypted_key ausente"))?;

    let enc_key_raw = BASE64_STANDARD.decode(enc_key_b64.trim())?;
    let dpapi_payload = enc_key_raw
        .strip_prefix(b"DPAPI")
        .ok_or_else(|| anyhow!("Prefixo DPAPI ausente na chave mestre"))?;
    let master_key = dpapi_unprotect(dpapi_payload)?;
    if master_key.len() != 32 {
        return Err(anyhow!("Tamanho inesperado da chave mestre OSCrypt"));
    }

    let nonce = &raw[3..15];
    let ciphertext_and_tag = &raw[15..];
    if ciphertext_and_tag.len() < 16 {
        return Err(anyhow!("Payload v10 truncado"));
    }
    let split = ciphertext_and_tag.len() - 16;
    let mut buf = Zeroizing::new(ciphertext_and_tag[..split].to_vec());
    let tag_bytes = &ciphertext_and_tag[split..];

    let cipher = Aes256Gcm::new_from_slice(&master_key)
        .map_err(|e| anyhow!("Chave AES inválida: {e}"))?;
    cipher
        .decrypt_in_place_detached(
            Nonce::from_slice(nonce),
            b"",
            &mut buf,
            Tag::from_slice(tag_bytes),
        )
        .map_err(|_| anyhow!("Falha ao autenticar/descriptografar blob v10"))?;

    let text = String::from_utf8(buf.to_vec())?;
    Ok(Zeroizing::new(text))
}

fn legacy_fallback_decrypt(cipher_text: &str) -> Result<Zeroizing<String>> {
    let parts: Vec<&str> = cipher_text.split(':').collect();
    if parts.len() < 4 {
        return Ok(Zeroizing::new(String::new()));
    }

    let iv = hex::decode(parts[1]).context("IV inválido em fallback:")?;
    let tag = hex::decode(parts[2]).context("Tag inválida em fallback:")?;
    let mut data = Zeroizing::new(hex::decode(parts[3]).context("Ciphertext inválido em fallback:")?);

    if iv.len() != 12 || tag.len() != 16 {
        return Err(anyhow!("Tamanhos de IV/Tag inválidos em fallback:"));
    }

    let computer_name = std::env::var("COMPUTERNAME")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "rdp-manager-local".to_string());

    let mut key = Zeroizing::new([0u8; 32]);
    let params = ScryptParams::new(14, 8, 1, 32)
        .map_err(|e| anyhow!("Parâmetros scrypt inválidos: {e}"))?;
    scrypt(computer_name.as_bytes(), b"rdp-salt-2025", &params, &mut *key)
        .map_err(|e| anyhow!("Erro scrypt: {e}"))?;

    let cipher = Aes256Gcm::new_from_slice(&*key)
        .map_err(|e| anyhow!("Chave AES inválida: {e}"))?;
    cipher
        .decrypt_in_place_detached(
            Nonce::from_slice(&iv),
            b"",
            &mut data,
            Tag::from_slice(&tag),
        )
        .map_err(|_| anyhow!("Falha ao descriptografar fallback:"))?;

    let text = String::from_utf8(data.to_vec())?;
    Ok(Zeroizing::new(text))
}

/// Criptografa dados para exportação protegida por senha mestra (AES-256-GCM + PBKDF2-SHA256).
pub fn export_with_password<T: Serialize>(data: &T, master_password: &str) -> Result<String> {
    let mut salt = [0u8; 16];
    let mut iv = [0u8; 12];
    let mut rng = rand::thread_rng();
    rng.fill_bytes(&mut salt);
    rng.fill_bytes(&mut iv);

    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2_hmac::<Sha256>(
        master_password.as_bytes(),
        &salt,
        PBKDF2_ITERATIONS,
        &mut *key,
    );

    let json_bytes = Zeroizing::new(serde_json::to_vec(data)?);
    let mut buffer = Zeroizing::new(json_bytes.to_vec());

    let cipher = Aes256Gcm::new_from_slice(&*key)
        .map_err(|e| anyhow!("Erro ao inicializar AES-256-GCM: {e}"))?;
    let tag = cipher
        .encrypt_in_place_detached(Nonce::from_slice(&iv), b"", &mut buffer)
        .map_err(|_| anyhow!("Falha ao criptografar backup"))?;

    let envelope = BackupEnvelope {
        salt: hex::encode(salt),
        iv: hex::encode(iv),
        tag: hex::encode(tag),
        data: hex::encode(&*buffer),
        version: "1.0".to_string(),
    };

    Ok(serde_json::to_string(&envelope)?)
}

/// Descriptografa arquivo de backup importado com senha mestra.
pub fn import_with_password<T: DeserializeOwned>(payload: &str, master_password: &str) -> Result<T> {
    let parsed: BackupEnvelope =
        serde_json::from_str(payload).context("Arquivo de backup inválido")?;

    let salt = hex::decode(parsed.salt.trim()).context("Salt inválido no backup")?;
    let iv = hex::decode(parsed.iv.trim()).context("IV inválido no backup")?;
    let tag = hex::decode(parsed.tag.trim()).context("Tag inválida no backup")?;
    let mut buffer = Zeroizing::new(
        hex::decode(parsed.data.trim()).context("Dados criptografados inválidos no backup")?,
    );

    if iv.len() != 12 || tag.len() != 16 {
        return Err(anyhow!("Cabeçalho criptográfico inválido no backup"));
    }

    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2_hmac::<Sha256>(
        master_password.as_bytes(),
        &salt,
        PBKDF2_ITERATIONS,
        &mut *key,
    );

    let cipher = Aes256Gcm::new_from_slice(&*key)
        .map_err(|e| anyhow!("Erro ao inicializar AES-256-GCM: {e}"))?;
    cipher
        .decrypt_in_place_detached(
            Nonce::from_slice(&iv),
            b"",
            &mut buffer,
            Tag::from_slice(&tag),
        )
        .map_err(|_| anyhow!("Senha incorreta ou backup corrompido"))?;

    let result: T = serde_json::from_slice(&buffer)
        .context("Conteúdo descriptografado do backup não é válido")?;
    Ok(result)
}

fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>> {
    let data_in = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(plain.len()).context("Dados grandes demais para DPAPI")?,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut data_out = CRYPT_INTEGER_BLOB::default();

    unsafe {
        CryptProtectData(
            &data_in,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut data_out,
        )
        .context("Criptografia do Windows (DPAPI) indisponível ou falhou")?;

        let slice = std::slice::from_raw_parts(data_out.pbData, data_out.cbData as usize);
        let vec = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(data_out.pbData as *mut core::ffi::c_void)));
        Ok(vec)
    }
}

fn dpapi_unprotect(cipher: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let data_in = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(cipher.len()).context("Payload DPAPI grande demais")?,
        pbData: cipher.as_ptr() as *mut u8,
    };
    let mut data_out = CRYPT_INTEGER_BLOB::default();

    unsafe {
        CryptUnprotectData(
            &data_in,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut data_out,
        )
        .context("Falha ao descriptografar dados DPAPI do Windows")?;

        let slice = std::slice::from_raw_parts_mut(data_out.pbData, data_out.cbData as usize);
        let vec = Zeroizing::new(slice.to_vec());
        // Zera o buffer nativo antes de liberar
        slice.fill(0);
        let _ = LocalFree(Some(HLOCAL(data_out.pbData as *mut core::ffi::c_void)));
        Ok(vec)
    }
}
