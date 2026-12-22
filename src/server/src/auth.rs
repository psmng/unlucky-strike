//! Admin login on the existing Django `auth_user` table, signed session
//! cookies and CSRF tokens.
//!
//! Passwords stay in Django's `pbkdf2_sha256$iterations$salt$hash` format, so
//! existing accounts keep working without a reset.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use rand::Rng;
use sha2::Sha256;
use sqlx::PgPool;

pub const SESSION_COOKIE: &str = "us_session";
pub const CSRF_COOKIE: &str = "csrftoken";
/// How long a sign-in lasts, counted from the sign-in itself.
pub const SESSION_DAYS: i64 = 30;
const NEW_HASH_ITERATIONS: u32 = 870_000;

#[derive(Clone, Debug, serde::Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub is_staff: bool,
    pub is_superuser: bool,
    #[serde(skip)]
    pub password: String,
}

impl User {
    pub fn can_admin(&self) -> bool {
        self.is_staff
    }
}

pub fn verify_password(password: &str, encoded: &str) -> bool {
    let parts: Vec<&str> = encoded.splitn(4, '$').collect();
    if parts.len() != 4 || parts[0] != "pbkdf2_sha256" {
        return false;
    }
    let Ok(iterations) = parts[1].parse::<u32>() else { return false };
    let Ok(expected) = STANDARD.decode(parts[3]) else { return false };
    let mut out = vec![0u8; expected.len().max(32)];
    out.truncate(expected.len());
    if pbkdf2::pbkdf2::<Hmac<Sha256>>(password.as_bytes(), parts[2].as_bytes(), iterations, &mut out).is_err() {
        return false;
    }
    constant_eq(&out, &expected)
}

pub fn make_password(password: &str) -> String {
    let salt = random_token(22);
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2::<Hmac<Sha256>>(password.as_bytes(), salt.as_bytes(), NEW_HASH_ITERATIONS, &mut out).expect("pbkdf2");
    format!("pbkdf2_sha256${NEW_HASH_ITERATIONS}${salt}${}", STANDARD.encode(out))
}

/// PBKDF2 at 870,000 rounds takes about a second of CPU on the Raspberry
/// Pi. Hashing runs off the async workers and one at a time, so a burst of
/// login attempts (bots) cannot tie up every core and stall the whole site.
static HASHING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// Hash compared against when the username does not exist, so a miss costs
/// the same as a wrong password. Made once, not on every attempt.
static DUMMY_HASH: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| make_password("unused-dummy-password"));

/// [`verify_password`] on a blocking thread, one check at a time.
pub async fn verify_password_async(password: &str, encoded: Option<&str>) -> bool {
    let Ok(_permit) = HASHING.acquire().await else { return false };
    let (password, encoded) = (password.to_string(), encoded.map(String::from));
    tokio::task::spawn_blocking(move || {
        let ok = verify_password(&password, encoded.as_deref().unwrap_or(DUMMY_HASH.as_str()));
        ok && encoded.is_some()
    })
    .await
    .unwrap_or(false)
}

/// [`make_password`] on a blocking thread, one at a time.
pub async fn make_password_async(password: &str) -> anyhow::Result<String> {
    let _permit = HASHING.acquire().await?;
    let password = password.to_string();
    Ok(tokio::task::spawn_blocking(move || make_password(&password)).await?)
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn random_token(len: usize) -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut rng = rand::rng();
    (0..len).map(|_| CHARS[rng.random_range(0..CHARS.len())] as char).collect()
}

