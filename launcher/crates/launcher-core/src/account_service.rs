//! Signing in to a Lodestone account with a Minecraft account (`services/connect`,
//! README.md "Protocol (v3): accounts").
//!
//! Mojang gives every player a certificate for signed chat: its signature over the
//! player's UUID and an RSA key pair ([`PlayerCertificate`]). The launcher signs the
//! service's challenge with that key, and with this computer's person key. The
//! Minecraft token goes to Mojang only, never to Lodestone's service.

use aws_lc_rs::{rand::SystemRandom, rsa::KeyPair, signature::RSA_PKCS1_SHA256};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use http_client::{HttpClient, Method};
use lodestone_connect::{Service, friend::crypto::PersonKey};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::{
    Secret,
    auth::Endpoints,
    http::{self, RequestError, Response},
};

/// What the person key's signature is for ([`PersonKey::sign`]).
const SIGN_IN_CONTEXT: &str = "account sign-in";

/// Why signing in to a Lodestone account failed. Never holds a token or a key.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AccountError {
    #[error("network error: {0}")]
    Network(String),
    /// Mojang gave no certificate: the Minecraft token expired (401), or the account
    /// may not chat.
    #[error("Mojang gave no player certificate (HTTP {0})")]
    NoCertificate(u16),
    #[error("Mojang's player certificate couldn't be read: {0}")]
    BadCertificate(&'static str),
    /// The service said no: its error code and message.
    #[error("{message} ({code})")]
    Refused { code: String, message: String },
    #[error("unexpected answer from Lodestone's service (HTTP {0})")]
    Unexpected(u16),
}

impl AccountError {
    /// Whether the session has ended, so this computer must sign in again.
    pub fn signed_out(&self) -> bool {
        matches!(self, Self::Refused { code, .. } if code == "signed_out")
    }
}

pub(crate) fn network(err: RequestError) -> AccountError {
    AccountError::Network(err.to_string())
}

pub(crate) fn request(err: anyhow::Error) -> AccountError {
    AccountError::Network(err.to_string())
}

/// A player's chat key and Mojang's signature on it. Lasts about two days; kept in
/// memory only.
pub struct PlayerCertificate {
    /// The public key, as SPKI.
    public_key: Vec<u8>,
    key: KeyPair,
    /// Mojang's signature over the UUID, the expiry and the public key.
    signature: Vec<u8>,
    expires_at_ms: i64,
}

impl std::fmt::Debug for PlayerCertificate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlayerCertificate")
            .field("expires_at_ms", &self.expires_at_ms)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CertificateResponse {
    key_pair: PemKeyPair,
    public_key_signature_v2: String,
    expires_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PemKeyPair {
    private_key: String,
    public_key: String,
}

/// The bytes in a PEM block. Mojang labels these "RSA PRIVATE KEY" and "RSA PUBLIC KEY",
/// but they hold PKCS#8 and SPKI, so the labels aren't read.
fn pem_bytes(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("-----"))
        .collect();
    BASE64.decode(body).ok().filter(|bytes| !bytes.is_empty())
}

impl PlayerCertificate {
    /// Asks Mojang for the certificate of the player `minecraft_token` is for.
    pub async fn fetch(
        client: &dyn HttpClient,
        endpoints: &Endpoints,
        minecraft_token: &Secret,
    ) -> Result<Self, AccountError> {
        let url = http::join(&endpoints.minecraft, "player/certificates");
        let request = http::with_body(
            Method::POST,
            &url,
            minecraft_token,
            "application/json",
            Vec::new(),
        )
        .map_err(request)?;
        let response = http::send(client, request).await.map_err(network)?;
        if !response.is_success() {
            return Err(AccountError::NoCertificate(response.status));
        }
        Self::from_response(&response)
    }

