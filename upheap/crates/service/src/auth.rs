//! The owner's account and web sessions.
//!
//! Session tokens are 256-bit random values. The client holds the token; the database holds only its SHA-256,
//! so a leaked database can't be used to sign in. Nobody signs in with a password: a session starts from a one-time
//! link only the person with a personal token can ask for ([`Services::start_session`]).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use domain::Timestamp;
use domain::handle::Handle;
use domain::text::Name;
use domain::user::{DisplayName, Email, User};
use domain::validation::Field;
use rand::RngCore;
use sha2::{Digest, Sha256};
use store::{StoreError, TransactionTrait};

use crate::{Principal, ServiceError, Services};

/// A session token as sent to the client. Never log it.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionToken(String);

impl SessionToken {
    pub fn from_client(raw: String) -> Self {
        Self(raw)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    fn generate() -> Self {
        Self(random_token())
    }

    pub(crate) fn to_hash(&self) -> String {
        sha256_hex(&self.0)
    }
}

impl std::fmt::Debug for SessionToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionToken(<redacted>)")
    }
}

/// A personal token or a run token, as its holder presents it. Never log it.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenSecret(String);

impl TokenSecret {
    pub fn from_client(raw: String) -> Self {
        Self(raw)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for TokenSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TokenSecret(<redacted>)")
    }
}

/// A new session for a signed-in user.
#[derive(Debug)]
pub struct SessionGrant {
    pub token: SessionToken,
    pub user: User,
    pub expires_at: Timestamp,
}

/// What a new account is made from.
pub struct NewAccount<'a> {
    pub email: &'a str,
    /// Becomes the slug of their personal team, and never changes.
    pub username: &'a str,
    pub display_name: &'a str,
}

impl Services {
    /// Creates an account with its personal team and heap. Nobody signs in to it with a password: the caller gives it
    /// a way in. A taken username fails with [`ServiceError::HandleTaken`], and a taken address with
    /// [`ServiceError::EmailTaken`].
    ///
    /// The team is named after the user and takes their username as its slug, and the user is its owner. Its first
    /// heap is `personal`.
    pub async fn create_account(&self, account: NewAccount<'_>) -> Result<User, ServiceError> {
        let email = Email::parse(account.email)?;
        let username = Handle::parse(account.username, Field::Username)?;
        let display_name = DisplayName::parse(account.display_name)?;
        let team_name = Name::parse(display_name.as_str())?;

        let now = self.now();
        let txn = self.db.begin().await.map_err(StoreError::from)?;
        let made = self
            .insert_personal_user(&txn, email, username, display_name, team_name, now)
            .await?;
        txn.commit().await.map_err(StoreError::from)?;

        tracing::info!(user_id = %made.user.id, team_id = %made.team.id, heap_id = %made.heap.id, "account created");
        Ok(made.user)
    }

    /// Resolves a session token to its user. Fails with [`ServiceError::Unauthenticated`] when the session is
    /// unknown or expired.
    pub async fn authenticate_session(&self, token: &SessionToken) -> Result<Principal, ServiceError> {
        let user_id = store::sessions::find_session_user(&self.db, &token.to_hash(), self.now())
            .await?
            .ok_or(ServiceError::Unauthenticated)?;
        Ok(Principal {
            user_id,
            run: None,
            review: None,
        })
    }

    /// Starts a web session for `user_id`, who has proved who they are by a one-time link only they could ask for.
    /// Fails with [`ServiceError::NotFound`] for a user there isn't.
    pub async fn start_session(&self, user_id: domain::UserId) -> Result<SessionGrant, ServiceError> {
        let user = store::users::find_user(&self.db, user_id)
            .await?
            .ok_or(ServiceError::NotFound)?;
        let grant = self.open_session(user, self.now()).await?;
        self.delete_expired_sessions().await;
        tracing::info!(user_id = %grant.user.id, "session started");
        Ok(grant)
    }

    /// Ends the session. Ending an unknown session succeeds.
    pub async fn sign_out(&self, token: &SessionToken) -> Result<(), ServiceError> {
        store::sessions::delete_session(&self.db, &token.to_hash()).await?;
        Ok(())
    }

    /// Housekeeping after a session starts: deletes a few sessions that have expired. A few per session keep up with
    /// the sessions that start. A failure is logged and never fails the sign-in.
    async fn delete_expired_sessions(&self) {
        const BATCH: u64 = 10;
        if let Err(error) = store::sessions::delete_expired_sessions(&self.db, self.now(), BATCH).await {
            tracing::warn!(%error, "can't delete expired sessions");
        }
    }

    /// Opens a session for the user. Sets nothing else about them.
    async fn open_session(&self, user: User, now: Timestamp) -> Result<SessionGrant, ServiceError> {
        let token = SessionToken::generate();
        let expires_at = now
            .checked_add(self.settings.session_ttl)
            .ok_or(ServiceError::Invalid(domain::ValidationError::TimestampOutOfRange))?;
        store::sessions::insert_session(&self.db, &token.to_hash(), user.id, now, expires_at).await?;
        Ok(SessionGrant {
            token,
            user,
            expires_at,
        })
    }
}

/// A new random 256-bit token, base64url without padding: the form of session tokens and of the secrets of personal
/// and run tokens.
pub(crate) fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The SHA-256 of `value` in lowercase hex: what is stored in place of a token, so a leaked database can't be used
/// to sign in.
pub(crate) fn sha256_hex(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
