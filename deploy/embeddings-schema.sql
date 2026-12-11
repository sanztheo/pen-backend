-- Embeddings schema (pgvector) — apply MANUALLY to the database referenced by
-- EMBEDDING_DATABASE_URL. Kept outside sqlx migrations because it targets a
-- separate database (former prisma/schema-embeddings.prisma).
--
--   psql "$EMBEDDING_DATABASE_URL" -f deploy/embeddings-schema.sql

CREATE EXTENSION IF NOT EXISTS vector;

CREATE TYPE "RAGSourceType" AS ENUM ('PDF','WIKIPEDIA','WEB_PAGE','WORKSPACE_PAGE','TEXT_FILE','USER_NOTES');
CREATE TYPE "RAGSourceStatus" AS ENUM ('PROCESSING','COMPLETED','FAILED','INDEXING');

CREATE TABLE "rag_sources" (
    "id" uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    "user_id" varchar(255),
    "workspace_id" uuid,
    "source_type" "RAGSourceType" NOT NULL,
    "title" varchar(500) NOT NULL,
    "original_url" text,
    "file_name" varchar(255),
    "file_size" integer,
    "mime_type" varchar(100),
    "total_pages" integer,
    "total_chunks" integer NOT NULL DEFAULT 0,
    "metadata" jsonb NOT NULL DEFAULT '{}'::jsonb,
    "status" "RAGSourceStatus" NOT NULL DEFAULT 'PROCESSING',
    "error_message" text,
    "is_global" boolean NOT NULL DEFAULT false,
    "last_used_at" timestamptz(6),
    "created_at" timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updated_at" timestamptz(6) NOT NULL
);
CREATE INDEX "rag_sources_user_id_source_type_idx" ON "rag_sources" ("user_id", "source_type");
CREATE INDEX "rag_sources_workspace_id_idx" ON "rag_sources" ("workspace_id");
CREATE INDEX "rag_sources_status_idx" ON "rag_sources" ("status");
CREATE INDEX "rag_sources_is_global_source_type_title_idx" ON "rag_sources" ("is_global", "source_type", "title");
CREATE INDEX "rag_sources_title_source_type_idx" ON "rag_sources" ("title", "source_type");

CREATE TABLE "rag_chunks" (
    "id" uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    "source_id" uuid NOT NULL REFERENCES "rag_sources"("id") ON DELETE CASCADE ON UPDATE CASCADE,
    "chunk_index" integer NOT NULL,
    "content" text NOT NULL,
    "clean_content" text NOT NULL,
    "embedding" vector(1536),
    "token_count" integer NOT NULL,
    "page_number" integer,
    "section_title" varchar(255),
    "start_offset" integer,
    "end_offset" integer,
    "quality" double precision NOT NULL DEFAULT 1.0,
    "language" varchar(5) NOT NULL DEFAULT 'fr',
    "created_at" timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE UNIQUE INDEX "rag_chunks_source_id_chunk_index_key" ON "rag_chunks" ("source_id", "chunk_index");
CREATE INDEX "rag_chunks_source_id_idx" ON "rag_chunks" ("source_id");
CREATE INDEX "rag_chunks_quality_idx" ON "rag_chunks" ("quality");

CREATE TABLE "rag_sessions" (
    "id" uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    "user_id" varchar(255) NOT NULL,
    "workspace_id" uuid,
    "session_key" varchar(100) NOT NULL,
    "title" varchar(255),
    "queries" jsonb NOT NULL DEFAULT '[]'::jsonb,
    "responses" jsonb NOT NULL DEFAULT '[]'::jsonb,
    "context" jsonb NOT NULL DEFAULT '{}'::jsonb,
    "total_queries" integer NOT NULL DEFAULT 0,
    "last_query_at" timestamptz(6),
    "is_active" boolean NOT NULL DEFAULT true,
    "created_at" timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updated_at" timestamptz(6) NOT NULL
);
CREATE UNIQUE INDEX "rag_sessions_session_key_key" ON "rag_sessions" ("session_key");
CREATE INDEX "rag_sessions_user_id_idx" ON "rag_sessions" ("user_id");
CREATE INDEX "rag_sessions_workspace_id_idx" ON "rag_sessions" ("workspace_id");
CREATE INDEX "rag_sessions_session_key_idx" ON "rag_sessions" ("session_key");
CREATE INDEX "rag_sessions_is_active_last_query_at_idx" ON "rag_sessions" ("is_active", "last_query_at");

-- Implicit m-n relation Prisma generated for RAGSession ↔ RAGSource.
CREATE TABLE "_SessionSources" (
    "A" uuid NOT NULL REFERENCES "rag_sessions"("id") ON DELETE CASCADE ON UPDATE CASCADE,
    "B" uuid NOT NULL REFERENCES "rag_sources"("id") ON DELETE CASCADE ON UPDATE CASCADE,
    CONSTRAINT "_SessionSources_AB_pkey" PRIMARY KEY ("A", "B")
);
CREATE INDEX "_SessionSources_B_index" ON "_SessionSources" ("B");

-- Partial expression index for trash cleanupEmbeddingsForPages (idempotent).
CREATE INDEX IF NOT EXISTS "rag_source_page_id_idx"
  ON "rag_sources" ((metadata->>'pageId'))
  WHERE source_type = 'WORKSPACE_PAGE';