    fn from_response(response: &Response) -> Result<Self, AccountError> {
        use AccountError::BadCertificate;
        let body: CertificateResponse = response
            .json()
            .map_err(|_| BadCertificate("a field is missing"))?;
        let private_key = pem_bytes(&body.key_pair.private_key)
            .ok_or(BadCertificate("the private key isn't PEM"))?;
        Ok(Self {
            public_key: pem_bytes(&body.key_pair.public_key)
                .ok_or(BadCertificate("the public key isn't PEM"))?,
            key: KeyPair::from_pkcs8(&private_key)
                .map_err(|_| BadCertificate("the private key isn't an RSA key"))?,
            signature: BASE64
                .decode(&body.public_key_signature_v2)
                .map_err(|_| BadCertificate("the signature isn't base64"))?,
            expires_at_ms: chrono::DateTime::parse_from_rfc3339(&body.expires_at)
                .map_err(|_| BadCertificate("the expiry isn't a time"))?
                .timestamp_millis(),
        })
    }

    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, AccountError> {
        let mut signature = vec![0; self.key.public_modulus_len()];
        self.key
            .sign(
                &RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                message,
                &mut signature,
            )
            .map_err(|_| AccountError::BadCertificate("the key can't sign"))?;
        Ok(signature)
    }
}

/// This computer's session with a Lodestone account.
#[derive(Debug)]
pub struct AccountSession {
    /// The Minecraft UUID the account is.
    pub account: Uuid,
    pub token: Secret,
}

#[derive(Deserialize)]
struct ChallengeAnswer {
    challenge: String,
}

#[derive(Deserialize)]
struct SessionAnswer {
    account: Uuid,
    token: String,
}

#[derive(Deserialize)]
struct MeAnswer {
    account: Uuid,
}

#[derive(Deserialize)]
struct ErrorAnswer {
    error: String,
    message: String,
}

pub(crate) fn answer<T: serde::de::DeserializeOwned>(
    response: &Response,
) -> Result<T, AccountError> {
    if response.is_success() {
        return response
            .json()
            .map_err(|_| AccountError::Unexpected(response.status));
    }
    Err(match response.json::<ErrorAnswer>() {
        Ok(ErrorAnswer { error, message }) => AccountError::Refused {
            code: error,
            message,
        },
        Err(_) => AccountError::Unexpected(response.status),
    })
}

/// What both keys sign. The service's address is in it, so a service can't pass on
/// another's challenge and use the answer there.
fn sign_in_message(service: &Service, challenge: &str, player: &Uuid, device: &str) -> String {
    format!(
        "lodestone-account-sign-in-v1\n{}\n{challenge}\n{}\n{device}",
        service.base_url(),
        player.simple()
    )
}

/// Signs this computer (its person key) in to `player`'s Lodestone account.
pub async fn sign_in(
    client: &dyn HttpClient,
    service: &Service,
    player: Uuid,
    certificate: &PlayerCertificate,
    device: &PersonKey,
) -> Result<AccountSession, AccountError> {
    let base = service.base_url();
    let ask = http::json(&format!("{base}/v3/sign-in/challenge"), &json!({})).map_err(request)?;
    let ChallengeAnswer { challenge } = answer(&http::send(client, ask).await.map_err(network)?)?;

    let device_key = device.public().to_hex();
    let message = sign_in_message(service, &challenge, &player, &device_key);
    let body = json!({
        "uuid": player.simple().to_string(),
        "certificate": {
            "public_key": BASE64.encode(&certificate.public_key),
            "expires_at": certificate.expires_at_ms,
            "signature": BASE64.encode(&certificate.signature),
        },
        "challenge": challenge,
        "signature": BASE64.encode(certificate.sign(message.as_bytes())?),
        "device": device_key,
        "device_signature": BASE64.encode(device.sign(SIGN_IN_CONTEXT, message.as_bytes())),
    });
    let sign_in = http::json(&format!("{base}/v3/sign-in"), &body).map_err(request)?;
    let SessionAnswer { account, token } =
        answer(&http::send(client, sign_in).await.map_err(network)?)?;
    Ok(AccountSession {
        account,
        token: Secret::new(token),
    })
}

/// Deletes the account `token` is signed in to: its friends, requests and sessions.
pub async fn delete_account(
    client: &dyn HttpClient,
    service: &Service,
    token: &Secret,
) -> Result<(), AccountError> {
    let url = format!("{}/v3/account", service.base_url());
    let delete = http::without_body(Method::DELETE, &url, token).map_err(request)?;
    let _: serde_json::Value = answer(&http::send(client, delete).await.map_err(network)?)?;
    Ok(())
}

/// Which account `token` is signed in to.
pub async fn me(
    client: &dyn HttpClient,
    service: &Service,
    token: &Secret,
) -> Result<Uuid, AccountError> {
    let get = http::get(&format!("{}/v3/me", service.base_url()), Some(token)).map_err(request)?;
    let MeAnswer { account } = answer(&http::send(client, get).await.map_err(network)?)?;
    Ok(account)
}

