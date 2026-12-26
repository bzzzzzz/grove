//! The signed-in user, their teams and heaps.

pub(crate) mod history;
pub(crate) mod personal_tokens;

use api_types::agents::{ResultRowDto, ResultsDto, ResultsQuery, RunLinkDto};
use api_types::audit::{AcrossHeapsAuditDto, AcrossHeapsAuditEntryDto, AcrossHeapsAuditQuery};
use api_types::common::{HeapSummaryDto, ItemActionDto, ItemRefDto};
use api_types::heaps::RemoveAgentQuery;
use api_types::items::{
    AcrossHeapsClosedDto, AcrossHeapsClosedItemDto, AcrossHeapsClosedQuery, AcrossHeapsItemDto, AcrossHeapsListDto,
    AcrossHeapsQuery, SearchQuery, SearchResultsDto, SearchRowDto,
};
use api_types::me::{HeapOverviewDto, ItemOpeningPutDto, MeActionDto, MeDto, MePatchDto, TeamDto, UserDto};
use api_types::waiting::{
    WaitingBlockerDto, WaitingDto, WaitingItemDto, WaitingLeftTeamDto, WaitingRowDto, WaitingRowKindDto,
    WaitingStuckDto,
};
use api_types::work::{AgentDto, AgentHeapChangeDto, AgentHeapsDto, AgentLimitDto, AgentsDto};
use api_types::workers::AgentWorkerDto;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use domain::due::{describe_ago, describe_at, describe_date, describe_moments_ago, describe_until};
use domain::item::Item;
use domain::run::{RunReached, describe_limit_window, limit_held_until};
use domain::turn::Goal;
use domain::user::DisplayName;
use domain::worker::WorkerEnd;
use domain::{RunId, TeamId, Timestamp};
use jiff::tz::TimeZone;
use service::across_heaps::AcrossHeapsEntry;
use service::agents::{ReachedCursor, ResultRow};
use service::audit_log::AuditRequest;
use service::me::{HeapOverview, MeView, TeamView};
use service::waiting::{WaitingRow, WaitingSubject};
use service::workers::Worker;
use service::{Principal, ServiceError};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::cursor::{format_cursor, parse_cursor};
use crate::dto::{
    IfMatchHeader, parse_timestamp, to_agent_heap_dtos, to_blocker_gone_dto, to_item_dto, to_item_heap_dto,
    to_question_dto, to_ranked_dto, to_turn_dto,
};
use crate::error::Problem;
use crate::extract::{ApiJson, ApiPath, ApiQuery, ClientTimeZone, CurrentUser, IfMatch, TimeZoneHeader};
use crate::heaps::{to_agent_heap_change_dto, to_suggestion_dto};
use crate::{ApiError, AppState};

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_me, update_me))
        .routes(routes!(set_item_opening))
        .routes(routes!(get_waiting))
        .routes(routes!(get_agent_heaps))
        .routes(routes!(get_agents))
        .routes(routes!(remove_agent))
        .routes(routes!(get_results))
        .routes(routes!(get_items))
        .routes(routes!(get_closed_items))
        .routes(routes!(get_audit))
        .routes(routes!(get_search))
}

/// What `GET /me` answers for `me`.
fn to_me_dto(me: MeView) -> MeDto {
    let allowed_actions = vec![MeActionDto::SignOut, MeActionDto::CreateTeam];
    let team = |view: TeamView| TeamDto {
        id: *view.team.id.as_uuid(),
        slug: view.team.slug.to_string(),
        name: view.team.name.as_str().to_owned(),
        personal: view.team.is_personal(),
        heaps: view.heaps.iter().map(to_heap_overview_dto).collect(),
    };
    MeDto {
        user: UserDto::from(&me.user),
        teams: me.teams.into_iter().map(team).collect(),
        allowed_actions,
        default_heap: me.default_heap.map(|id| *id.as_uuid()),
        item_opening: me.item_opening.into(),
    }
}

fn to_heap_overview_dto(overview: &HeapOverview) -> HeapOverviewDto {
    HeapOverviewDto {
        heap: HeapSummaryDto::from(&overview.heap),
        open_count: overview.open_count,
        total_open_count: overview.total_open_count,
        parent_id: overview.heap.parent_id.map(|id| *id.as_uuid()),
    }
}

