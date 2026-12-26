//! The handles in a path (`/teams/{team}/heaps/{heap}/items/{item}`), found for the caller (architecture.md, Handles).
//!
//! Each extractor authenticates first, so a caller who isn't signed in gets `401` before anything else. A handle
//! that isn't well formed names nothing, so it is `404` like one nobody has.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use domain::document::{DocumentCommentNumber, DocumentNumber, VersionNumber};
use domain::handle::{Handle, ItemKey};
use domain::question::QuestionNumber;
use domain::step::StepNumber;
use domain::validation::Field;
use domain::{ItemId, TeamId};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use service::handles::HeapRef;
use service::{Principal, ServiceError};
use utoipa::IntoParams;

use crate::extract::{ApiPath, CurrentUser};
use crate::{ApiError, AppState};

/// `{team}`, for documenting paths as well as reading them.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub(crate) struct TeamParams {
    /// The team's slug.
    #[param(example = "my-team")]
    team: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub(crate) struct HeapParams {
    /// The team's slug.
    #[param(example = "my-team")]
    team: String,
    /// The heap's slug, unique within the team.
    #[param(example = "backlog")]
    heap: String,
}

/// The caller, checked first, and the parameters of the path.
pub(crate) async fn caller_and_params<P: DeserializeOwned + Send>(
    parts: &mut Parts,
    state: &AppState,
) -> Result<(Principal, P), ApiError> {
    let CurrentUser(principal) = CurrentUser::from_request_parts(parts, state).await?;
    let ApiPath(params) = ApiPath::<P>::from_request_parts(parts, state).await?;
    Ok((principal, params))
}

/// `{team}`: a team the caller belongs to.
pub(crate) struct TeamPath {
    pub principal: Principal,
    pub team_id: TeamId,
}

impl FromRequestParts<AppState> for TeamPath {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let (principal, params): (_, TeamParams) = caller_and_params(parts, state).await?;
        let team_id = state.services.resolve_team(principal, &handle(&params.team)?).await?;
        Ok(Self { principal, team_id })
    }
}

/// `{team}/heaps/{heap}`: a heap of a team the caller belongs to.
pub(crate) struct HeapPath {
    pub principal: Principal,
    pub heap: HeapRef,
}

impl FromRequestParts<AppState> for HeapPath {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let (principal, params): (_, HeapParams) = caller_and_params(parts, state).await?;
        let heap = state
            .services
            .resolve_heap(principal, &handle(&params.team)?, &handle(&params.heap)?)
            .await?;
        Ok(Self { principal, heap })
    }
}

/// Declares the path of an item, or of something of an item, and its parameters: the item's own, then those listed.
///
/// The item is found first; then each listed parameter is read by its function, where `None` is `404`. What a
/// parameter names isn't looked up: whether the item has it is the service's to say.
macro_rules! item_path {
    (
        $(#[$path_meta:meta])*
        $path:ident, $params:ident {
            $( $(#[$param_meta:meta])* $param:ident => $field:ident: $type:ty = $read:expr, )*
        }
    ) => {
        #[derive(Deserialize, IntoParams)]
        #[into_params(parameter_in = Path)]
        pub(crate) struct $params {
            /// The team's slug.
            #[param(example = "my-team")]
            team: String,
            /// The heap's slug, unique within the team.
            #[param(example = "backlog")]
            heap: String,
            /// The item's key, unique within the heap.
            #[param(example = "k3x9a")]
            item: String,
            $( $(#[$param_meta])* $param: String, )*
        }

        $(#[$path_meta])*
        pub(crate) struct $path {
            pub principal: Principal,
            pub item_id: ItemId,
            $( pub $field: $type, )*
        }

        impl FromRequestParts<AppState> for $path {
            type Rejection = ApiError;

            async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
                let (principal, params): (_, $params) = caller_and_params(parts, state).await?;
                let key = ItemKey::parse(&params.item).map_err(|_| ServiceError::NotFound)?;
                let item_id = state
                    .services
                    .resolve_item(principal, &handle(&params.team)?, &handle(&params.heap)?, key)
                    .await?;
                $( let $field = $read(&params.$param).ok_or(ServiceError::NotFound)?; )*
                Ok(Self { principal, item_id, $( $field, )* })
            }
        }
    };
}

item_path! {
    /// `{team}/heaps/{heap}/items/{item}`: an item, by its key, of a heap of a team the caller belongs to.
    ItemPath, ItemParams {}
}

item_path! {
    /// `{team}/heaps/{heap}/items/{item}/steps/{step}`: a step, by its number.
    StepPath, StepParams {
        /// The step's number within its item: a positive integer, given when the step was added.
        #[param(example = 3)]
        step => number: StepNumber = StepNumber::parse,
    }
}

item_path! {
    /// `{team}/heaps/{heap}/items/{item}/questions/{question}`: a question, by its number.
    QuestionPath, QuestionParams {
        /// The question's number within its item: a positive integer, given when the question was asked.
        #[param(example = 2)]
        question => number: QuestionNumber = QuestionNumber::parse,
    }
}

item_path! {
    /// `{team}/heaps/{heap}/items/{item}/documents/{document}`: a document, by its number.
    DocumentPath, DocumentParams {
        /// The document's number within its item: a positive integer, given when the document was published.
        #[param(example = 1)]
        document => number: DocumentNumber = DocumentNumber::parse,
    }
}

item_path! {
    /// `{team}/heaps/{heap}/items/{item}/documents/{document}/versions/{version}/blocks/{key}`: a block of a version of
    /// a document.
    DocumentBlockPath, DocumentBlockParams {
        /// The document's number within its item: a positive integer, given when the document was published.
        #[param(example = 1)]
        document => number: DocumentNumber = DocumentNumber::parse,
        /// The version's number within its document: a positive integer.
        #[param(example = 1)]
        version => version: VersionNumber = VersionNumber::parse,
        /// The block's key in that version, as in the version's `blocks`.
        #[param(example = "3f2a9c04b1de")]
        key => key: String = any_text,
    }
}

item_path! {
    /// `{team}/heaps/{heap}/items/{item}/images/{sha}`: an image, by its hash.
    ImagePath, ImageParams {
        /// The image's SHA-256, as 64 lowercase hex characters: what follows `image:` in its address.
        sha => sha: String = any_text,
    }
}

item_path! {
    /// `{team}/heaps/{heap}/items/{item}/documents/{document}/comments/{comment}`: a comment of a document, by its
    /// number.
    DocumentCommentPath, DocumentCommentParams {
        /// The document's number within its item: a positive integer, given when the document was published.
        #[param(example = 1)]
        document => number: DocumentNumber = DocumentNumber::parse,
        /// The comment's number within its document: a positive integer, given when the comment was added.
        #[param(example = 3)]
        comment => comment: DocumentCommentNumber = DocumentCommentNumber::parse,
    }
}

/// Reads a parameter that the service compares with what it has, so any text will do.
fn any_text(raw: &str) -> Option<String> {
    Some(raw.to_owned())
}

pub(crate) fn handle(raw: &str) -> Result<Handle, ServiceError> {
    Handle::parse(raw, Field::Slug).map_err(|_| ServiceError::NotFound)
}
