use argon2::password_hash::{rand_core::OsRng, SaltString};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// Admin credentials
#[derive(Debug, Clone)]
pub struct Credentials {
    pub username: String,
    password_hash: String,
}

impl Credentials {
    /// Create credentials from plain password
    pub fn from_password(username: String, password: &str) -> Result<Self, String> {
        let salt = SaltString::generate(&mut OsRng);
        let argon2 = Argon2::default();
        let password_hash = argon2
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| format!("Failed to hash password: {}", e))?
            .to_string();

        Ok(Self {
            username,
            password_hash,
        })
    }

    /// Verify a password against the stored hash
    pub fn verify_password(&self, password: &str) -> bool {
        let parsed_hash = match PasswordHash::new(&self.password_hash) {
            Ok(hash) => hash,
            Err(_) => return false,
        };

        Argon2::default()
            .verify_password(password.as_bytes(), &parsed_hash)
            .is_ok()
    }
}

/// Login attempt record for rate limiting
#[derive(Debug)]
struct LoginAttempt {
    count: u32,
    first_attempt: Instant,
    blocked_until: Option<Instant>,
}

/// Admin authentication manager
#[derive(Clone)]
pub struct AdminAuth {
    credentials: Arc<RwLock<Option<Credentials>>>,
    /// Track failed login attempts by username for rate limiting
    failed_attempts: Arc<RwLock<HashMap<String, LoginAttempt>>>,
}

impl AdminAuth {
    /// Create new auth manager
    pub fn new(credentials: Option<Credentials>) -> Self {
        Self {
            credentials: Arc::new(RwLock::new(credentials)),
            failed_attempts: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Set or update credentials
    pub async fn set_credentials(&self, credentials: Credentials) {
        *self.credentials.write().await = Some(credentials);
    }

    /// Verify login credentials with rate limiting
    pub async fn verify(&self, username: &str, password: &str) -> Result<(), String> {
        // Check rate limit first
        {
            let mut attempts = self.failed_attempts.write().await;
            if let Some(attempt) = attempts.get(username) {
                if let Some(blocked_until) = attempt.blocked_until {
                    if Instant::now() < blocked_until {
                        return Err("Too many failed attempts. Please try again later.".to_string());
                    }
                }
            }
        }

        // Verify credentials
        let creds = self.credentials.read().await;
        let Some(ref stored_creds) = *creds else {
            return Err("Admin not configured".to_string());
        };

        if stored_creds.username != username {
            self.record_failed_attempt(username).await;
            return Err("Invalid username or password".to_string());
        }

        if !stored_creds.verify_password(password) {
            self.record_failed_attempt(username).await;
            return Err("Invalid username or password".to_string());
        }

        // Success - clear failed attempts
        self.failed_attempts.write().await.remove(username);
        Ok(())
    }

    /// Record a failed login attempt and apply rate limiting
    async fn record_failed_attempt(&self, username: &str) {
        let mut attempts = self.failed_attempts.write().await;
        let now = Instant::now();

        let attempt = attempts
            .entry(username.to_string())
            .or_insert(LoginAttempt {
                count: 0,
                first_attempt: now,
                blocked_until: None,
            });

        // Reset if more than 15 minutes have passed since first attempt
        if now.duration_since(attempt.first_attempt) > Duration::from_secs(15 * 60) {
            attempt.count = 1;
            attempt.first_attempt = now;
            attempt.blocked_until = None;
        } else {
            attempt.count += 1;

            // Block after 5 failed attempts within 15 minutes
            if attempt.count >= 5 {
                attempt.blocked_until = Some(now + Duration::from_secs(5 * 60));
                // Block for 5 minutes
            }
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_password_hashing_and_verification() {
        let creds = Credentials::from_password("admin".to_string(), "secret123").unwrap();

        assert!(creds.verify_password("secret123"));
        assert!(!creds.verify_password("wrong"));
        assert!(!creds.verify_password(""));
    }

    #[tokio::test]
    async fn test_auth_verification() {
        let creds = Credentials::from_password("admin".to_string(), "secret123").unwrap();
        let auth = AdminAuth::new(Some(creds));

        assert!(auth.verify("admin", "secret123").await.is_ok());
        assert!(auth.verify("admin", "wrong").await.is_err());
        assert!(auth.verify("wronguser", "secret123").await.is_err());
    }

    #[tokio::test]
    async fn test_rate_limiting() {
        let creds = Credentials::from_password("admin".to_string(), "secret123").unwrap();
        let auth = AdminAuth::new(Some(creds));

        // Make 5 failed attempts
        for _ in 0..5 {
            let _ = auth.verify("admin", "wrong").await;
        }

        // 6th attempt should be blocked
        let result = auth.verify("admin", "wrong").await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Too many failed attempts"));

        // Even correct password should be blocked
        let result = auth.verify("admin", "secret123").await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Too many failed attempts"));
    }

    #[tokio::test]
    async fn test_successful_login_clears_attempts() {
        let creds = Credentials::from_password("admin".to_string(), "secret123").unwrap();
        let auth = AdminAuth::new(Some(creds));

        // Make 3 failed attempts
        for _ in 0..3 {
            let _ = auth.verify("admin", "wrong").await;
        }

        // Successful login
        assert!(auth.verify("admin", "secret123").await.is_ok());

        // Should be able to try again without being blocked
        assert!(auth.verify("admin", "secret123").await.is_ok());
    }
}