/// The signed-in user with their teams and heaps.
#[utoipa::path(get, path = "/me", tag = "me", security(("session" = [])),
    responses((status = 200, body = MeDto), (status = 401, description = "`unauthenticated`", body = Problem)))]
async fn get_me(State(state): State<AppState>, CurrentUser(principal): CurrentUser) -> Result<Json<MeDto>, ApiError> {
    Ok(Json(to_me_dto(state.services.load_me(principal).await?)))
}

/// Changes the signed-in user's display name. Send the user's `version` in `If-Match`.
#[utoipa::path(patch, path = "/me", tag = "me", security(("session" = [])),
    params(IfMatchHeader), request_body = MePatchDto,
    responses(
        (status = 200, body = UserDto),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 409, description = "`version_conflict`", body = Problem),
        (status = 422, body = Problem),
        (status = 428, description = "`version_required`", body = Problem),
    ))]
async fn update_me(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    IfMatch(expected): IfMatch,
    ApiJson(body): ApiJson<MePatchDto>,
) -> Result<Json<UserDto>, ApiError> {
    let display_name = DisplayName::parse(&body.display_name).map_err(ServiceError::from)?;
    let user = state
        .services
        .update_display_name(principal, display_name, expected)
        .await?;
    Ok(Json(UserDto::from(&user)))
}

/// Sets how the signed-in user opens items from a list on a tablet or a wide screen. No `If-Match`: the request says
/// what the setting should end up as, so repeating it is safe. Setting the way the user already has succeeds.
#[utoipa::path(put, path = "/me/item-opening", tag = "me", security(("session" = [])),
    request_body = ItemOpeningPutDto,
    responses(
        (status = 204),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 422, description = "`value_unknown`: a way to open items this server doesn't know", body = Problem),
    ))]
async fn set_item_opening(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ApiJson(body): ApiJson<ItemOpeningPutDto>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .set_item_opening(principal, body.item_opening.try_into().map_err(ServiceError::from)?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn to_waiting_row_dto(row: WaitingRow, as_of: Timestamp, tz: &TimeZone) -> WaitingRowDto {
    let (kind, question, stuck, blocker, left_team) = match row.subject {
        WaitingSubject::Question(question) => (
            WaitingRowKindDto::Question,
            Some(to_question_dto(*question, as_of, tz)),
            None,
            None,
            None,
        ),
        WaitingSubject::Stuck(stuck) => (
            WaitingRowKindDto::Stuck,
            None,
            Some(WaitingStuckDto {
                failed_runs: stuck.failed_runs,
                reason: stuck.reason,
                goal: stuck.goal.into(),
                allowed_actions: stuck.allowed_actions.into_iter().map(ItemActionDto::from).collect(),
            }),
            None,
            None,
        ),
        // A blocker in another team is never named, so the row has no blocker, only what the caller may do.
        WaitingSubject::BlockerGone(gone) => match gone.blocker {
            Some(blocker) => (
                WaitingRowKindDto::BlockerGone,
                None,
                None,
                Some(WaitingBlockerDto {
                    item: ItemRefDto::from(blocker),
                    gone: to_blocker_gone_dto(gone.gone),
                    allowed_actions: gone.allowed_actions.into_iter().map(ItemActionDto::from).collect(),
                }),
                None,
            ),
            None => (
                WaitingRowKindDto::BlockerLeftTeam,
                None,
                None,
                None,
                Some(WaitingLeftTeamDto {
                    allowed_actions: gone.allowed_actions.into_iter().map(ItemActionDto::from).collect(),
                }),
            ),
        },
    };
    WaitingRowDto {
        kind,
        item: WaitingItemDto {
            turn: row.turn.map(|turn| to_turn_dto(turn, as_of, tz)),
            with_agent: row.with_agent,
            ..to_resting_item_dto(&row.item)
        },
        heap: to_item_heap_dto(&row.heap, &row.team),
        heap_priority: row.priority.get(),
        question,
        stuck,
        blocker,
        left_team,
        step_title: row.step_title.map(|title| title.as_str().to_owned()),
    }
}

/// The heaps your agent takes work from: those in your set that are of teams you are a member of now, archived ones
/// included, ordered by team slug then heap slug. Read-only.
#[utoipa::path(get, path = "/me/agent-heaps", tag = "me", security(("session" = [])),
    responses((status = 200, body = AgentHeapsDto), (status = 401, description = "`unauthenticated`", body = Problem)))]
