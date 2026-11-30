use aes_gcm::aead::AeadInPlace;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, Tag};
use anyhow::{Context, Result, anyhow};
use argon2::{Algorithm, Argon2, Params as Argon2Params, Version as Argon2Version};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use scrypt::{Params as ScryptParams, scrypt};
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;
use sha2::Sha256;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use zeroize::Zeroizing;

const PBKDF2_ITERATIONS: u32 = 100_000;

/// Parâmetros Argon2id (padrão OWASP) para backups v2.0.
const ARGON2_M_COST_KIB: u32 = 65_536; // 64 MiB
const ARGON2_T_COST: u32 = 3;
const ARGON2_P_COST: u32 = 4;

/// Limites defensivos ao importar backups v2.0 (evita DoS por parâmetros abusivos).
const ARGON2_MIN_M_COST_KIB: u32 = 8;
const ARGON2_MAX_M_COST_KIB: u32 = 524_288; // 512 MiB
const ARGON2_MAX_T_COST: u32 = 32;
const ARGON2_MAX_P_COST: u32 = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupKdfParams {
    algorithm: String,
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
}

#[derive(Debug, Serialize, Deserialize)]
struct BackupEnvelope {
    salt: String,
    iv: String,
    tag: String,
    data: String,
    version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kdf: Option<BackupKdfParams>,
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

/// Descriptografa uma string salva em `dpapi:` (Windows DPAPI)
/// ou no formato legado `fallback:`. Qualquer outro formato é rejeitado.
pub fn decrypt_dpapi(cipher_text: &str) -> Result<Zeroizing<String>> {
    if cipher_text.is_empty() {
        return Ok(Zeroizing::new(String::new()));
    }

    if let Some(b64) = cipher_text.strip_prefix("dpapi:") {
        let raw = BASE64_STANDARD
            .decode(b64.trim())
            .context("Base64 inválido em senha dpapi:")?;

        if raw.starts_with(b"v10") {
            return Err(anyhow!(
                "Senha gravada pela versão anterior (Electron). Migre usando Exportar/Importar (.rdpbackup) ou atualize a senha no perfil."
            ));
        }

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

/// Criptografa dados para exportação protegida por senha mestra (v2.0: Argon2id + AES-256-GCM).
pub fn export_with_password<T: Serialize>(data: &T, master_password: &str) -> Result<String> {
    let mut salt = [0u8; 16];
    let mut iv = [0u8; 12];
    let mut rng = rand::thread_rng();
    rng.fill_bytes(&mut salt);
    rng.fill_bytes(&mut iv);

    let kdf_params = BackupKdfParams {
        algorithm: "argon2id".to_string(),
        m_cost: ARGON2_M_COST_KIB,
        t_cost: ARGON2_T_COST,
        p_cost: ARGON2_P_COST,
    };

    let key = derive_argon2id_key(master_password, &salt, &kdf_params)?;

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
        version: "2.0".to_string(),
        kdf: Some(kdf_params),
    };

    Ok(serde_json::to_string(&envelope)?)
}

/// Descriptografa arquivo de backup importado com senha mestra.
/// Suporta v2.0 (Argon2id + AES-256-GCM) e v1.0 legado (PBKDF2-SHA256 + AES-256-GCM).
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

    let key = match parsed.version.trim() {
        "2.0" => {
            let kdf = parsed
                .kdf
                .as_ref()
                .ok_or_else(|| anyhow!("Parâmetros KDF ausentes no backup v2.0"))?;
            derive_argon2id_key(master_password, &salt, kdf)?
        }
        "1.0" => {
            let mut key = Zeroizing::new([0u8; 32]);
            pbkdf2_hmac::<Sha256>(
                master_password.as_bytes(),
                &salt,
                PBKDF2_ITERATIONS,
                &mut *key,
            );
            key
        }
        other => {
            return Err(anyhow!("Versão de backup não suportada: {other}"));
        }
    };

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

fn derive_argon2id_key(
    master_password: &str,
    salt: &[u8],
    kdf: &BackupKdfParams,
) -> Result<Zeroizing<[u8; 32]>> {
    if !kdf.algorithm.eq_ignore_ascii_case("argon2id") {
        return Err(anyhow!("Algoritmo KDF não suportado: {}", kdf.algorithm));
    }
    if !(ARGON2_MIN_M_COST_KIB..=ARGON2_MAX_M_COST_KIB).contains(&kdf.m_cost)
        || !(1..=ARGON2_MAX_T_COST).contains(&kdf.t_cost)
        || !(1..=ARGON2_MAX_P_COST).contains(&kdf.p_cost)
    {
        return Err(anyhow!("Parâmetros Argon2id fora dos limites permitidos"));
    }

    let params = Argon2Params::new(kdf.m_cost, kdf.t_cost, kdf.p_cost, Some(32))
        .map_err(|e| anyhow!("Parâmetros Argon2id inválidos: {e}"))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Argon2Version::V0x13, params);

    let mut key = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(master_password.as_bytes(), salt, &mut *key)
        .map_err(|e| anyhow!("Erro ao derivar chave Argon2id: {e}"))?;
    Ok(key)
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
        slice.fill(0);
        let _ = LocalFree(Some(HLOCAL(data_out.pbData as *mut core::ffi::c_void)));
        Ok(vec)
    }
}
