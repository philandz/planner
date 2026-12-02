-- Planner inventory (Life OS M7.4): things the household owns, with the warranty date and the
-- maintenance task made for them. ADR-0001 (org = workspace).

CREATE TABLE IF NOT EXISTS planner_items (
    id                  VARCHAR(36)  NOT NULL PRIMARY KEY,
    org_id              VARCHAR(36)  NOT NULL,
    name                VARCHAR(200) NOT NULL,
    category            VARCHAR(12)  NOT NULL DEFAULT 'other',
    location            VARCHAR(120) NOT NULL DEFAULT '',
    purchase_date       DATE         NULL,
    price               DOUBLE       NOT NULL DEFAULT 0,
    currency            VARCHAR(3)   NOT NULL DEFAULT 'VND',
    warranty_until      DATE         NULL,
    warranty_date_id    VARCHAR(36)  NULL,
    maintenance_repeat  VARCHAR(60)  NOT NULL DEFAULT '',
    maintenance_task_id VARCHAR(36)  NULL,
    budget_id           VARCHAR(36)  NULL,
    entry_id            VARCHAR(36)  NULL,
    note                TEXT         NULL,
    created_by          VARCHAR(36)  NOT NULL,
    created_at          BIGINT       NOT NULL,
    updated_at          BIGINT       NOT NULL,
    deleted_at          BIGINT       NULL,
    INDEX idx_planner_items_org (org_id, deleted_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