async fn get_agent_heaps(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
) -> Result<Json<AgentHeapsDto>, ApiError> {
    let heaps = state.services.list_agent_heaps(principal).await?;
    Ok(Json(AgentHeapsDto {
        heaps: to_agent_heap_dtos(&heaps),
    }))
}

/// Your agents, ordered by name then ID, each with its own heaps: each is made by the first claim, or the first write
/// of an own heap, that names it. Agents you removed are not listed. Read-only.
#[utoipa::path(get, path = "/me/agents", tag = "me", security(("session" = [])), params(TimeZoneHeader),
    responses((status = 200, body = AgentsDto), (status = 401, description = "`unauthenticated`", body = Problem)))]
async fn get_agents(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ClientTimeZone(tz): ClientTimeZone,
) -> Result<Json<AgentsDto>, ApiError> {
    let agents = state.services.list_agents(principal).await?;
    let workers = state.services.list_workers(principal);
    let as_of = state.services.now();
    Ok(Json(AgentsDto {
        agents: agents
            .iter()
            .map(|view| AgentDto {
                id: *view.agent.id.as_uuid(),
                name: view.agent.name.as_str().to_owned(),
                created_at: view.agent.created_at.as_millis(),
                last_claim_at: view.agent.last_claim_at.map(|at| at.as_millis()),
                last_claim_label: view.agent.last_claim_at.map(|at| describe_ago(at, as_of, &tz)),
                heaps: to_agent_heap_dtos(&view.heaps),
                last_limit: view.last_limit.as_ref().map(|limit| {
                    let held_until = limit_held_until(limit.at, limit.resets_at, view.agent.last_claim_at, as_of);
                    AgentLimitDto {
                        at: limit.at.as_millis(),
                        resets_at: limit.resets_at.map(|at| at.as_millis()),
                        window: limit.window.clone(),
                        item: limit.item.as_ref().map(|(item, _, _)| item.clone().into()),
                        heap: limit.item.as_ref().map(|(_, heap, team)| to_item_heap_dto(heap, team)),
                        held: held_until.is_some(),
                        window_label: describe_limit_window(limit.window.as_deref()).to_owned(),
                        ago_label: describe_ago(limit.at, as_of, &tz),
                        at_label: describe_at(limit.at, as_of, &tz),
                        resets_label: held_until.map(|at| describe_until(at, as_of, &tz)),
                    }
                }),
                worker: workers
                    .get(&view.agent.id)
                    .map(|worker| to_agent_worker_dto(worker, as_of, &tz)),
            })
            .collect(),
    }))
}

fn to_agent_worker_dto(worker: &Worker, as_of: Timestamp, tz: &TimeZone) -> AgentWorkerDto {
    AgentWorkerDto {
        since_label: describe_date(worker.made_at, as_of, tz),
        heard_label: describe_moments_ago(worker.heard_at, as_of, tz),
        expires_label: match worker.end {
            WorkerEnd::At(end) => Some(describe_date(end, as_of, tz)),
            WorkerEnd::WhenIdle => None,
        },
        other_version: worker
            .version
            .clone()
            .filter(|version| version != grove_person::VERSION),
        signed_out_of: worker.signed_out_of.iter().copied().map(Into::into).collect(),
    }
}

/// Removes your agent of this name (percent-encoded in the path): all its own heaps are taken out and it is no longer
/// listed. Its runs keep their record. A claim or a write of an own heap that names it again brings it back with no
/// own heaps. `404` for a name that is none of your agents, or one already removed.
///
/// Without `take_back`, an agent whose heaps hold your items that the rest of your agents' heaps (the default set and
/// the other agents' own heaps) don't reach is not removed: the answer has `changed: false` and lists what would be
/// taken back now (`taken_back`) and what finishes its run first (`finishing`). With `take_back` the agent is
/// removed and the `taken_back` turns are taken back, as when taking a heap out of its own heaps. `heaps` is empty.
#[utoipa::path(delete, path = "/me/agents/{agent}", tag = "me", security(("session" = [])),
    params(("agent" = String, Path, description = "The agent's name, percent-encoded"), RemoveAgentQuery),
    responses(
        (status = 200, body = AgentHeapChangeDto),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 404, body = Problem),
    ))]
