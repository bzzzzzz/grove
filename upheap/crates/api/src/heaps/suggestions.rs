//! Changes to a heap that agents suggest.

use api_types::heaps::{HeapDto, HeapLinkDto};
use api_types::suggestions::{
    AcceptSuggestionDto, DismissSuggestionDto, DismissedSuggestionDto, HeapSuggestionDto, HeapSuggestionListDto,
    LineChangeDto, SuggestHeapChangeDto, SuggestedLinkDto,
};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use domain::due::describe_since;
use domain::suggestion::HeapMaterial;
use domain::text::Context;
use domain::{SuggestionId, Timestamp};
use jiff::tz::TimeZone;
use serde::Deserialize;
use service::ServiceError;
use service::suggestions::{NewSuggestion, SuggestionView};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::to_heap_dto;
use crate::dto::{to_item_heap_dto, to_item_origin_dto};
use crate::error::Problem;
use crate::extract::{ApiJson, ApiPath, ClientTimeZone, IfMatch, TimeZoneHeader};
use crate::paths::{HeapParams, HeapPath};
use crate::{ApiError, AppState};

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_suggestions, suggest_change))
        .routes(routes!(accept_suggestion))
        .routes(routes!(dismiss_suggestion))
}

/// `{suggestion}` in a path below the heap's.
#[derive(Deserialize)]
struct SuggestionPathId {
    suggestion: Uuid,
}

pub(crate) fn to_suggestion_dto(view: SuggestionView, as_of: Timestamp, tz: &TimeZone) -> HeapSuggestionDto {
    let text = |context: Option<&Context>| context.map(|context| context.as_str().to_owned());
    let suggestion = view.suggestion;
    HeapSuggestionDto {
        id: *suggestion.id.as_uuid(),
        heap: to_item_heap_dto(&view.heap, &view.team),
        heap_version: view.heap.version.get(),
        why: suggestion.why.as_str().to_owned(),
        item: view.item.map(to_item_origin_dto),
        created_at: suggestion.created_at.as_millis(),
        created_label: describe_since(suggestion.created_at, as_of, tz),
        conflict: view.applied.conflict,
        lines: view.lines.into_iter().map(LineChangeDto::from).collect(),
        link_changes: suggestion
            .links
            .into_iter()
            .map(|suggested| SuggestedLinkDto {
                name: suggested.link.name().to_owned(),
                url: suggested.link.url().to_owned(),
                was: suggested.was,
            })
            .collect(),
        current_context: text(view.heap.context.as_ref()),
        context: text(view.applied.to.context.as_ref()),
        links: view.applied.to.links.iter().map(HeapLinkDto::from).collect(),
    }
}

/// The changes to the heap that agents suggest and that wait for you, and the last ones you dismissed.
#[utoipa::path(get, path = "/teams/{team}/heaps/{heap}/suggestions", tag = "heaps", security(("session" = [])),
    params(HeapParams, TimeZoneHeader),
    responses((status = 200, body = HeapSuggestionListDto), (status = 404, body = Problem)))]
async fn list_suggestions(
    State(state): State<AppState>,
    path: HeapPath,
    ClientTimeZone(tz): ClientTimeZone,
) -> Result<Json<HeapSuggestionListDto>, ApiError> {
    let found = state
        .services
        .list_heap_suggestions(path.principal, path.heap.heap_id)
        .await?;
    let as_of = state.services.now();
    Ok(Json(HeapSuggestionListDto {
        suggestions: found
            .open
            .into_iter()
            .map(|view| to_suggestion_dto(view, as_of, &tz))
            .collect(),
        dismissed: found
            .dismissed
            .into_iter()
            .filter_map(|suggestion| {
                let ended = suggestion.ended?;
                Some(DismissedSuggestionDto {
                    why: suggestion.why.as_str().to_owned(),
                    because: ended.because.map(|because| because.as_str().to_owned()),
                    dismissed_label: describe_since(ended.at, as_of, &tz),
                })
            })
            .collect(),
    }))
}

