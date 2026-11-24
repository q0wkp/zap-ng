// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

const TEST_TOKEN: &str = "test_token_for_crypto";

#[test]
fn test_encrypt_decrypt_roundtrip() {
    let plaintext = "my_secret_password";
    let encrypted = encrypt(TEST_TOKEN, plaintext).unwrap();
    let decrypted = decrypt(TEST_TOKEN, &encrypted).unwrap();
    assert_eq!(decrypted, plaintext);
}

#[test]
fn test_same_token_same_result() {
    let encrypted = encrypt(TEST_TOKEN, "secret").unwrap();
    let decrypted = decrypt(TEST_TOKEN, &encrypted).unwrap();
    assert_eq!(decrypted, "secret");
}

#[test]
fn test_empty_string() {
    let encrypted = encrypt(TEST_TOKEN, "").unwrap();
    let decrypted = decrypt(TEST_TOKEN, &encrypted).unwrap();
    assert_eq!(decrypted, "");
}

#[test]
fn test_decrypt_invalid_base64() {
    let result = decrypt(TEST_TOKEN, "!!!not-base64!!!");
    assert!(result.is_err());
}

#[test]
fn test_decrypt_data_too_short() {
    // 8 bytes < 12 bytes (nonce size)
    let short = BASE64.encode(&[0u8; 8]);
    let result = decrypt(TEST_TOKEN, &short);
    assert!(result.is_err());
}

#[test]
fn test_decrypt_wrong_ciphertext() {
    // 12 bytes nonce + 1 byte garbage
    let data = vec![0u8; 13];
    let encoded = BASE64.encode(&data);
    let result = decrypt(TEST_TOKEN, &encoded);
    assert!(result.is_err());
}

#[test]
fn test_encrypt_produces_different_ciphertexts() {
    let plaintext = "same_input";
    let e1 = encrypt(TEST_TOKEN, plaintext).unwrap();
    let e2 = encrypt(TEST_TOKEN, plaintext).unwrap();
    // 不同 nonce 应产生不同密文
    assert_ne!(e1, e2);
    // 但都能正确解密
    assert_eq!(decrypt(TEST_TOKEN, &e1).unwrap(), plaintext);
    assert_eq!(decrypt(TEST_TOKEN, &e2).unwrap(), plaintext);
}

#[test]
fn test_encrypt_unicode() {
    let plaintext = "你好世界🌍";
    let encrypted = encrypt(TEST_TOKEN, plaintext).unwrap();
    let decrypted = decrypt(TEST_TOKEN, &encrypted).unwrap();
    assert_eq!(decrypted, plaintext);
}

#[test]
fn test_encrypt_long_string() {
    let plaintext = "a".repeat(10_000);
    let encrypted = encrypt(TEST_TOKEN, &plaintext).unwrap();
    let decrypted = decrypt(TEST_TOKEN, &encrypted).unwrap();
    assert_eq!(decrypted, plaintext);
}

#[test]
fn test_different_tokens_produce_different_keys() {
    let plaintext = "secret_data";
    let encrypted = encrypt("token_alpha", plaintext).unwrap();
    let result = decrypt("token_beta", &encrypted);
    assert!(result.is_err(), "不同 token 解密应该失败");
}

#[test]
fn test_empty_token_roundtrip() {
    let plaintext = "secret_data";
    let encrypted = encrypt("", plaintext).unwrap();
    let decrypted = decrypt("", &encrypted).unwrap();
    assert_eq!(decrypted, plaintext);
}

#[test]
fn test_derive_key_deterministic() {
    let key1 = derive_key("my_token");
    let key2 = derive_key("my_token");
    assert_eq!(key1, key2, "相同 token 应派生出相同密钥");
}

#[test]
fn test_derive_key_different_tokens() {
    let key1 = derive_key("token_a");
    let key2 = derive_key("token_b");
    assert_ne!(key1, key2, "不同 token 应派生出不同密钥");
}

#[test]
fn test_decrypt_exact_nonce_size() {
    // 恰好 12 字节（仅 nonce，无密文），AES-GCM 解密应失败
    let data = vec![0u8; 12];
    let encoded = BASE64.encode(&data);
    let result = decrypt(TEST_TOKEN, &encoded);
    assert!(result.is_err());
}

#[test]
fn test_decrypt_tampered_ciphertext() {
    let encrypted = encrypt(TEST_TOKEN, "hello").unwrap();
    let mut combined = BASE64.decode(&encrypted).unwrap();
    // 篡改 nonce 后的一个字节
    combined[12] ^= 0xFF;
    let tampered = BASE64.encode(&combined);
    let result = decrypt(TEST_TOKEN, &tampered);
    assert!(result.is_err(), "篡改后的密文应解密失败");
}

#[test]
fn test_crypto_error_display_encrypt() {
    let err = CryptoError::Encrypt("something went wrong".to_string());
    assert_eq!(format!("{err}"), "Encryption failed: something went wrong");
}

#[test]
fn test_crypto_error_display_decrypt() {
    let err = CryptoError::Decrypt("bad data".to_string());
    assert_eq!(format!("{err}"), "Decryption failed: bad data");
}

#[test]
fn test_encrypt_with_special_char_token() {
    let token = "tok\0en\nwith\tspecial";
    let plaintext = "secret";
    let encrypted = encrypt(token, plaintext).unwrap();
    let decrypted = decrypt(token, &encrypted).unwrap();
    assert_eq!(decrypted, plaintext);
}

#[test]
fn test_encrypt_whitespace_token() {
    let token = "   ";
    let plaintext = "data";
    let encrypted = encrypt(token, plaintext).unwrap();
    let decrypted = decrypt(token, &encrypted).unwrap();
    assert_eq!(decrypted, plaintext);
}

#[test]
fn test_encrypt_very_long_token() {
    let token = "x".repeat(10_000);
    let plaintext = "short";
    let encrypted = encrypt(&token, plaintext).unwrap();
    let decrypted = decrypt(&token, &encrypted).unwrap();
    assert_eq!(decrypted, plaintext);
}