async fn remove_agent(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ApiPath(name): ApiPath<String>,
    ApiQuery(query): ApiQuery<RemoveAgentQuery>,
) -> Result<Json<AgentHeapChangeDto>, ApiError> {
    let change = state.services.remove_agent(principal, &name, query.take_back).await?;
    Ok(Json(to_agent_heap_change_dto(&change)))
}

/// What waits for the signed-in user: the open questions and requests on open items, the items whose agent turn is
/// stuck, and the blocked items whose blocker was closed (as won't do, or as done before it could free them) or moved
/// to another heap, in the active heaps of their teams, one row each, most important first. Rows are ordered by the
/// item's ranking score in its own heap times your priority for that heap, highest first (blockers' inheritance
/// included), then by heap name, the item's position, a stuck or blocker row before the item's questions, and the
/// question's number. Questions on reminders to come have no score and come after the rest, by the reminder's date,
/// soonest first. At most 500 rows come back; `count` is the true total. At most 200 heaps are ranked, those with your
/// highest heap priority; `heaps_left_out` says how many more had something waiting. `suggestions` has the changes to
/// heaps that agents suggest. Read-only.
#[utoipa::path(get, path = "/me/waiting", tag = "me", security(("session" = [])),
    params(TimeZoneHeader),
    responses((status = 200, body = WaitingDto), (status = 401, description = "`unauthenticated`", body = Problem)))]
async fn get_waiting(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ClientTimeZone(tz): ClientTimeZone,
) -> Result<Json<WaitingDto>, ApiError> {
    let waiting = state.services.list_waiting(principal).await?;
    let as_of = state.services.now();
    Ok(Json(WaitingDto {
        count: waiting.count,
        rows: waiting
            .rows
            .into_iter()
            .map(|row| to_waiting_row_dto(row, as_of, &tz))
            .collect(),
        suggestions: waiting
            .suggestions
            .into_iter()
            .map(|view| to_suggestion_dto(view, as_of, &tz))
            .collect(),
        heaps_left_out: waiting.heaps_left_out,
    }))
}

/// The non-closed items of every active heap the signed-in user can view, in one ranked list, each with its heap.
/// Every heap is ranked and grouped as its own list (`GET /teams/{team}/heaps/{heap}/items`) ranks it, so each row
/// carries the same reasons and actions; then each group is merged across heaps, ordered by the item's ranking score
/// in its own heap times your priority for that heap, highest first (blockers' inheritance included), then by heap
/// name, then the item's position in its heap. The view takes no sort; `team`, a team's slug, limits the list to that
/// team's heaps, and a team you aren't in is `not_found`. `tag` filters by that team's tags, and is refused without `team` (`invalid_query`). At most 500 rows come back,
/// pinned first; `count` is the true total. At most 200 heaps are ranked, those with your highest heap priority;
/// `heaps_left_out` says how many more had items, and `count` leaves them out. Read-only.
#[utoipa::path(get, path = "/me/items", tag = "me", security(("session" = [])),
    params(AcrossHeapsQuery, TimeZoneHeader),
    responses(
        (status = 200, body = AcrossHeapsListDto),
        (status = 400, description = "`invalid_query`", body = Problem),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 404, description = "`not_found`", body = Problem),
        (status = 422, description = "`tag_not_in_team` (`field` `tag`)", body = Problem),
    ))]
async fn get_items(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ClientTimeZone(tz): ClientTimeZone,
    ApiQuery(query): ApiQuery<AcrossHeapsQuery>,
) -> Result<Json<AcrossHeapsListDto>, ApiError> {
    let as_of = query.as_of.map(parse_timestamp).transpose()?;
    let view = query.to_view().map_err(ServiceError::from)?;
    if query.team.is_none() && !query.tag.is_empty() {
        return Err(ApiError::BadRequest {
            code: "invalid_query",
            detail: "tag needs team".to_owned(),
        });
    }
    let team = resolve_team(&state, principal, query.team.as_deref()).await?;
    let list = state
        .services
        .list_ranked_across_heaps(principal, as_of, &view, team)
        .await
        .map_err(|error| match error {
            ServiceError::TagNotInTeam { .. } => ApiError::InField { error, field: "tag" },
            other => other.into(),
        })?;
    let as_of = list.as_of;
    let group = |entries: Vec<AcrossHeapsEntry>| {
        entries
            .into_iter()
            .map(|row| AcrossHeapsItemDto {
                position: row.position,
                heap: to_item_heap_dto(&row.heap, &row.team),
                heap_priority: row.priority.get(),
                entry: to_ranked_dto(row.entry, as_of, &tz),
            })
            .collect()
    };
    Ok(Json(AcrossHeapsListDto {
        as_of: as_of.as_millis(),
        count: list.count,
        pinned: group(list.pinned),
        ranked: group(list.ranked),
        blocked: group(list.blocked),
        hidden_count: list.hidden_count,
        in_progress_count: list.in_progress_count,
        heaps_left_out: list.heaps_left_out,
    }))
}