/// Suggests a change to the heap's context and links, in a run or its review (`Upheap-Run`, `Upheap-Review` or a run's
/// token): for the heap of the run's item or one above it. The person accepts, edits or dismisses it, and the item
/// doesn't wait for that. A run and a review have one each for a heap: a second replaces the first while that waits.
#[utoipa::path(post, path = "/teams/{team}/heaps/{heap}/suggestions", tag = "heaps", security(("session" = [])),
    params(HeapParams, TimeZoneHeader), request_body = SuggestHeapChangeDto,
    responses(
        (status = 201, body = HeapSuggestionDto),
        (status = 403, description = "`run_suggest_elsewhere`: the heap is neither the item's nor above it", body = Problem),
        (status = 404, body = Problem),
        (status = 409, description = "`not_in_run`, `run_over`, `review_over` or `heap_archived`", body = Problem),
        (status = 422, description = "Invalid fields, or `nothing_suggested`: the heap already says that", body = Problem),
    ))]
async fn suggest_change(
    State(state): State<AppState>,
    path: HeapPath,
    ClientTimeZone(tz): ClientTimeZone,
    ApiJson(body): ApiJson<SuggestHeapChangeDto>,
) -> Result<(StatusCode, Json<HeapSuggestionDto>), ApiError> {
    let (context, links, why) = body.to_parts().map_err(ServiceError::from)?;
    let view = state
        .services
        .suggest_heap_change(path.principal, path.heap.heap_id, NewSuggestion { context, links, why })
        .await?;
    let dto = to_suggestion_dto(view, state.services.now(), &tz);
    Ok((StatusCode::CREATED, Json(dto)))
}

/// Accepts a suggestion: the heap gets the change, together with what you changed elsewhere in it since. With `edited`
/// it gets that instead, and the heap's `version` goes in `If-Match`. Answers with the heap.
#[utoipa::path(post, path = "/teams/{team}/heaps/{heap}/suggestions/{suggestion}/accept", tag = "heaps",
    security(("session" = [])),
    params(HeapParams, ("suggestion" = Uuid, Path, description = "The suggestion's ID"),
        ("If-Match" = Option<String>, Header, description = "The heap's `version`, with `edited` only")),
    request_body = AcceptSuggestionDto,
    responses(
        (status = 200, body = HeapDto),
        (status = 404, body = Problem),
        (status = 409, description = "`suggestion_ended`, `suggestion_conflict` (the same part has changed since: send it `edited`), `version_conflict` or `heap_archived`", body = Problem),
        (status = 422, description = "Invalid fields", body = Problem),
        (status = 428, description = "`version_required`, with `edited`", body = Problem),
    ))]
async fn accept_suggestion(
    State(state): State<AppState>,
    path: HeapPath,
    ApiPath(id): ApiPath<SuggestionPathId>,
    expected: Option<IfMatch>,
    ApiJson(body): ApiJson<AcceptSuggestionDto>,
) -> Result<Json<HeapDto>, ApiError> {
    let edited = match body.edited {
        Some(edited) => {
            let IfMatch(expected) = expected.ok_or(ApiError::VersionRequired)?;
            let (context, links) = edited.to_parts().map_err(ServiceError::from)?;
            Some((HeapMaterial { context, links }, expected))
        }
        None => None,
    };
    let id = SuggestionId::from_uuid(id.suggestion);
    let view = state
        .services
        .accept_suggestion(path.principal, path.heap.heap_id, id, edited)
        .await?;
    Ok(Json(to_heap_dto(view)))
}

/// Dismisses a suggestion. `because` is shown to the runs that come after it in this heap and under it.
#[utoipa::path(post, path = "/teams/{team}/heaps/{heap}/suggestions/{suggestion}/dismiss", tag = "heaps",
    security(("session" = [])),
    params(HeapParams, ("suggestion" = Uuid, Path, description = "The suggestion's ID")),
    request_body = DismissSuggestionDto,
    responses(
        (status = 204),
        (status = 404, body = Problem),
        (status = 409, description = "`suggestion_ended` or `heap_archived`", body = Problem),
        (status = 422, description = "A too long `because`", body = Problem),
    ))]
async fn dismiss_suggestion(
    State(state): State<AppState>,
    path: HeapPath,
    ApiPath(id): ApiPath<SuggestionPathId>,
    ApiJson(body): ApiJson<DismissSuggestionDto>,
) -> Result<StatusCode, ApiError> {
    let because = body.to_because().map_err(ServiceError::from)?;
    let id = SuggestionId::from_uuid(id.suggestion);
    state
        .services
        .dismiss_suggestion(path.principal, path.heap.heap_id, id, because)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
