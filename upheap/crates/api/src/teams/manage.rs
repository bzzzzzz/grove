//! Changing teams: creating and renaming them.

use api_types::teams::{CreateNamedDto, TeamDto, TeamPatchDto};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use domain::handle::Handle;
use domain::text::Name;
use domain::validation::Field;
use service::ServiceError;
use service::teams::TeamPatch;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::{to_name, to_slug, to_team_dto};
use crate::dto::IfMatchHeader;
use crate::error::Problem;
use crate::extract::{ApiJson, CurrentUser, IfMatch};
use crate::paths::{TeamParams, TeamPath};
use crate::{ApiError, AppState};

/// Every route but `PATCH /teams/{team}`, which `super` registers with the `GET` on its path.
pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(create_team))
}

fn to_team_patch(body: &TeamPatchDto) -> Result<TeamPatch, ServiceError> {
    Ok(TeamPatch {
        name: body.name.as_deref().map(Name::parse).transpose()?,
        slug: body
            .slug
            .as_deref()
            .map(|raw| Handle::parse(raw, Field::Slug))
            .transpose()?,
    })
}

/// Creates a team. The team starts without heaps.
#[utoipa::path(post, path = "/teams", tag = "teams", security(("session" = [])), request_body = CreateNamedDto,
    responses(
        (status = 201, body = TeamDto),
        (status = 409, description = "`handle_taken` (`field` `slug`), by a team or a username", body = Problem),
        (status = 422, description = "Invalid fields, or `invalid_handle` with a `hint`", body = Problem),
    ))]
async fn create_team(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ApiJson(body): ApiJson<CreateNamedDto>,
) -> Result<(StatusCode, Json<TeamDto>), ApiError> {
    let detail = state
        .services
        .create_team(principal, to_name(&body)?, to_slug(&body)?)
        .await?;
    Ok((StatusCode::CREATED, Json(to_team_dto(detail))))
}

/// Renames the team or changes its slug. Send the team's `version` in `If-Match`.
#[utoipa::path(patch, path = "/teams/{team}", tag = "teams", security(("session" = [])),
    params(TeamParams, IfMatchHeader), request_body = TeamPatchDto,
    responses(
        (status = 200, body = TeamDto),
        (status = 404, body = Problem),
        (status = 409, description = "`version_conflict`, `handle_taken` (`field` `slug`), `personal_team` or `team_group_managed` (a new slug)", body = Problem),
        (status = 422, description = "Invalid fields, or `invalid_handle` with a `hint`", body = Problem),
        (status = 428, description = "`version_required`", body = Problem),
    ))]
pub(super) async fn update_team(
    State(state): State<AppState>,
    path: TeamPath,
    IfMatch(expected): IfMatch,
    ApiJson(body): ApiJson<TeamPatchDto>,
) -> Result<Json<TeamDto>, ApiError> {
    let detail = state
        .services
        .update_team(path.principal, path.team_id, to_team_patch(&body)?, expected)
        .await?;
    Ok(Json(to_team_dto(detail)))
}
