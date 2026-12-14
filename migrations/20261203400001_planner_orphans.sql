-- Members who leave an org (ADR-0001 §5). What they were personally in charge of becomes
-- ownerless: `orphaned_from` keeps who it was, `orphaned_at` starts the grace period after which
-- the daily sweep deletes it. Items get a person in charge too, so an owner can hand one over.
-- Additive only: existing rows keep NULL and nothing changes for them.
--
-- Idempotent: each column is added only when missing and each index is created only when absent,
-- so a re-run does not fail with "Duplicate column name" (1060) or "Duplicate key name" (1061).
-- Pattern follows budget's 20261024000001_budget_period.sql.

SET @dbname = DATABASE();

-- planner_tasks
SET @columnname := 'orphaned_from';
SET @has_column := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.COLUMNS
                    WHERE TABLE_SCHEMA = @dbname AND TABLE_NAME = 'planner_tasks'
                      AND COLUMN_NAME = @columnname);
SET @sql := IF(@has_column = 0,
               'ALTER TABLE planner_tasks ADD COLUMN orphaned_from VARCHAR(36) NULL',
               'SELECT 1');
PREPARE stmt FROM @sql; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @columnname := 'orphaned_at';
SET @has_column := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.COLUMNS
                    WHERE TABLE_SCHEMA = @dbname AND TABLE_NAME = 'planner_tasks'
                      AND COLUMN_NAME = @columnname);
SET @sql := IF(@has_column = 0,
               'ALTER TABLE planner_tasks ADD COLUMN orphaned_at BIGINT NULL',
               'SELECT 1');
PREPARE stmt FROM @sql; EXECUTE stmt; DEALLOCATE PREPARE stmt;

-- planner_dates
SET @columnname := 'orphaned_from';
SET @has_column := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.COLUMNS
                    WHERE TABLE_SCHEMA = @dbname AND TABLE_NAME = 'planner_dates'
                      AND COLUMN_NAME = @columnname);
SET @sql := IF(@has_column = 0,
               'ALTER TABLE planner_dates ADD COLUMN orphaned_from VARCHAR(36) NULL',
               'SELECT 1');
PREPARE stmt FROM @sql; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @columnname := 'orphaned_at';
SET @has_column := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.COLUMNS
                    WHERE TABLE_SCHEMA = @dbname AND TABLE_NAME = 'planner_dates'
                      AND COLUMN_NAME = @columnname);
SET @sql := IF(@has_column = 0,
               'ALTER TABLE planner_dates ADD COLUMN orphaned_at BIGINT NULL',
               'SELECT 1');
PREPARE stmt FROM @sql; EXECUTE stmt; DEALLOCATE PREPARE stmt;

-- planner_items
SET @columnname := 'assignee_user_id';
SET @has_column := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.COLUMNS
                    WHERE TABLE_SCHEMA = @dbname AND TABLE_NAME = 'planner_items'
                      AND COLUMN_NAME = @columnname);
SET @sql := IF(@has_column = 0,
               'ALTER TABLE planner_items ADD COLUMN assignee_user_id VARCHAR(36) NULL',
               'SELECT 1');
PREPARE stmt FROM @sql; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @columnname := 'orphaned_from';
SET @has_column := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.COLUMNS
                    WHERE TABLE_SCHEMA = @dbname AND TABLE_NAME = 'planner_items'
                      AND COLUMN_NAME = @columnname);
SET @sql := IF(@has_column = 0,
               'ALTER TABLE planner_items ADD COLUMN orphaned_from VARCHAR(36) NULL',
               'SELECT 1');
PREPARE stmt FROM @sql; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @columnname := 'orphaned_at';
SET @has_column := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.COLUMNS
                    WHERE TABLE_SCHEMA = @dbname AND TABLE_NAME = 'planner_items'
                      AND COLUMN_NAME = @columnname);
SET @sql := IF(@has_column = 0,
               'ALTER TABLE planner_items ADD COLUMN orphaned_at BIGINT NULL',
               'SELECT 1');
PREPARE stmt FROM @sql; EXECUTE stmt; DEALLOCATE PREPARE stmt;

-- The indexes.
SET @has_index := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.STATISTICS
                   WHERE TABLE_SCHEMA = @dbname AND TABLE_NAME = 'planner_tasks'
                     AND INDEX_NAME = 'idx_planner_tasks_orphans');
SET @sql := IF(@has_index = 0,
               'CREATE INDEX idx_planner_tasks_orphans ON planner_tasks (org_id, orphaned_at)',
               'SELECT 1');
PREPARE stmt FROM @sql; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @has_index := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.STATISTICS
                   WHERE TABLE_SCHEMA = @dbname AND TABLE_NAME = 'planner_dates'
                     AND INDEX_NAME = 'idx_planner_dates_orphans');
SET @sql := IF(@has_index = 0,
               'CREATE INDEX idx_planner_dates_orphans ON planner_dates (org_id, orphaned_at)',
               'SELECT 1');
PREPARE stmt FROM @sql; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @has_index := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.STATISTICS
                   WHERE TABLE_SCHEMA = @dbname AND TABLE_NAME = 'planner_items'
                     AND INDEX_NAME = 'idx_planner_items_orphans');
SET @sql := IF(@has_index = 0,
               'CREATE INDEX idx_planner_items_orphans ON planner_items (org_id, orphaned_at)',
               'SELECT 1');
PREPARE stmt FROM @sql; EXECUTE stmt; DEALLOCATE PREPARE stmt;
