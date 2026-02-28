use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use rand::RngCore;

use crate::error::AppError;

/// Шифрование refresh_token алгоритмом AES-256-GCM (SEC-004).
/// Формат результата: base64(nonce || ciphertext).
pub fn encrypt_refresh_token(token: &str, hex_key: &str) -> Result<String, AppError> {
    let key_bytes = hex::decode(hex_key).map_err(|e| {
        AppError::EncryptionError(format!("Invalid hex key: {}", e))
    })?;

    let cipher = Aes256Gcm::new_from_slice(&key_bytes)
        .map_err(|e| AppError::EncryptionError(format!("Cipher init: {}", e)))?;

    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, token.as_bytes())
        .map_err(|e| AppError::EncryptionError(format!("Encrypt: {}", e)))?;

    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);

    Ok(BASE64.encode(&combined))
}

/// Расшифровка refresh_token.
pub fn decrypt_refresh_token(encrypted: &str, hex_key: &str) -> Result<String, AppError> {
    let key_bytes = hex::decode(hex_key).map_err(|e| {
        AppError::EncryptionError(format!("Invalid hex key: {}", e))
    })?;

    let cipher = Aes256Gcm::new_from_slice(&key_bytes)
        .map_err(|e| AppError::EncryptionError(format!("Cipher init: {}", e)))?;

    let combined = BASE64
        .decode(encrypted)
        .map_err(|e| AppError::EncryptionError(format!("Base64 decode: {}", e)))?;

    if combined.len() < 12 {
        return Err(AppError::EncryptionError("Ciphertext too short".into()));
    }

    let (nonce_bytes, ciphertext) = combined.split_at(12);
    let nonce = Nonce::from_slice(nonce_bytes);

    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|e| AppError::EncryptionError(format!("Decrypt: {}", e)))?;

    String::from_utf8(plaintext)
        .map_err(|e| AppError::EncryptionError(format!("UTF-8 decode: {}", e)))
}

/// Проверка истечения access_token по полю exp в JWT (SEC-005).
pub fn is_token_expired(access_token: &str) -> bool {
    use jsonwebtoken::{DecodingKey, Validation};

    #[derive(serde::Deserialize)]
    struct Claims {
        exp: Option<i64>,
    }

    // Декодирование без проверки подписи — проверяем только exp.
    let mut validation = Validation::default();
    validation.insecure_disable_signature_validation();
    validation.validate_exp = false;
    validation.validate_aud = false;

    match jsonwebtoken::decode::<Claims>(
        access_token,
        &DecodingKey::from_secret(b""),
        &validation,
    ) {
        Ok(data) => {
            if let Some(exp) = data.claims.exp {
                let now = now_unix_secs();
                exp <= now
            } else {
                true
            }
        }
        Err(_) => true,
    }
}