/// The team a list across heaps is limited to, from its `team` parameter: `not_found` unless the caller is in it.
async fn resolve_team(state: &AppState, principal: Principal, team: Option<&str>) -> Result<Option<TeamId>, ApiError> {
    match team {
        Some(raw) => {
            let handle = crate::paths::handle(raw)?;
            Ok(Some(state.services.resolve_team(principal, &handle).await?))
        }
        None => Ok(None),
    }
}

/// The closed items of every active heap the signed-in user can view, in one list, most recently closed first, each
/// as its own heap's closed list gives it. With `team`, only that team's heaps. Read-only.
#[utoipa::path(get, path = "/me/items/closed", tag = "me", security(("session" = [])),
    params(AcrossHeapsClosedQuery, TimeZoneHeader),
    responses(
        (status = 200, body = AcrossHeapsClosedDto),
        (status = 400, description = "`invalid_cursor`", body = Problem),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 404, description = "`not_found`", body = Problem),
    ))]
async fn get_closed_items(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ClientTimeZone(tz): ClientTimeZone,
    ApiQuery(query): ApiQuery<AcrossHeapsClosedQuery>,
) -> Result<Json<AcrossHeapsClosedDto>, ApiError> {
    let cursor = query
        .cursor
        .as_deref()
        .map(crate::items::parse_closed_cursor)
        .transpose()?;
    let team = resolve_team(&state, principal, query.team.as_deref()).await?;
    let page = state.services.list_closed_across_heaps(principal, team, cursor).await?;
    let now = state.services.now();
    Ok(Json(AcrossHeapsClosedDto {
        items: page
            .rows
            .into_iter()
            .map(|row| AcrossHeapsClosedItemDto {
                heap: to_item_heap_dto(&row.heap, &row.team),
                item: to_item_dto(row.item, now, &tz),
            })
            .collect(),
        next_cursor: page.next.map(|c| format_cursor(c.closed_at, c.id)),
    }))
}

/// What happened in every active heap the signed-in user can view, newest first: in each heap what its own history
/// shows: changes to items, tags and the heap. With `team`, only that team's heaps. Read-only.
#[utoipa::path(get, path = "/me/audit", tag = "me", security(("session" = [])),
    params(AcrossHeapsAuditQuery, TimeZoneHeader),
    responses(
        (status = 200, body = AcrossHeapsAuditDto),
        (status = 400, description = "`invalid_cursor`", body = Problem),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 404, description = "`not_found`", body = Problem),
    ))]
async fn get_audit(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ClientTimeZone(tz): ClientTimeZone,
    ApiQuery(query): ApiQuery<AcrossHeapsAuditQuery>,
) -> Result<Json<AcrossHeapsAuditDto>, ApiError> {
    let request = AuditRequest {
        entity_id: None,
        after: query.cursor.as_deref().map(crate::audit::from_cursor).transpose()?,
    };
    let team = resolve_team(&state, principal, query.team.as_deref()).await?;
    let page = state
        .services
        .list_audit_across_heaps(principal, team, request, &tz)
        .await?;
    Ok(Json(AcrossHeapsAuditDto {
        entries: page
            .rows
            .into_iter()
            .map(|row| AcrossHeapsAuditEntryDto {
                heap: to_item_heap_dto(&row.heap, &row.team),
                entry: crate::audit::to_audit_entry_dto(row.entry),
            })
            .collect(),
        next_cursor: page.next.map(crate::audit::to_cursor),
    }))
}

