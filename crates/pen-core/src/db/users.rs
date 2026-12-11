//! User persistence — replaces Prisma `user` / `user_limits` access.

use anyhow::Result;
use sqlx::PgPool;

use crate::models::{User, UserLimits};

pub async fn get_user(pool: &PgPool, user_id: &str) -> Result<Option<User>> {
    let user = sqlx::query_as::<_, User>(
        r#"SELECT id, email, first_name, last_name, avatar_url, is_active, is_admin,
                  autocompletion_enabled, onboarding_completed, settings, beta_status,
                  created_at, updated_at, last_login_at
           FROM users WHERE id = $1"#,
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(user)
}

pub async fn get_user_by_email(pool: &PgPool, email: &str) -> Result<Option<User>> {
    let user = sqlx::query_as::<_, User>(
        r#"SELECT id, email, first_name, last_name, avatar_url, is_active, is_admin,
                  autocompletion_enabled, onboarding_completed, settings, beta_status,
                  created_at, updated_at, last_login_at
           FROM users WHERE email = $1"#,
    )
    .bind(email)
    .fetch_optional(pool)
    .await?;
    Ok(user)
}

/// Upsert performed on first sight of a Clerk principal (`UserSyncService`).
#[allow(clippy::too_many_arguments)]
pub async fn sync_user(
    pool: &PgPool,
    id: &str,
    email: &str,
    first_name: &str,
    last_name: &str,
    avatar_url: Option<&str>,
) -> Result<User> {
    let user = sqlx::query_as::<_, User>(
        r#"
        INSERT INTO users (id, email, first_name, last_name, avatar_url, created_at, updated_at, last_login_at)
        VALUES ($1, $2, $3, $4, $5, now(), now(), now())
        ON CONFLICT (id) DO UPDATE SET
            email = EXCLUDED.email,
            first_name = EXCLUDED.first_name,
            last_name = EXCLUDED.last_name,
            avatar_url = COALESCE(EXCLUDED.avatar_url, users.avatar_url),
            last_login_at = now(),
            updated_at = now()
        RETURNING id, email, first_name, last_name, avatar_url, is_active, is_admin,
                  autocompletion_enabled, onboarding_completed, settings, beta_status,
                  created_at, updated_at, last_login_at
        "#,
    )
    .bind(id)
    .bind(email)
    .bind(first_name)
    .bind(last_name)
    .bind(avatar_url)
    .fetch_one(pool)
    .await?;
    Ok(user)
}

pub async fn update_profile(
    pool: &PgPool,
    user_id: &str,
    first_name: Option<&str>,
    last_name: Option<&str>,
    avatar_url: Option<&str>,
    settings: Option<&serde_json::Value>,
) -> Result<User> {
    let user = sqlx::query_as::<_, User>(
        r#"
        UPDATE users SET
            first_name = COALESCE($2, first_name),
            last_name = COALESCE($3, last_name),
            avatar_url = COALESCE($4, avatar_url),
            settings = COALESCE($5, settings),
            updated_at = now()
        WHERE id = $1
        RETURNING id, email, first_name, last_name, avatar_url, is_active, is_admin,
                  autocompletion_enabled, onboarding_completed, settings, beta_status,
                  created_at, updated_at, last_login_at
        "#,
    )
    .bind(user_id)
    .bind(first_name)
    .bind(last_name)
    .bind(avatar_url)
    .bind(settings)
    .fetch_one(pool)
    .await?;
    Ok(user)
}

pub async fn set_autocompletion(pool: &PgPool, user_id: &str, enabled: bool) -> Result<()> {
    sqlx::query("UPDATE users SET autocompletion_enabled = $2, updated_at = now() WHERE id = $1")
        .bind(user_id)
        .bind(enabled)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn set_onboarding_completed(pool: &PgPool, user_id: &str, completed: bool) -> Result<()> {
    sqlx::query("UPDATE users SET onboarding_completed = $2, updated_at = now() WHERE id = $1")
        .bind(user_id)
        .bind(completed)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn toggle_user_status(pool: &PgPool, user_id: &str, is_active: bool) -> Result<User> {
    let user = sqlx::query_as::<_, User>(
        r#"UPDATE users SET is_active = $2, updated_at = now() WHERE id = $1
           RETURNING id, email, first_name, last_name, avatar_url, is_active, is_admin,
                     autocompletion_enabled, onboarding_completed, settings, beta_status,
                     created_at, updated_at, last_login_at"#,
    )
    .bind(user_id)
    .bind(is_active)
    .fetch_one(pool)
    .await?;
    Ok(user)
}

/// Fetch (or lazily create) the `user_limits` row for a user.
pub async fn get_or_create_limits(pool: &PgPool, user_id: &str) -> Result<UserLimits> {
    let limits = sqlx::query_as::<_, UserLimits>(
        r#"
        INSERT INTO user_limits (user_id, created_at, updated_at, last_reset_at)
        VALUES ($1, now(), now(), now())
        ON CONFLICT (user_id) DO UPDATE SET updated_at = user_limits.updated_at
        RETURNING user_id, ai_credits_used, ai_credits_limit, workspaces_used, workspaces_limit,
                  projects_used, projects_limit, custom_quizzes_used, custom_quizzes_limit,
                  preset_sequences_used, preset_sequences_limit, pages_limit, pages_used,
                  advanced_quizzes_used, advanced_quizzes_limit, questions_per_quiz_limit,
                  pages_selection_limit, last_reset_at, reset_type
        "#,
    )
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(limits)
}