/// Ends the session `token` is.
pub async fn sign_out(
    client: &dyn HttpClient,
    service: &Service,
    token: &Secret,
) -> Result<(), AccountError> {
    let url = format!("{}/v3/session", service.base_url());
    let delete = http::without_body(Method::DELETE, &url, token).map_err(request)?;
    let _: serde_json::Value = answer(&http::send(client, delete).await.map_err(network)?)?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};
    use futures::executor::block_on;

    use super::*;

    /// A certificate as Mojang answers it, signed by a key made for these tests
    /// (`tests/fixtures/player_certificate/make.sh`).
    const CERTIFICATE: &str = include_str!("../tests/fixtures/player_certificate/certificate.json");
    const PLAYER: &str = "069a79f444e94726a5befca90e38aaf5";

    fn certificate() -> PlayerCertificate {
        PlayerCertificate::from_response(&Response {
            status: 200,
            body: CERTIFICATE.into(),
        })
        .unwrap()
    }

    #[test]
    fn reads_and_signs_with_mojangs_certificate() {
        let certificate = certificate();
        assert_eq!(certificate.expires_at_ms, 4_102_444_800_123);
        assert_eq!(certificate.public_key.len(), 294);
        let signature = certificate.sign(b"hello").unwrap();
        UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, &certificate.public_key)
            .verify(b"hello", &signature)
            .unwrap();
    }

    #[test]
    fn a_damaged_certificate_is_an_error() {
        for body in ["{}", "", &CERTIFICATE.replace("4", "!")] {
            let response = Response {
                status: 200,
                body: body.into(),
            };
            assert!(matches!(
                PlayerCertificate::from_response(&response),
                Err(AccountError::BadCertificate(_))
            ));
        }
    }

    #[test]
    fn debug_shows_no_key() {
        let shown = format!("{:?}", certificate());
        assert_eq!(
            shown,
            "PlayerCertificate { expires_at_ms: 4102444800123, .. }"
        );
    }

    /// A new session at the local Worker `ACCOUNT_TEST_SERVICE` names, if any. Each has a
    /// computer key of its own, but they share the one test account.
    pub(crate) fn local_session() -> Option<(Service, AccountSession)> {
        let Ok(service) = std::env::var("ACCOUNT_TEST_SERVICE") else {
            eprintln!("skipped: ACCOUNT_TEST_SERVICE isn't set");
            return None;
        };
        let service = Service::from_setting(&service).unwrap();
        let client = http::default_client().unwrap();
        let player = Uuid::parse_str(PLAYER).unwrap();
        let device = PersonKey::generate().unwrap();
        let certificate = certificate();
        let session = sign_in(&*client, &service, player, &certificate, &device);
        let session = block_on(session).unwrap();
        Some((service, session))
    }

    /// The whole sign-in against the real Worker, run locally with the tests' key:
    /// `npx wrangler dev --local --var "TEST_CERTIFICATE_KEY:$(cat .../mojang-key.txt)"`
    /// in services/connect, then `ACCOUNT_TEST_SERVICE=http://127.0.0.1:8787`.
    #[test]
    fn signs_in_to_a_local_worker() {
        let Ok(service) = std::env::var("ACCOUNT_TEST_SERVICE") else {
            eprintln!("skipped: ACCOUNT_TEST_SERVICE isn't set");
            return;
        };
        let service = Service::from_setting(&service).unwrap();
        let client = http::default_client().unwrap();
        let player = Uuid::parse_str(PLAYER).unwrap();
        let device = PersonKey::generate().unwrap();
        block_on(async {
            let session = sign_in(&*client, &service, player, &certificate(), &device)
                .await
                .unwrap();
            assert_eq!(session.account, player);
            assert_eq!(me(&*client, &service, &session.token).await, Ok(player));
            sign_out(&*client, &service, &session.token).await.unwrap();
            let after = me(&*client, &service, &session.token).await;
            assert!(
                matches!(after, Err(AccountError::Refused { code, .. }) if code == "signed_out")
            );

            // someone else's UUID with this certificate
            let other = sign_in(&*client, &service, Uuid::nil(), &certificate(), &device).await;
            assert!(
                matches!(other, Err(AccountError::Refused { code, .. }) if code == "certificate_invalid")
            );
        });
    }
}
