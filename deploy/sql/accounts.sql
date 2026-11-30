-- Operator script: the central database `planner` and the three planner accounts
-- (docs/technical-spec/database-schema.md#privileges D1, D3, D17; operations.md#deployment
-- step 2, O9). Run once before the first start, as a MariaDB 11.8 account that may create
-- databases and users and grant the privileges below. Re-running it changes nothing: existing
-- accounts keep their passwords, and granting a privilege already held is a no-op.
--
-- Parameters, as user variables of the session (names and passwords are configuration,
-- operations.md#configuration):
--   @account_host           host part of every account; REQUIRED, no default. Restrict it to
--                           the planner server's address (O9). PLANNER_DB_RUNTIME_HOST must
--                           be this value.
--   @runtime_user           PLANNER_DB_RUNTIME_USER
--   @runtime_password       PLANNER_DB_RUNTIME_PASSWORD
--   @provisioning_user      PLANNER_DB_PROVISIONING_USER
--   @provisioning_password  PLANNER_DB_PROVISIONING_PASSWORD
--   @migration_user         PLANNER_DB_MIGRATION_USER
--   @migration_password     PLANNER_DB_MIGRATION_PASSWORD
--
-- Example:
--   mariadb -u root -p --init-command="SET @account_host='10.0.0.5', \
--     @runtime_user='planner_runtime', @runtime_password='<secret>', \
--     @provisioning_user='planner_provisioning', @provisioning_password='<secret>', \
--     @migration_user='planner_migration', @migration_password='<secret>'" < deploy/sql/accounts.sql
--
-- The script stops at the first error. It assumes an sql_mode without NO_BACKSLASH_ESCAPES,
-- because QUOTE() escapes with backslashes.
--
-- The runtime account receives no account-level privilege: the application grants its
-- table-level privileges through migrations and provisioning (D19).

-- Every parameter is checked before anything is created.
DELIMITER //
BEGIN NOT ATOMIC
  IF @account_host IS NULL OR @account_host = '' THEN
    SIGNAL SQLSTATE '45000'
      SET MESSAGE_TEXT = 'accounts.sql: @account_host is required (the planner server address, O9)';
  END IF;
  IF @runtime_user IS NULL OR @runtime_user = ''
     OR @provisioning_user IS NULL OR @provisioning_user = ''
     OR @migration_user IS NULL OR @migration_user = '' THEN
    SIGNAL SQLSTATE '45000'
      SET MESSAGE_TEXT = 'accounts.sql: @runtime_user, @provisioning_user and @migration_user are required';
  END IF;
  IF @runtime_password IS NULL OR @runtime_password = ''
     OR @provisioning_password IS NULL OR @provisioning_password = ''
     OR @migration_password IS NULL OR @migration_password = '' THEN
    SIGNAL SQLSTATE '45000'
      SET MESSAGE_TEXT = 'accounts.sql: @runtime_password, @provisioning_password and @migration_password are required';
  END IF;
END
//
DELIMITER ;

CREATE DATABASE IF NOT EXISTS planner CHARACTER SET utf8mb4 COLLATE utf8mb4_nopad_bin;

-- Accounts. IDENTIFIED BY and the account name need literals: dynamic SQL.
SET @sql = CONCAT('CREATE USER IF NOT EXISTS ', QUOTE(@runtime_user), '@', QUOTE(@account_host),
                  ' IDENTIFIED BY ', QUOTE(@runtime_password));
PREPARE stmt FROM @sql;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @sql = CONCAT('CREATE USER IF NOT EXISTS ', QUOTE(@provisioning_user), '@', QUOTE(@account_host),
                  ' IDENTIFIED BY ', QUOTE(@provisioning_password));
PREPARE stmt FROM @sql;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @sql = CONCAT('CREATE USER IF NOT EXISTS ', QUOTE(@migration_user), '@', QUOTE(@account_host),
                  ' IDENTIFIED BY ', QUOTE(@migration_password));
PREPARE stmt FROM @sql;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

-- Provisioning: every project database `planner_<project>`. `\_` matches a literal underscore,
-- so `planner\_%` does not match `planner` itself. ALTER: provisioning replays the project
-- catalogue, including its `ALTER TABLE` steps (database-schema.md Privileges).
SET @sql = CONCAT('GRANT CREATE, ALTER, DROP, SELECT, INSERT, UPDATE, DELETE ON `planner\_%`.* TO ',
                  QUOTE(@provisioning_user), '@', QUOTE(@account_host), ' WITH GRANT OPTION');
PREPARE stmt FROM @sql;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

-- Migration: the central database and every project database. No INDEX: migration steps add
-- indexes with `ALTER TABLE ... ADD INDEX`, which needs ALTER (database-schema.md Privileges).
SET @sql = CONCAT('GRANT CREATE, ALTER, DROP, SELECT, INSERT, UPDATE, DELETE ON `planner`.* TO ',
                  QUOTE(@migration_user), '@', QUOTE(@account_host), ' WITH GRANT OPTION');
PREPARE stmt FROM @sql;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @sql = CONCAT('GRANT CREATE, ALTER, DROP, SELECT, INSERT, UPDATE, DELETE ON `planner\_%`.* TO ',
                  QUOTE(@migration_user), '@', QUOTE(@account_host), ' WITH GRANT OPTION');
PREPARE stmt FROM @sql;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

-- An account created by an earlier version of this script held INDEX: remove it. REVOKE of a
-- privilege the database-level grant does not hold succeeds, so a re-run changes nothing.
SET @sql = CONCAT('REVOKE INDEX ON `planner`.* FROM ', QUOTE(@migration_user), '@', QUOTE(@account_host));
PREPARE stmt FROM @sql;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @sql = CONCAT('REVOKE INDEX ON `planner\_%`.* FROM ', QUOTE(@migration_user), '@', QUOTE(@account_host));
PREPARE stmt FROM @sql;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @sql = NULL;
