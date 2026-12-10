-- Planner tasks and projects (Life OS M3). ADR-0001 (org = workspace), ADR-0003 (recurrence).

CREATE TABLE IF NOT EXISTS planner_projects (
    id         VARCHAR(36)  NOT NULL PRIMARY KEY,
    org_id     VARCHAR(36)  NOT NULL,
    name       VARCHAR(120) NOT NULL,
    color      VARCHAR(7)   NOT NULL DEFAULT '',
    note       TEXT         NULL,
    budget_id  VARCHAR(36)  NULL,
    archived   TINYINT(1)   NOT NULL DEFAULT 0,
    created_by VARCHAR(36)  NOT NULL,
    created_at BIGINT       NOT NULL,
    updated_at BIGINT       NOT NULL,
    deleted_at BIGINT       NULL,
    version    INT          NOT NULL DEFAULT 1,
    INDEX idx_planner_projects_org (org_id, deleted_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS planner_tasks (
    id               VARCHAR(36)  NOT NULL PRIMARY KEY,
    org_id           VARCHAR(36)  NOT NULL,
    project_id       VARCHAR(36)  NULL,
    parent_id        VARCHAR(36)  NULL,
    title            VARCHAR(300) NOT NULL,
    note             TEXT         NULL,
    status           VARCHAR(8)   NOT NULL DEFAULT 'open',  -- open | done
    priority         TINYINT      NOT NULL DEFAULT 0,       -- 0 none .. 3 high
    due_date         DATE         NULL,
    due_time         VARCHAR(5)   NULL,                     -- HH:MM in tz
    tz               VARCHAR(64)  NOT NULL DEFAULT 'Asia/Ho_Chi_Minh',
    repeat_rule      VARCHAR(64)  NOT NULL DEFAULT '',      -- FREQ=…;INTERVAL=n
    repeat_anchor    DATE         NULL,                     -- first due date of the series
    next_task_id     VARCHAR(36)  NULL,                     -- the task opened when this one was done
    estimate_minutes INT          NOT NULL DEFAULT 0,
    date_id          VARCHAR(36)  NULL,
    budget_id        VARCHAR(36)  NULL,
    assignee_user_id VARCHAR(36)  NULL,
    sort_order       BIGINT       NOT NULL DEFAULT 0,
    completed_at     BIGINT       NULL,
    completed_by     VARCHAR(36)  NULL,
    created_by       VARCHAR(36)  NOT NULL,
    created_at       BIGINT       NOT NULL,
    updated_at       BIGINT       NOT NULL,
    deleted_at       BIGINT       NULL,
    version          INT          NOT NULL DEFAULT 1,
    INDEX idx_planner_tasks_org (org_id, status, deleted_at, due_date),
    INDEX idx_planner_tasks_parent (parent_id),
    INDEX idx_planner_tasks_project (project_id),
    INDEX idx_planner_tasks_date (date_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
