-- Members who leave an org (ADR-0001 §5). What they were personally in charge of becomes
-- ownerless: `orphaned_from` keeps who it was, `orphaned_at` starts the grace period after which
-- the daily sweep deletes it. Items get a person in charge too, so an owner can hand one over.
-- Additive only: existing rows keep NULL and nothing changes for them.
ALTER TABLE planner_tasks
    ADD COLUMN orphaned_from VARCHAR(36) NULL,
    ADD COLUMN orphaned_at   BIGINT      NULL;

ALTER TABLE planner_dates
    ADD COLUMN orphaned_from VARCHAR(36) NULL,
    ADD COLUMN orphaned_at   BIGINT      NULL;

ALTER TABLE planner_items
    ADD COLUMN assignee_user_id VARCHAR(36) NULL,
    ADD COLUMN orphaned_from    VARCHAR(36) NULL,
    ADD COLUMN orphaned_at      BIGINT      NULL;

CREATE INDEX idx_planner_tasks_orphans ON planner_tasks (org_id, orphaned_at);
CREATE INDEX idx_planner_dates_orphans ON planner_dates (org_id, orphaned_at);
CREATE INDEX idx_planner_items_orphans ON planner_items (org_id, orphaned_at);
