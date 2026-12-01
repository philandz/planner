-- Planner (Life OS M2): lunar month table, important dates, contacts, reminders.
-- ADR-0001 (org = workspace), ADR-0003 (time/recurrence), ADR-0004 (lunar calendar).

CREATE TABLE IF NOT EXISTS planner_lunar_months (
    lunar_year  SMALLINT   NOT NULL,
    lunar_month TINYINT    NOT NULL,
    is_leap     TINYINT(1) NOT NULL DEFAULT 0,
    start_date  DATE       NOT NULL,
    days        TINYINT    NOT NULL,
    PRIMARY KEY (lunar_year, lunar_month, is_leap),
    UNIQUE KEY uq_planner_lunar_months_start (start_date)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS planner_contacts (
    id         VARCHAR(36)  NOT NULL PRIMARY KEY,
    org_id     VARCHAR(36)  NOT NULL,
    name       VARCHAR(120) NOT NULL,
    relation   VARCHAR(60)  NOT NULL DEFAULT '',
    phone      VARCHAR(32)  NOT NULL DEFAULT '',
    email      VARCHAR(160) NOT NULL DEFAULT '',
    note       TEXT         NULL,
    created_by VARCHAR(36)  NOT NULL,
    created_at BIGINT       NOT NULL,
    updated_at BIGINT       NOT NULL,
    deleted_at BIGINT       NULL,
    version    INT          NOT NULL DEFAULT 1,
    INDEX idx_planner_contacts_org (org_id, deleted_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS planner_dates (
    id               VARCHAR(36)  NOT NULL PRIMARY KEY,
    org_id           VARCHAR(36)  NOT NULL,
    title            VARCHAR(200) NOT NULL,
    kind             VARCHAR(32)  NOT NULL,
    calendar         VARCHAR(8)   NOT NULL,              -- solar | lunar
    solar_date       DATE         NULL,                  -- solar: the date; lunar: its solar day if the year is known
    lunar_year       SMALLINT     NOT NULL DEFAULT 0,    -- 0 = unknown
    lunar_month      TINYINT      NOT NULL DEFAULT 0,
    lunar_day        TINYINT      NOT NULL DEFAULT 0,
    lunar_leap       TINYINT(1)   NOT NULL DEFAULT 0,
    repeat_rule      VARCHAR(8)   NOT NULL DEFAULT 'yearly', -- none | yearly
    leap_policy      VARCHAR(16)  NOT NULL DEFAULT 'normal', -- normal | include_leap
    note             TEXT         NULL,
    contact_id       VARCHAR(36)  NULL,
    budget_id        VARCHAR(36)  NULL,
    category_id      VARCHAR(36)  NULL,
    assignee_user_id VARCHAR(36)  NULL,
    created_by       VARCHAR(36)  NOT NULL,
    created_at       BIGINT       NOT NULL,
    updated_at       BIGINT       NOT NULL,
    deleted_at       BIGINT       NULL,
    version          INT          NOT NULL DEFAULT 1,
    INDEX idx_planner_dates_org (org_id, deleted_at),
    INDEX idx_planner_dates_contact (contact_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- Days before an occurrence to remind (0 = on the day). item_type: 'date' (tasks/events later).
CREATE TABLE IF NOT EXISTS planner_reminder_rules (
    item_type   VARCHAR(16) NOT NULL,
    item_id     VARCHAR(36) NOT NULL,
    days_before SMALLINT    NOT NULL,
    PRIMARY KEY (item_type, item_id, days_before)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- One row per reminder sent: the sweep never sends the same one twice (restart, replicas).
CREATE TABLE IF NOT EXISTS planner_reminder_sent (
    item_type       VARCHAR(16) NOT NULL,
    item_id         VARCHAR(36) NOT NULL,
    occurrence_date DATE        NOT NULL,
    days_before     SMALLINT    NOT NULL,
    sent_at         BIGINT      NOT NULL,
    PRIMARY KEY (item_type, item_id, occurrence_date, days_before)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
