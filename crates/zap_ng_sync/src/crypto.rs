// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

//! AES-256-GCM 加密/解密模块
//!
// author: logic
// date: 2026-05-26

use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use sha2::{Digest, Sha256};
use thiserror::Error;

/// 加密/解密错误
#[derive(Debug, Error)]
pub enum CryptoError {
    /// 加密失败
    #[error("Encryption failed: {0}")]
    Encrypt(String),
    /// 解密失败
    #[error("Decryption failed: {0}")]
    Decrypt(String),
}

/// 基于用户 Token 派生 32 字节密钥
fn derive_key(token: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    let intermediate: [u8; 32] = hasher.finalize().into();
    let mut hasher2 = Sha256::new();
    hasher2.update(&intermediate);
    hasher2.finalize().into()
}

/// 使用 AES-256-GCM 加密明文，返回 Base64 编码的 nonce+ciphertext
///
/// 使用用户 Token 派生加密密钥
pub fn encrypt(token: &str, plaintext: &str) -> Result<String, CryptoError> {
    let key = derive_key(token);
    let cipher =
        Aes256Gcm::new_from_slice(&key).map_err(|e| CryptoError::Encrypt(e.to_string()))?;
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let ciphertext = cipher
        .encrypt(&nonce, plaintext.as_bytes())
        .map_err(|e| CryptoError::Encrypt(e.to_string()))?;
    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(&nonce);
    combined.extend_from_slice(&ciphertext);
    Ok(BASE64.encode(&combined))
}

/// 解密 Base64 编码的 nonce+ciphertext
///
/// 使用用户 Token 派生解密密钥（必须与加密时一致）
pub fn decrypt(token: &str, encoded: &str) -> Result<String, CryptoError> {
    let key = derive_key(token);
    let combined = BASE64
        .decode(encoded)
        .map_err(|e| CryptoError::Decrypt(e.to_string()))?;
    if combined.len() < 12 {
        return Err(CryptoError::Decrypt("Data is too short".to_string()));
    }
    let (nonce_bytes, ciphertext) = combined.split_at(12);
    let nonce = Nonce::from_slice(nonce_bytes);
    let cipher =
        Aes256Gcm::new_from_slice(&key).map_err(|e| CryptoError::Decrypt(e.to_string()))?;
    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|e| CryptoError::Decrypt(e.to_string()))?;
    String::from_utf8(plaintext).map_err(|e| CryptoError::Decrypt(e.to_string()))
}

#[cfg(test)]
#[path = "crypto_tests.rs"]
mod tests;
