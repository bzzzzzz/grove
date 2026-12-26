-- The whole database, which `store::open` makes empty each time. It is only ever in memory: the graph has the data
-- (docs/dev/work/upheap-design.md), so a change here needs no migration. A new column of a mirrored table is in the
-- graph's records without more code (crates/graph).

CREATE TABLE users (
    id char(36) NOT NULL PRIMARY KEY,
    email varchar(254) NOT NULL UNIQUE,
    display_name varchar(100) NOT NULL,
    created_at integer NOT NULL,
    version integer NOT NULL,
    unconfirmed_since integer NULL,
    operator_since integer NULL,
    deactivated_at integer NULL,
    last_sign_in_at integer NULL,
    default_heap_id char(36) NULL REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    item_opening varchar(16) NOT NULL DEFAULT 'pane'
);
CREATE INDEX idx_users_unconfirmed_since ON users (unconfirmed_since);

CREATE TABLE password_credentials (
    user_id char(36) NOT NULL PRIMARY KEY,
    password_hash text NOT NULL,
    updated_at integer NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);

CREATE TABLE sessions (
    token_hash char(64) NOT NULL PRIMARY KEY,
    user_id char(36) NOT NULL,
    created_at integer NOT NULL,
    expires_at integer NOT NULL,
    id_token text NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);