/// Items found by title or key in every active heap the signed-in user can view, closed ones included. `q` is
/// trimmed, and matched as a case-insensitive substring of the title (`%` and `_` match only themselves; case folding
/// is SQLite's: ASCII only) or as an exact key. The item with that key comes first, then open items, newest created
/// first, then closed items, most recently closed first. At most 50 rows come back, and `truncated` says whether more
/// matched. A blank `q` matches every title. Read-only.
#[utoipa::path(get, path = "/me/search", tag = "me", security(("session" = [])),
    params(SearchQuery),
    responses(
        (status = 200, body = SearchResultsDto),
        (status = 400, description = "`invalid_query`", body = Problem),
        (status = 401, description = "`unauthenticated`", body = Problem),
    ))]
async fn get_search(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ApiQuery(query): ApiQuery<SearchQuery>,
) -> Result<Json<SearchResultsDto>, ApiError> {
    let results = state.services.search_items(principal, query.q.trim()).await?;
    Ok(Json(SearchResultsDto {
        rows: results
            .rows
            .into_iter()
            .map(|hit| SearchRowDto {
                item: hit.item.into(),
                heap: to_item_heap_dto(&hit.heap, &hit.team),
            })
            .collect(),
        truncated: results.truncated,
    }))
}

/// The item of a row, with no open turn: on the Agents page the agent has finished with it, or it was never sent.
fn to_resting_item_dto(item: &Item) -> WaitingItemDto {
    WaitingItemDto {
        id: *item.id.as_uuid(),
        key: item.key.to_string(),
        title: item.title.as_str().to_owned(),
        kind: item.kind.into(),
        stage: Some(item.stage.into()),
        turn: None,
        with_agent: false,
        version: item.version.get(),
    }
}

fn to_result_row_dto(row: ResultRow, as_of: Timestamp, tz: &TimeZone) -> ResultRowDto {
    let ended = row.ended;
    let local = ended.at.to_jiff().to_zoned_datetime(tz.clone());
    let reached_label = ended.reached.map(|reached| match reached {
        RunReached::WithContext => "with context".to_owned(),
        RunReached::Defined if row.goal == Goal::WithContext => {
            format!("defined (skipped {})", Goal::WithContext.phrase())
        }
        RunReached::Defined => "defined".to_owned(),
        RunReached::Became => "became".to_owned(),
    });
    ResultRowDto {
        run_id: *row.run.id.as_uuid(),
        ended_at: ended.at.as_millis(),
        day: local.date().to_string(),
        day_label: describe_date(ended.at, as_of, tz),
        time: local.strftime("%H:%M").to_string(),
        item: to_resting_item_dto(&row.item),
        heap: to_item_heap_dto(&row.heap, &row.team),
        goal: row.goal.into(),
        reached: ended.reached.map(Into::into),
        reached_label,
        result: ended
            .result
            .map(|result| result.as_str().to_owned())
            .unwrap_or_default(),
        links: ended.links.iter().map(|link| RunLinkDto::new(link.as_str())).collect(),
    }
}

/// The history of agent runs that ended as reached on turns you opened, newest first, in the active heaps of the
/// signed-in user's teams: the last 30 days only, 50 to a page. Pass `next_cursor` as `cursor` for the next page; it
/// is `null` when no more runs are in the last 30 days. Read-only.
#[utoipa::path(get, path = "/me/results", tag = "me", security(("session" = [])),
    params(ResultsQuery, TimeZoneHeader),
    responses(
        (status = 200, body = ResultsDto),
        (status = 400, description = "`invalid_query`, or `invalid_cursor`", body = Problem),
        (status = 401, description = "`unauthenticated`", body = Problem),
    ))]
async fn get_results(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ClientTimeZone(tz): ClientTimeZone,
    ApiQuery(query): ApiQuery<ResultsQuery>,
) -> Result<Json<ResultsDto>, ApiError> {
    let cursor = query.cursor.as_deref().map(parse_results_cursor).transpose()?;
    let page = state.services.list_results(principal, cursor).await?;
    let as_of = state.services.now();
    Ok(Json(ResultsDto {
        rows: page
            .rows
            .into_iter()
            .map(|row| to_result_row_dto(row, as_of, &tz))
            .collect(),
        next_cursor: page.next.map(|c| format_cursor(c.ended_at, c.id)),
    }))
}

fn parse_results_cursor(raw: &str) -> Result<ReachedCursor, ApiError> {
    let (ended_at, id) = parse_cursor(raw)?;
    Ok(ReachedCursor {
        ended_at,
        id: RunId::from_uuid(id),
    })
}
