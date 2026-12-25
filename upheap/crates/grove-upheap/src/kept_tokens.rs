//! The tokens made on the web app's Account page, kept over a restart: the database starts empty each time, and a worker
//! on another machine has nobody to give it a new one. Only their hashes are in the file, which only the owner can read.

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use domain::{PersonalTokenId, Timestamp, UserId};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use store::DatabaseConnection;
use store::personal_tokens::{NewPersonalToken, insert_personal_token, list_live_personal_tokens};

pub const PATHS: &str = "/api/v1/me/personal-tokens";

#[derive(Serialize, Deserialize)]
struct Kept {
    id: uuid::Uuid,
    name: String,
    hash: String,
    created_at: i64,
    expires_at: Option<i64>,
}

pub struct KeptTokens {
    file: PathBuf,
    db: DatabaseConnection,
    owner: UserId,
    /// The owner's own, which the Keychain keeps.
    own: PersonalTokenId,
    /// Held from reading the tokens until the file is written, so an older list never replaces a newer one.
    turn: tokio::sync::Mutex<()>,
}

#[derive(Debug, thiserror::Error)]
pub enum KeptError {
    #[error("the file of the tokens: {0}")]
    File(#[from] io::Error),
    #[error(transparent)]
    Store(#[from] store::StoreError),
}

fn file(home: &Path) -> PathBuf {
    home.join(".local/state/typed-graph/upheap-tokens.json")
}

/// Puts the tokens of the file in the database. One that has ended since is put there too, and refused as ended.
pub async fn load(home: &Path, db: &DatabaseConnection, owner: UserId) -> Result<(), KeptError> {
    let text = match std::fs::read(file(home)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let kept: Vec<Kept> = serde_json::from_slice(&text).map_err(io::Error::from)?;
    for one in kept {
        let time = |millis| Timestamp::from_millis(millis).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData));
        let token = NewPersonalToken {
            id: PersonalTokenId::from_uuid(one.id),
            user_id: owner,
            name: &one.name,
            token_hash: &one.hash,
            created_at: time(one.created_at)?,
            expires_at: one.expires_at.map(time).transpose()?,
        };
        insert_personal_token(db, &token).await?;
    }
    Ok(())
}

impl KeptTokens {
    pub fn new(home: &Path, db: DatabaseConnection, owner: UserId, own: PersonalTokenId) -> KeptTokens {
        KeptTokens {
            file: file(home),
            db,
            owner,
            own,
            turn: tokio::sync::Mutex::new(()),
        }
    }

    async fn save(&self, now: Timestamp) -> Result<(), KeptError> {
        let _turn = self.turn.lock().await;
        let live = list_live_personal_tokens(&self.db, self.owner, now).await?;
        let kept: Vec<_> = live
            .into_iter()
            .filter(|token| token.id != self.own)
            .map(|token| Kept {
                id: *token.id.as_uuid(),
                name: token.name,
                hash: token.token_hash,
                created_at: token.created_at.as_millis(),
                expires_at: token.expires_at.map(Timestamp::as_millis),
            })
            .collect();
        let folder = self.file.parent().unwrap_or(&self.file);
        std::fs::create_dir_all(folder)?;
        // Its mode is 0600.
        let mut new = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer(&mut new, &kept).map_err(io::Error::from)?;
        new.flush()?;
        new.persist(&self.file).map_err(|e| e.error)?;
        Ok(())
    }
}

/// After a token was made or revoked, keeps those there are. When that fails the answer says so: a token would be gone
/// after a restart, or worse, a revoked one back.
pub async fn keep(
    State((tokens, services)): State<(Arc<KeptTokens>, service::Services)>,
    request: Request,
    next: Next,
) -> Response {
    let changes = request.uri().path().starts_with(PATHS) && !matches!(*request.method(), Method::GET | Method::HEAD);
    let response = next.run(request).await;
    if changes
        && response.status().is_success()
        && let Err(error) = tokens.save(services.now()).await
    {
        tracing::error!(%error, "the tokens can't be kept for the next start");
        return api::ApiError::Internal("the tokens can't be kept for the next start").into_response();
    }
    response
}
