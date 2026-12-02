-- Planner calendar (Life OS M4): calendars, events, edited occurrences, ICS feed tokens.

CREATE TABLE IF NOT EXISTS planner_calendars (
    id          VARCHAR(36)  NOT NULL PRIMARY KEY,
    org_id      VARCHAR(36)  NOT NULL,
    name        VARCHAR(120) NOT NULL,
    color       VARCHAR(7)   NOT NULL DEFAULT '',
    -- = org_id for the org's default calendar, NULL otherwise: one default per org.
    default_for VARCHAR(36)  NULL,
    created_by  VARCHAR(36)  NOT NULL,
    created_at  BIGINT       NOT NULL,
    updated_at  BIGINT       NOT NULL,
    deleted_at  BIGINT       NULL,
    version     INT          NOT NULL DEFAULT 1,
    UNIQUE KEY uq_planner_calendars_default (default_for),
    INDEX idx_planner_calendars_org (org_id, deleted_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS planner_events (
    id           VARCHAR(36)  NOT NULL PRIMARY KEY,
    org_id       VARCHAR(36)  NOT NULL,
    calendar_id  VARCHAR(36)  NOT NULL,
    title        VARCHAR(300) NOT NULL,
    note         TEXT         NULL,
    location     VARCHAR(300) NOT NULL DEFAULT '',
    all_day      TINYINT(1)   NOT NULL DEFAULT 1,
    start_date   DATE         NOT NULL,
    end_date     DATE         NOT NULL,                 -- inclusive
    start_time   VARCHAR(5)   NULL,                     -- HH:MM in tz
    end_time     VARCHAR(5)   NULL,
    tz           VARCHAR(64)  NOT NULL DEFAULT 'Asia/Ho_Chi_Minh',
    repeat_rule  VARCHAR(64)  NOT NULL DEFAULT '',
    repeat_until DATE         NULL,
    created_by   VARCHAR(36)  NOT NULL,
    created_at   BIGINT       NOT NULL,
    updated_at   BIGINT       NOT NULL,
    deleted_at   BIGINT       NULL,
    version      INT          NOT NULL DEFAULT 1,
    INDEX idx_planner_events_org (org_id, deleted_at, start_date),
    INDEX idx_planner_events_calendar (calendar_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- One occurrence of a repeating event that was cancelled or edited ("this occurrence only").
CREATE TABLE IF NOT EXISTS planner_event_exceptions (
    event_id        VARCHAR(36)  NOT NULL,
    occurrence_date DATE         NOT NULL,
    cancelled       TINYINT(1)   NOT NULL DEFAULT 0,
    title           VARCHAR(300) NULL,
    note            TEXT         NULL,
    location        VARCHAR(300) NULL,
    all_day         TINYINT(1)   NULL,
    start_date      DATE         NULL,
    end_date        DATE         NULL,
    start_time      VARCHAR(5)   NULL,
    end_time        VARCHAR(5)   NULL,
    updated_at      BIGINT       NOT NULL,
    PRIMARY KEY (event_id, occurrence_date)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- Secret feed URLs. Only the SHA-256 of the token is kept.
CREATE TABLE IF NOT EXISTS planner_ics_tokens (
    id           VARCHAR(36)  NOT NULL PRIMARY KEY,
    org_id       VARCHAR(36)  NOT NULL,
    user_id      VARCHAR(36)  NOT NULL,
    label        VARCHAR(80)  NOT NULL DEFAULT '',
    token_hash   CHAR(64)     NOT NULL,
    created_at   BIGINT       NOT NULL,
    last_used_at BIGINT       NULL,
    revoked_at   BIGINT       NULL,
    UNIQUE KEY uq_planner_ics_tokens_hash (token_hash),
    INDEX idx_planner_ics_tokens_user (org_id, user_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
