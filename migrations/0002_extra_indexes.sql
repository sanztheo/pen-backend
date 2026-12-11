-- 0002_extra_indexes.sql — partial/expression indexes that the Prisma DSL
-- could not express (formerly prisma/sql/*.sql). Idempotent.

-- Partial index for the trash purge cron (bounded to archived rows only).
CREATE INDEX IF NOT EXISTS "page_archived_at_partial_idx"
  ON "pages" ("archived_at")
  WHERE "is_archived" = true;
