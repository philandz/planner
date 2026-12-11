-- Re-applyable version of 20261203400001_planner_orphans.sql.
--
-- The original migration ends with plain `ALTER TABLE ... ADD COLUMN` statements and
-- plain `CREATE INDEX` statements, none of which are re-runnable: once they exist
-- they fail with "Duplicate column name" (1060) or "Duplicate key name" (1061).
-- `run_idempotent` swallows that error, so the migration was never recorded in
-- `_sqlx_migrations` and was retried (and failed) on every service start.
--
-- This file adds each column and index only when it is missing, so it succeeds
-- whether they are already there or not. The DDL is identical to the original;
-- only the "add if missing" logic is new.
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

-- The three indexes of the original migration.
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