CREATE TABLE teams (
    id char(36) NOT NULL PRIMARY KEY,
    name varchar(100) NOT NULL,
    created_at integer NOT NULL,
    version integer NOT NULL,
    slug varchar(39) NULL,
    personal_user_id char(36) NULL REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX idx_teams_slug ON teams (slug);
CREATE UNIQUE INDEX idx_teams_personal_user ON teams (personal_user_id);

CREATE TABLE team_members (
    team_id char(36) NOT NULL,
    user_id char(36) NOT NULL,
    role varchar(16) NOT NULL,
    joined_at integer NOT NULL,
    PRIMARY KEY (team_id, user_id),
    FOREIGN KEY (team_id) REFERENCES teams (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_team_members_user ON team_members (user_id);

CREATE TABLE heaps (
    id char(36) NOT NULL PRIMARY KEY,
    team_id char(36) NOT NULL,
    name varchar(100) NOT NULL,
    age_weight integer NOT NULL,
    deadline_weight integer NOT NULL,
    value_weight integer NOT NULL,
    created_at integer NOT NULL,
    archived_at integer NULL,
    version integer NOT NULL,
    slug varchar(39) NULL,
    need_weight integer NOT NULL DEFAULT 10,
    context text NULL,
    agents_prepare boolean NOT NULL DEFAULT FALSE,
    origin_id char(36) NULL REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    tags_weight integer NOT NULL DEFAULT 0,
    tag_order text NULL,
    parent_id char(36) NULL REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    archived_with_id char(36) NULL REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    links text NULL,
    FOREIGN KEY (team_id) REFERENCES teams (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_heaps_team ON heaps (team_id);
CREATE UNIQUE INDEX idx_heaps_team_slug ON heaps (team_id, slug);
CREATE INDEX idx_heaps_origin ON heaps (origin_id);

CREATE TABLE items (
    id char(36) NOT NULL PRIMARY KEY,
    heap_id char(36) NOT NULL,
    title varchar(300) NOT NULL,
    description text NULL,
    state varchar(16) NOT NULL,
    effort varchar(4) NULL,
    impact varchar(4) NULL,
    due_at integer NULL,
    due_firm boolean NULL,
    created_at integer NOT NULL,
    closed_at integer NULL,
    version integer NOT NULL,
    blocked_by_item_id char(36) NULL REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    "key" char(5) NULL,
    need varchar(16) NOT NULL DEFAULT 'expected',
    created_by char(36) NULL REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    closed_by char(36) NULL REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    kind varchar(16) NOT NULL DEFAULT 'note',
    stage varchar(16) NOT NULL DEFAULT 'as_written',
    arrives_at integer NULL,
    origin_id char(36) NULL REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    created_run_id char(36) NULL REFERENCES item_runs (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    blocked_reason varchar(300) NULL,
    made_in_split boolean NOT NULL DEFAULT FALSE,
    placement double NULL,
    FOREIGN KEY (heap_id) REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_items_heap_state ON items (heap_id, state);
CREATE INDEX idx_items_heap_closed ON items (heap_id, closed_at);
CREATE INDEX idx_items_blocked_by ON items (blocked_by_item_id);
CREATE UNIQUE INDEX idx_items_heap_key ON items (heap_id, "key");
CREATE INDEX idx_items_origin ON items (origin_id);

CREATE TABLE audit_log (
    id char(36) NOT NULL PRIMARY KEY,
    team_id char(36) NOT NULL,
    heap_id char(36) NULL,
    actor_user_id char(36) NOT NULL,
    action varchar(64) NOT NULL,
    entity_type varchar(32) NOT NULL,
    entity_id char(36) NOT NULL,
    diff text NOT NULL,
    created_at integer NOT NULL,
    run_id char(36) NULL REFERENCES item_runs (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    source varchar(16) NULL,
    FOREIGN KEY (team_id) REFERENCES teams (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (heap_id) REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (actor_user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_audit_log_heap ON audit_log (heap_id, created_at);
CREATE INDEX idx_audit_log_team ON audit_log (team_id, created_at);
CREATE INDEX idx_audit_log_entity ON audit_log (entity_id, created_at);
CREATE INDEX idx_audit_log_team_actor ON audit_log (team_id, actor_user_id, created_at);

CREATE TABLE item_tags (
    item_id char(36) NOT NULL,
    tag_id char(36) NOT NULL,
    added_at integer NOT NULL,
    removed_at integer NULL,
    PRIMARY KEY (item_id, tag_id),
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (tag_id) REFERENCES tags (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_item_tags_tag ON item_tags (tag_id);

CREATE TABLE saved_views (
    id char(36) NOT NULL PRIMARY KEY,
    heap_id char(36) NOT NULL,
    name varchar(100) NOT NULL,
    list_view text NOT NULL,
    created_by char(36) NOT NULL,
    created_at integer NOT NULL,
    archived_at integer NULL,
    version integer NOT NULL,
    FOREIGN KEY (heap_id) REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (created_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_saved_views_heap ON saved_views (heap_id);

CREATE TABLE parameter_options (
    id char(36) NOT NULL PRIMARY KEY,
    parameter_id char(36) NOT NULL,
    label varchar(50) NOT NULL,
    position integer NOT NULL,
    archived_at integer NULL,
    replaced_by_option_id char(36) NULL,
    FOREIGN KEY (parameter_id) REFERENCES parameters (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (replaced_by_option_id) REFERENCES parameter_options (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_parameter_options_parameter ON parameter_options (parameter_id);

CREATE TABLE parameter_tags (
    parameter_id char(36) NOT NULL,
    tag_id char(36) NOT NULL,
    added_at integer NOT NULL,
    removed_at integer NULL,
    PRIMARY KEY (parameter_id, tag_id),
    FOREIGN KEY (parameter_id) REFERENCES parameters (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (tag_id) REFERENCES tags (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_parameter_tags_tag ON parameter_tags (tag_id);

CREATE TABLE item_parameter_values (
    item_id char(36) NOT NULL,
    parameter_id char(36) NOT NULL,
    option_id char(36) NULL,
    PRIMARY KEY (item_id, parameter_id),
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (parameter_id) REFERENCES parameters (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (option_id) REFERENCES parameter_options (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_item_parameter_values_parameter ON item_parameter_values (parameter_id);
CREATE INDEX idx_item_parameter_values_option ON item_parameter_values (option_id);

CREATE TABLE sign_in_attempts (
    email_hash char(64) NOT NULL PRIMARY KEY,
    attempts integer NOT NULL,
    window_ends_at integer NOT NULL
);
CREATE INDEX idx_sign_in_attempts_window_ends_at ON sign_in_attempts (window_ends_at);

CREATE TABLE oauth_token_families (
    id char(36) NOT NULL PRIMARY KEY,
    user_id char(36) NOT NULL,
    client_id varchar(64) NOT NULL,
    created_at integer NOT NULL,
    revoked_at integer NULL,
    device_name varchar(64) NULL,
    revoke_reason varchar NULL,
    signed_in_at integer NOT NULL DEFAULT 0,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_oauth_token_families_user ON oauth_token_families (user_id);

CREATE TABLE oauth_auth_codes (
    code_hash char(64) NOT NULL PRIMARY KEY,
    user_id char(36) NOT NULL,
    client_id varchar(64) NOT NULL,
    redirect_uri text NOT NULL,
    code_challenge varchar(128) NOT NULL,
    created_at integer NOT NULL,
    expires_at integer NOT NULL,
    used_at integer NULL,
    family_id char(36) NULL,
    signed_in_at integer NOT NULL DEFAULT 0,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (family_id) REFERENCES oauth_token_families (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);

CREATE TABLE oauth_tokens (
    token_hash char(64) NOT NULL PRIMARY KEY,
    family_id char(36) NOT NULL,
    kind varchar(16) NOT NULL,
    created_at integer NOT NULL,
    expires_at integer NOT NULL,
    used_at integer NULL,
    FOREIGN KEY (family_id) REFERENCES oauth_token_families (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_oauth_tokens_family ON oauth_tokens (family_id);

CREATE TABLE invite_links (
    id char(36) NOT NULL PRIMARY KEY,
    team_id char(36) NOT NULL,
    token varchar(43) NOT NULL,
    created_by char(36) NOT NULL,
    created_at integer NOT NULL,
    revoked_at integer NULL,
    revoked_by char(36) NULL,
    version integer NOT NULL,
    FOREIGN KEY (team_id) REFERENCES teams (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (created_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (revoked_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX uq_invite_links_token ON invite_links (token);
CREATE INDEX ix_invite_links_team ON invite_links (team_id);

CREATE TABLE item_steps (
    id char(36) NOT NULL PRIMARY KEY,
    item_id char(36) NOT NULL,
    number integer NOT NULL,
    position integer NOT NULL,
    title varchar(300) NOT NULL,
    context text NULL,
    state varchar(16) NOT NULL,
    created_at integer NOT NULL,
    version integer NOT NULL,
    origin_id char(36) NULL REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    created_by char(36) NULL REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    run_id char(36) NULL REFERENCES item_runs (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    edited_by char(36) NULL REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    edited_run_id char(36) NULL REFERENCES item_runs (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX uq_item_steps_number ON item_steps (item_id, number);
CREATE INDEX ix_item_steps_position ON item_steps (item_id, position);
CREATE INDEX idx_item_steps_origin ON item_steps (origin_id);

CREATE TABLE item_questions (
    id char(36) NOT NULL PRIMARY KEY,
    item_id char(36) NOT NULL,
    number integer NOT NULL,
    kind varchar(16) NOT NULL,
    text varchar(300) NOT NULL,
    details text NULL,
    choices text NOT NULL,
    many boolean NOT NULL,
    step_number integer NULL,
    state varchar(16) NOT NULL,
    asked_by char(36) NULL,
    asked_at integer NOT NULL,
    reply_picked text NULL,
    reply_comment text NULL,
    replied_by char(36) NULL,
    replied_at integer NULL,
    version integer NOT NULL,
    withdrawn_at integer NULL,
    withdrawn_by char(36) NULL REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    run_id char(36) NULL REFERENCES item_runs (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    review_link text NULL,
    review_piece text NULL,
    review_round integer NULL,
    reply_changed boolean NOT NULL DEFAULT FALSE,
    document_number integer NULL,
    document_version integer NULL,
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (asked_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (replied_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX uq_item_questions_number ON item_questions (item_id, number);

CREATE TABLE item_turns (
    id char(36) NOT NULL PRIMARY KEY,
    item_id char(36) NOT NULL,
    reach varchar(16) NOT NULL,
    goal varchar(16) NOT NULL,
    line text NULL,
    opened_by char(36) NULL,
    source varchar(16) NOT NULL,
    opened_at integer NOT NULL,
    ended_at integer NULL,
    ended_by char(36) NULL,
    end_kind varchar(16) NULL,
    failed_runs integer NOT NULL DEFAULT 0,
    redone_at integer NULL,
    redone_by char(36) NULL REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    send_id char(36) NULL,
    watch_url text NULL,
    watch_since integer NULL,
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (opened_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (ended_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX ix_item_turns_item_ended ON item_turns (item_id, ended_at);
CREATE INDEX ix_item_turns_send ON item_turns (send_id);

CREATE TABLE password_reset_links (
    token_hash char(64) NOT NULL PRIMARY KEY,
    user_id char(36) NOT NULL,
    created_at integer NOT NULL,
    expires_at integer NOT NULL,
    used_at integer NULL,
    cancelled_at integer NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX ix_password_reset_links_user ON password_reset_links (user_id);

CREATE TABLE item_runs (
    id char(36) NOT NULL PRIMARY KEY,
    item_id char(36) NOT NULL,
    turn_id char(36) NOT NULL,
    user_id char(36) NOT NULL,
    started_at integer NOT NULL,
    heard_at integer NOT NULL,
    ended_at integer NULL,
    end_kind varchar(16) NULL,
    from_stage varchar(16) NOT NULL,
    result text NULL,
    links text NULL,
    failure text NULL,
    cost_micro_usd integer NULL,
    tool_started_at integer NULL,
    tool_ended_at integer NULL,
    reached varchar(16) NULL,
    agent_tool varchar(100) NULL,
    agent_model varchar(100) NULL,
    agent_id char(36) NULL REFERENCES agents (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    comments_shown integer NOT NULL DEFAULT 0,
    review_started_at integer NULL,
    review_ended_at integer NULL,
    review_cost_micro_usd integer NULL,
    review_model varchar(100) NULL,
    review_failure text NULL,
    review_links text NULL,
    limit_resets_at integer NULL,
    limit_window varchar(100) NULL,
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (turn_id) REFERENCES item_turns (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX ix_item_runs_turn ON item_runs (turn_id);
CREATE INDEX ix_item_runs_item_ended ON item_runs (item_id, ended_at);
CREATE INDEX ix_item_runs_agent_end ON item_runs (agent_id, end_kind, ended_at);

CREATE TABLE item_comments (
    id char(36) NOT NULL PRIMARY KEY,
    item_id char(36) NOT NULL,
    number integer NOT NULL,
    body text NOT NULL,
    created_by char(36) NOT NULL,
    created_at integer NOT NULL,
    run_id char(36) NULL REFERENCES item_runs (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (created_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX uq_item_comments_number ON item_comments (item_id, number);

CREATE TABLE user_identities (
    user_id char(36) NOT NULL,
    provider varchar(255) NOT NULL,
    subject varchar(255) NOT NULL,
    created_at integer NOT NULL,
    synced_issued_at integer NULL,
    PRIMARY KEY (provider, subject),
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX ix_user_identities_user ON user_identities (user_id);

CREATE TABLE oidc_sign_ins (
    state_hash char(64) NOT NULL PRIMARY KEY,
    nonce varchar(255) NOT NULL,
    pkce_verifier varchar(255) NOT NULL,
    redirect varchar(2048) NULL,
    subject varchar(255) NULL,
    email varchar(255) NULL,
    display_name varchar(255) NULL,
    created_at integer NOT NULL,
    expires_at integer NOT NULL,
    groups text NULL,
    id_token text NULL
);
CREATE INDEX ix_oidc_sign_ins_expires_at ON oidc_sign_ins (expires_at);

CREATE TABLE heap_priorities (
    user_id char(36) NOT NULL,
    heap_id char(36) NOT NULL,
    priority smallint NOT NULL,
    updated_at integer NOT NULL,
    PRIMARY KEY (user_id, heap_id),
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (heap_id) REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);

CREATE TABLE personal_tokens (
    id char(36) NOT NULL PRIMARY KEY,
    user_id char(36) NOT NULL,
    name varchar(64) NOT NULL,
    token_hash char(64) NOT NULL,
    created_at integer NOT NULL,
    expires_at integer NULL,
    last_used_at integer NULL,
    revoked_at integer NULL,
    revoke_reason varchar NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX idx_personal_tokens_hash ON personal_tokens (token_hash);
CREATE INDEX idx_personal_tokens_user ON personal_tokens (user_id);

CREATE TABLE tags (
    id char(36) NOT NULL PRIMARY KEY,
    heap_id char(36) NULL REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    team_id char(36) NULL REFERENCES teams (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    name varchar(50) NOT NULL,
    name_key varchar(200) NOT NULL,
    description text NULL,
    created_at integer NOT NULL,
    version integer NOT NULL,
    merged_into char(36) NULL REFERENCES tags (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    color varchar(16) NOT NULL DEFAULT 'grey'
);
CREATE UNIQUE INDEX uq_tags_heap_name_key ON tags (heap_id, name_key);
CREATE UNIQUE INDEX uq_tags_team_name_key ON tags (team_id, name_key);

CREATE TABLE scim_users (
    id char(36) NOT NULL PRIMARY KEY,
    user_name varchar(255) NOT NULL UNIQUE,
    external_id varchar(255) NULL,
    active boolean NOT NULL,
    body text NOT NULL,
    created_at integer NOT NULL,
    updated_at integer NOT NULL
);
CREATE INDEX ix_scim_users_external_id ON scim_users (external_id);

CREATE TABLE scim_groups (
    id char(36) NOT NULL PRIMARY KEY,
    display_name varchar(255) NOT NULL UNIQUE,
    external_id varchar(255) NULL,
    body text NOT NULL,
    created_at integer NOT NULL,
    updated_at integer NOT NULL
);
CREATE INDEX ix_scim_groups_external_id ON scim_groups (external_id);

CREATE TABLE scim_group_members (
    group_id char(36) NOT NULL,
    user_id char(36) NOT NULL,
    PRIMARY KEY (group_id, user_id),
    FOREIGN KEY (group_id) REFERENCES scim_groups (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (user_id) REFERENCES scim_users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX ix_scim_group_members_user ON scim_group_members (user_id);

CREATE TABLE item_former_handles (
    id char(36) NOT NULL PRIMARY KEY,
    item_id char(36) NOT NULL,
    heap_id char(36) NOT NULL,
    "key" char(5) NOT NULL,
    moved_at integer NOT NULL,
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (heap_id) REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_item_former_handles_handle ON item_former_handles (heap_id, "key");

CREATE TABLE email_change_links (
    token_hash char(64) NOT NULL PRIMARY KEY,
    user_id char(36) NOT NULL,
    new_email varchar(254) NOT NULL,
    created_at integer NOT NULL,
    expires_at integer NOT NULL,
    used_at integer NULL,
    cancelled_at integer NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX ix_email_change_links_user ON email_change_links (user_id);

CREATE TABLE email_confirmation_links (
    token_hash char(64) NOT NULL PRIMARY KEY,
    user_id char(36) NOT NULL,
    created_at integer NOT NULL,
    expires_at integer NOT NULL,
    used_at integer NULL,
    cancelled_at integer NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX ix_email_confirmation_links_user ON email_confirmation_links (user_id);

CREATE TABLE parameters (
    id char(36) NOT NULL PRIMARY KEY,
    heap_id char(36) NULL REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    team_id char(36) NULL REFERENCES teams (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    name varchar(50) NOT NULL,
    weight integer NOT NULL,
    created_at bigint NOT NULL,
    archived_at bigint NULL,
    version integer NOT NULL
);
CREATE INDEX idx_parameters_heap ON parameters (heap_id);
CREATE INDEX idx_parameters_team ON parameters (team_id);

CREATE TABLE heap_parameters (
    heap_id char(36) NOT NULL,
    parameter_id char(36) NOT NULL,
    weight integer NOT NULL,
    used_at integer NOT NULL,
    stopped_at integer NULL,
    PRIMARY KEY (heap_id, parameter_id),
    FOREIGN KEY (heap_id) REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (parameter_id) REFERENCES parameters (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_heap_parameters_parameter ON heap_parameters (parameter_id);

CREATE TABLE heap_parameter_tags (
    heap_id char(36) NOT NULL,
    parameter_id char(36) NOT NULL,
    tag_id char(36) NOT NULL,
    added_at integer NOT NULL,
    removed_at integer NULL,
    PRIMARY KEY (heap_id, parameter_id, tag_id),
    FOREIGN KEY (heap_id) REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (parameter_id) REFERENCES parameters (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (tag_id) REFERENCES tags (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_heap_parameter_tags_tag ON heap_parameter_tags (tag_id);

CREATE TABLE agent_heaps (
    user_id char(36) NOT NULL,
    heap_id char(36) NOT NULL,
    added_at integer NOT NULL,
    removed_at integer NULL,
    PRIMARY KEY (user_id, heap_id),
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (heap_id) REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);

CREATE TABLE item_documents (
    id char(36) NOT NULL PRIMARY KEY,
    item_id char(36) NOT NULL,
    number integer NOT NULL,
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX uq_item_documents_number ON item_documents (item_id, number);

CREATE TABLE document_versions (
    id char(36) NOT NULL PRIMARY KEY,
    document_id char(36) NOT NULL,
    number integer NOT NULL,
    title varchar(300) NOT NULL,
    source text NOT NULL,
    created_by char(36) NOT NULL,
    created_at integer NOT NULL,
    run_id char(36) NULL,
    FOREIGN KEY (document_id) REFERENCES item_documents (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (created_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (run_id) REFERENCES item_runs (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX uq_document_versions_number ON document_versions (document_id, number);

CREATE TABLE document_blocks (
    version_id char(36) NOT NULL,
    place integer NOT NULL,
    kind varchar(16) NOT NULL,
    start_offset integer NOT NULL,
    end_offset integer NOT NULL,
    "key" varchar(32) NOT NULL,
    PRIMARY KEY (version_id, place),
    FOREIGN KEY (version_id) REFERENCES document_versions (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);

CREATE TABLE document_comments (
    id char(36) NOT NULL PRIMARY KEY,
    document_id char(36) NOT NULL,
    number integer NOT NULL,
    version_id char(36) NOT NULL,
    block_key varchar(32) NULL,
    reply_to integer NULL,
    body text NOT NULL,
    created_by char(36) NOT NULL,
    created_at integer NOT NULL,
    run_id char(36) NULL,
    FOREIGN KEY (document_id) REFERENCES item_documents (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (version_id) REFERENCES document_versions (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (created_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (run_id) REFERENCES item_runs (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX uq_document_comments_number ON document_comments (document_id, number);

CREATE TABLE document_images (
    id char(36) NOT NULL PRIMARY KEY,
    item_id char(36) NOT NULL,
    sha256 char(64) NOT NULL,
    content_type varchar(16) NOT NULL,
    bytes blob NOT NULL,
    created_at integer NOT NULL,
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX uq_document_images_sha256 ON document_images (item_id, sha256);

CREATE TABLE agents (
    id char(36) NOT NULL PRIMARY KEY,
    user_id char(36) NOT NULL,
    name varchar(64) NOT NULL,
    created_at integer NOT NULL,
    last_claim_at integer NULL,
    removed_at integer NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX idx_agents_user_name ON agents (user_id, name);

CREATE TABLE agent_own_heaps (
    agent_id char(36) NOT NULL,
    heap_id char(36) NOT NULL,
    added_at integer NOT NULL,
    removed_at integer NULL,
    PRIMARY KEY (agent_id, heap_id),
    FOREIGN KEY (agent_id) REFERENCES agents (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (heap_id) REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);

CREATE TABLE team_add_blocks (
    team_id char(36) NOT NULL,
    user_id char(36) NOT NULL,
    created_at integer NOT NULL,
    PRIMARY KEY (team_id, user_id),
    FOREIGN KEY (team_id) REFERENCES teams (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);

CREATE TABLE notifications (
    id char(36) NOT NULL PRIMARY KEY,
    user_id char(36) NOT NULL,
    kind varchar(32) NOT NULL,
    team_id char(36) NULL,
    actor_id char(36) NULL,
    created_at integer NOT NULL,
    acknowledged_at integer NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (team_id) REFERENCES teams (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (actor_id) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_notifications_user_acknowledged ON notifications (user_id, acknowledged_at);

CREATE TABLE tick_jobs (
    name varchar(64) NOT NULL PRIMARY KEY,
    leased_until integer NOT NULL
);

CREATE TABLE jira_account (
    site varchar(255) NOT NULL PRIMARY KEY,
    status varchar(16) NOT NULL,
    checked_at integer NOT NULL,
    account_id varchar(128) NULL,
    display_name varchar(255) NULL,
    message text NULL
);

CREATE TABLE jira_heap_links (
    heap_id char(36) NOT NULL PRIMARY KEY,
    linked_by char(36) NOT NULL,
    epic_key varchar(64) NOT NULL,
    epic_id varchar(64) NOT NULL,
    project_id varchar(64) NOT NULL,
    issue_type varchar(255) NOT NULL,
    last_pass_at integer NULL,
    last_error text NULL,
    unlinked_at integer NULL,
    created_at integer NOT NULL,
    updated_at integer NOT NULL,
    priority_map text NULL,
    time_zone varchar(64) NULL,
    polled_at integer NULL,
    poll_tried_at integer NULL,
    FOREIGN KEY (heap_id) REFERENCES heaps (id) ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (linked_by) REFERENCES users (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);

CREATE TABLE jira_issue_links (
    item_id char(36) NOT NULL PRIMARY KEY,
    issue_id varchar(64) NOT NULL,
    issue_key varchar(64) NOT NULL,
    description_hash varchar(64) NULL,
    created_at integer NOT NULL,
    updated_at integer NOT NULL,
    jira_text_hash varchar(64) NULL,
    context_hash varchar(64) NULL,
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);

CREATE TABLE jira_outbox (
    item_id char(36) NOT NULL PRIMARY KEY,
    changed_at integer NOT NULL,
    attempts integer NOT NULL,
    moved_out_of char(36) NULL,
    FOREIGN KEY (item_id) REFERENCES items (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX idx_jira_outbox_changed_at ON jira_outbox (changed_at);

CREATE TABLE jira_comment_links (
    comment_id char(36) NOT NULL PRIMARY KEY,
    jira_comment_id varchar(64) NOT NULL,
    direction varchar(16) NOT NULL,
    created_at integer NOT NULL,
    FOREIGN KEY (comment_id) REFERENCES item_comments (id) ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE UNIQUE INDEX idx_jira_comment_links_jira_comment ON jira_comment_links (jira_comment_id);