fn sign(secret: &str, data: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac");
    mac.update(b"unluckystrike.session:");
    mac.update(data.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// A short fingerprint of the password hash: changing the password logs out
/// every existing session.
fn password_fingerprint(secret: &str, password_hash: &str) -> String {
    sign(secret, password_hash)[..12].to_string()
}

pub fn session_value(secret: &str, user: &User) -> String {
    let expires = chrono::Utc::now().timestamp() + SESSION_DAYS * 86_400;
    let data = format!("{}:{}:{}", user.id, expires, password_fingerprint(secret, &user.password));
    format!("{}.{}", URL_SAFE_NO_PAD.encode(&data), sign(secret, &data))
}

pub fn session_cookie(secret: &str, user: &User, secure: bool) -> String {
    format!(
        "{SESSION_COOKIE}={}; Path=/; Max-Age={}; HttpOnly; SameSite=Lax{}",
        session_value(secret, user),
        SESSION_DAYS * 86_400,
        if secure { "; Secure" } else { "" }
    )
}

pub fn clear_session_cookie() -> String {
    format!("{SESSION_COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax")
}

pub fn csrf_cookie(token: &str, secure: bool) -> String {
    format!("{CSRF_COOKIE}={token}; Path=/; Max-Age=31449600; SameSite=Lax{}", if secure { "; Secure" } else { "" })
}

pub fn csrf_matches(cookie: &str, submitted: &str) -> bool {
    !cookie.is_empty() && constant_eq(cookie.as_bytes(), submitted.as_bytes())
}

pub async fn load_user(db: &PgPool, id: i64) -> Option<User> {
    sqlx::query_as::<_, (i64, String, bool, bool, String)>(
        "SELECT id::int8, username, is_staff, is_superuser, password FROM auth_user WHERE id = $1 AND is_active",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
    .map(|(id, username, is_staff, is_superuser, password)| User { id, username, is_staff, is_superuser, password })
}

/// User for a session cookie value, if the signature, expiry and password
/// fingerprint are all valid.
pub async fn user_from_session(db: &PgPool, secret: &str, value: &str) -> Option<User> {
    let (data_b64, signature) = value.split_once('.')?;
    let data = String::from_utf8(URL_SAFE_NO_PAD.decode(data_b64).ok()?).ok()?;
    if !constant_eq(sign(secret, &data).as_bytes(), signature.as_bytes()) {
        return None;
    }
    let mut parts = data.splitn(3, ':');
    let id: i64 = parts.next()?.parse().ok()?;
    let expires: i64 = parts.next()?.parse().ok()?;
    let fingerprint = parts.next()?;
    if expires < chrono::Utc::now().timestamp() {
        return None;
    }
    let user = load_user(db, id).await?;
    if password_fingerprint(secret, &user.password) != fingerprint {
        return None;
    }
    Some(user)
}

pub async fn authenticate(db: &PgPool, username: &str, password: &str) -> Option<User> {
    let row = sqlx::query_as::<_, (i64,)>("SELECT id::int8 FROM auth_user WHERE username = $1 AND is_active")
        .bind(username)
        .fetch_optional(db)
        .await
        .ok()
        .flatten();
    let user = match row {
        Some((id,)) => load_user(db, id).await?,
        None => {
            // Spend the same time as a real check.
            verify_password_async(password, None).await;
            return None;
        }
    };
    if !verify_password_async(password, Some(&user.password)).await {
        return None;
    }
    let _ = sqlx::query("UPDATE auth_user SET last_login = now() WHERE id = $1").bind(user.id).execute(db).await;
    Some(user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_lasts_thirty_days() {
        let user = User { id: 1, username: "a".into(), is_staff: true, is_superuser: true, password: "p".into() };
        assert!(session_cookie("secret", &user, true).contains("; Max-Age=2592000; "));
        let value = session_value("secret", &user);
        let data = String::from_utf8(URL_SAFE_NO_PAD.decode(value.split_once('.').unwrap().0).unwrap()).unwrap();
        let expires: i64 = data.split(':').nth(1).unwrap().parse().unwrap();
        assert!((expires - chrono::Utc::now().timestamp() - 30 * 86_400).abs() < 5);
    }

    #[test]
    fn verifies_django_hashes() {
        // Generated by Django's make_password("secret-pass") with 1000 iterations.
        let encoded = "pbkdf2_sha256$1000$salt1234$oFH9SHn1+HNLrYclRBe3YReZy/9STPF7fs8JtOh8qVI=";
        let ours = {
            let mut out = [0u8; 32];
            pbkdf2::pbkdf2::<Hmac<Sha256>>(b"secret-pass", b"salt1234", 1000, &mut out).unwrap();
            format!("pbkdf2_sha256$1000$salt1234${}", STANDARD.encode(out))
        };
        assert_eq!(ours, encoded);
        assert!(verify_password("secret-pass", encoded));
        assert!(!verify_password("wrong", encoded));
    }

    #[tokio::test]
    async fn checks_passwords_off_the_async_workers() {
        let encoded = "pbkdf2_sha256$1000$salt1234$oFH9SHn1+HNLrYclRBe3YReZy/9STPF7fs8JtOh8qVI=";
        assert!(verify_password_async("secret-pass", Some(encoded)).await);
        assert!(!verify_password_async("wrong", Some(encoded)).await);
    }
}