/// Извлечение claims из access_token без проверки подписи.
/// BFF доверяет маркеру, полученному от Keycloak напрямую.
pub fn extract_claims(access_token: &str) -> Result<TokenClaims, AppError> {
    let mut validation = jsonwebtoken::Validation::default();
    validation.insecure_disable_signature_validation();
    validation.validate_exp = false;
    validation.validate_aud = false;

    let data = jsonwebtoken::decode::<TokenClaims>(
        access_token,
        &jsonwebtoken::DecodingKey::from_secret(b""),
        &validation,
    )
    .map_err(|e| AppError::Unauthorized(format!("JWT decode: {}", e)))?;

    Ok(data.claims)
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct TokenClaims {
    pub sub: String,
    pub preferred_username: Option<String>,
    pub email: Option<String>,
    pub exp: Option<i64>,
    pub realm_access: Option<RealmAccess>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct RealmAccess {
    pub roles: Vec<String>,
}

fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// Результат обмена refresh_token (PERF-OPT-005: вынесено из middleware).
pub struct RefreshResult {
    pub access_token: String,
    pub encrypted_refresh_token: String,
    pub expires_at: i64,
}

/// Обмен refresh_token на новую пару access_token + refresh_token через Keycloak (SEC-005).
pub async fn exchange_refresh_token(
    oauth_client: &oauth2::basic::BasicClient,
    _http_client: &reqwest::Client,
    encrypted_rt: &str,
    encryption_key: &str,
) -> Result<RefreshResult, AppError> {
    let refresh_token_str = decrypt_refresh_token(encrypted_rt, encryption_key)?;

    let token_response = oauth_client
        .exchange_refresh_token(&oauth2::RefreshToken::new(refresh_token_str))
        .request_async(oauth2::reqwest::async_http_client)
        .await
        .map_err(|e| AppError::TokenRefreshFailed(format!("Refresh token exchange: {}", e)))?;

    let new_access_token = oauth2::TokenResponse::access_token(&token_response)
        .secret()
        .clone();
    let new_refresh_token = oauth2::TokenResponse::refresh_token(&token_response)
        .map(|rt| rt.secret().clone());

    let claims = extract_claims(&new_access_token)?;

    let new_encrypted_rt = if let Some(new_rt) = new_refresh_token {
        encrypt_refresh_token(&new_rt, encryption_key)?
    } else {
        encrypted_rt.to_string()
    };

    Ok(RefreshResult {
        access_token: new_access_token,
        encrypted_refresh_token: new_encrypted_rt,
        expires_at: claims.exp.unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD as BASE64, Engine};

    const TEST_KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    // --- SEC-004: шифрование/расшифровка refresh_token (AES-256-GCM) ---

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let token = "test-refresh-token-value";
        let encrypted = encrypt_refresh_token(token, TEST_KEY).unwrap();
        let decrypted = decrypt_refresh_token(&encrypted, TEST_KEY).unwrap();
        assert_eq!(token, decrypted);
    }

    #[test]
    fn decrypt_with_wrong_key_fails() {
        let token = "test-refresh-token-value";
        let encrypted = encrypt_refresh_token(token, TEST_KEY).unwrap();
        let wrong_key = "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";
        assert!(decrypt_refresh_token(&encrypted, wrong_key).is_err());
    }

    #[test]
    fn encrypt_produces_unique_ciphertext() {
        let token = "same-token";
        let e1 = encrypt_refresh_token(token, TEST_KEY).unwrap();
        let e2 = encrypt_refresh_token(token, TEST_KEY).unwrap();
        assert_ne!(e1, e2, "AES-256-GCM: каждое шифрование обязано использовать уникальный nonce");
    }

    #[test]
    fn decrypt_short_ciphertext_fails() {
        let short = BASE64.encode(b"tooshort");
        assert!(decrypt_refresh_token(&short, TEST_KEY).is_err());
    }

    #[test]
    fn decrypt_invalid_base64_fails() {
        assert!(decrypt_refresh_token("not-valid-base64!!!", TEST_KEY).is_err());
    }

    #[test]
    fn encrypt_with_invalid_hex_key_fails() {
        assert!(encrypt_refresh_token("token", "not-hex").is_err());
    }

    #[test]
    fn encrypt_with_wrong_length_key_fails() {
        assert!(encrypt_refresh_token("token", "aabbccdd").is_err());
    }

    #[test]
    fn encrypt_empty_token() {
        let encrypted = encrypt_refresh_token("", TEST_KEY).unwrap();
        let decrypted = decrypt_refresh_token(&encrypted, TEST_KEY).unwrap();
        assert_eq!("", decrypted);
    }

    #[test]
    fn encrypt_long_token() {
        let token = "a]".repeat(10_000);
        let encrypted = encrypt_refresh_token(&token, TEST_KEY).unwrap();
        let decrypted = decrypt_refresh_token(&encrypted, TEST_KEY).unwrap();
        assert_eq!(token, decrypted);
    }

    // --- SEC-005: проверка истечения access_token ---

    fn build_test_jwt(exp: i64) -> String {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(format!(
            r#"{{"sub":"user1","exp":{},"preferred_username":"test","realm_access":{{"roles":["prothetic_user"]}}}}"#,
            exp
        ));
        format!("{}.{}.{}", header, payload, URL_SAFE_NO_PAD.encode("sig"))
    }

    #[test]
    fn is_token_expired_returns_true_for_past_exp() {
        let past = now_unix_secs() - 60;
        let jwt = build_test_jwt(past);
        assert!(is_token_expired(&jwt));
    }

    #[test]
    fn is_token_expired_returns_false_for_future_exp() {
        let future = now_unix_secs() + 3600;
        let jwt = build_test_jwt(future);
        assert!(!is_token_expired(&jwt));
    }

    #[test]
    fn is_token_expired_returns_true_for_invalid_jwt() {
        assert!(is_token_expired("not.a.jwt"));
    }

    #[test]
    fn is_token_expired_returns_true_for_empty_string() {
        assert!(is_token_expired(""));
    }

    // --- SEC-005: извлечение claims ---

    #[test]
    fn extract_claims_returns_sub_and_roles() {
        let future = now_unix_secs() + 3600;
        let jwt = build_test_jwt(future);
        let claims = extract_claims(&jwt).unwrap();
        assert_eq!(claims.sub, "user1");
        assert_eq!(
            claims.preferred_username.as_deref(),
            Some("test")
        );
        let roles = claims.realm_access.unwrap().roles;
        assert!(roles.contains(&"prothetic_user".to_string()));
    }

    #[test]
    fn extract_claims_fails_for_invalid_jwt() {
        assert!(extract_claims("garbage").is_err());
    }

    // --- SEC-010: TTL access_token = 120 секунд ---

    #[test]
    fn token_with_120s_ttl_is_not_expired_within_window() {
        let exp = now_unix_secs() + 120;
        let jwt = build_test_jwt(exp);
        assert!(!is_token_expired(&jwt));
    }

    #[test]
    fn token_with_120s_ttl_is_expired_after_window() {
        let exp = now_unix_secs() - 1;
        let jwt = build_test_jwt(exp);
        assert!(is_token_expired(&jwt));
    }
}
