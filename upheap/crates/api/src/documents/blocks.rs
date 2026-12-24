//! Serving an HTML block of a document as a page of its own, for the web app to show in a sandboxed frame.

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use domain::document::BlockKind;
use grove_local::{asked_by_frame, html_block};
use service::ServiceError;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::error::Problem;
use crate::paths::{DocumentBlockParams, DocumentBlockPath};
use crate::{ApiError, AppState};

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(read_block))
}

/// An `html` block of a version of a document, as a page: the content of its fence, then what closes a comment, a tag or
/// a `<textarea>` it leaves open, so the script after it isn't read as text, then a script that reports the page's
/// height to the window that frames it. Its own scripts don't run, and it is in a sandbox with no origin, so
/// nothing in it acts as the reader. `{document}` and `{version}` are numbers, `{key}` is the block's key in that
/// version. Only a block of kind `frame` is served: no other kind is ever sent as HTML.
///
/// Only to a frame (`Sec-Fetch-Dest: iframe`): opened as the page of a tab, the block would be the top of it, and no
/// sandbox stops a page navigating its own tab, so it could send what a reader types in it to any site. In a frame,
/// the web app's `frame-src 'self'` stops that. Anything else gets a 404; the web app shows a block full width in a
/// frame of its own page.
#[utoipa::path(get, path = "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/versions/{version}/blocks/{key}", tag = "items", security(("session" = [])),
    params(DocumentBlockParams),
    responses(
        (status = 200, description = "The block's HTML, with `Content-Security-Policy` with `sandbox allow-scripts`, `default-src 'none'`, a `script-src` that allows only the page's own height script by its hash, inline styles, `data:` images and `frame-ancestors 'self'`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer` and `Cache-Control: private, no-cache`",
            body = String, content_type = "text/html"),
        (status = 404, description = "No such item, document or version, no block with that key in the version, a block that isn't an `html` block, or a request not made by a frame (`Sec-Fetch-Dest` other than `iframe`)", body = Problem),
    ))]
async fn read_block(
    State(state): State<AppState>,
    path: DocumentBlockPath,
    request: HeaderMap,
) -> Result<Response, ApiError> {
    if !asked_by_frame(&request) {
        return Err(ServiceError::NotFound.into());
    }
    let view = state
        .services
        .read_document_version(path.principal, path.item_id, path.number, Some(path.version))
        .await?;
    let block = view
        .blocks
        .iter()
        .find(|block| block.block.kind == BlockKind::Frame && block.block.key.as_str() == path.key)
        .ok_or(ServiceError::NotFound)?;
    Ok(html_block::response(&block.text))
}
