//! Route assembly — mirrors the Express mounting order of `src/index.ts`.

pub mod admin;
pub mod agents;
pub mod ai;
pub mod beta;
pub mod billing;
pub mod content;
pub mod conversations;
pub mod credits;
pub mod health;
pub mod jobs;
pub mod limits;
pub mod pages;
pub mod paddle;
pub mod projects;
pub mod quiz;
pub mod updates;
pub mod users;
pub mod workspaces;

use axum::routing::{get, post, put};
use axum::Router;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowCredentials, AllowOrigin, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;

use crate::middleware::{authenticate, optional_auth, rate_limit, RateLimitConfig};
use crate::state::AppState;

pub fn router(state: AppState) -> Router<AppState> {
    let cfg = state.config();

    // ── Rate limit scopes (parity with rateLimiting.ts) ────────────────────
    let global_rl = RateLimitConfig::new(
        state.clone(),
        "global",
        cfg.rate_limit_per_minute,
        60,
    );
    let auth_rl = RateLimitConfig::new(
        state.clone(),
        "auth",
        cfg.auth_rate_limit_per_15min,
        15 * 60,
    );
    let ai_rl = RateLimitConfig::new(state.clone(), "ai", cfg.ai_rate_limit_per_minute, 60);
    let ai_burst_rl = RateLimitConfig::new(state.clone(), "ai-burst", cfg.ai_rate_limit_per_minute * 3, 60);
    let quiz_rl = RateLimitConfig::new(state.clone(), "quiz", cfg.quiz_rate_limit_per_hour, 60 * 60);
    let assistant_rl = RateLimitConfig::new(state.clone(), "assistant", 30, 60);

    // ── Public / unauthenticated routers ──────────────────────────────────
    let health_router = Router::new()
        .route("/", get(health::health))
        .route("/db", get(health::db_health));

    let beta_public = Router::new()
        .route("/status", get(beta::status))
        .route("/waitlist", post(beta::join_waitlist));

    // ── Authenticated routers ─────────────────────────────────────────────
    let user_router = Router::new()
        .route("/personalization", get(users::get_personalization).put(users::put_personalization))
        .route("/profile", get(users::profile).put(users::update_profile))
        .route("/onboarding", post(users::complete_onboarding))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let workspace_router = Router::new()
        .route("/", post(workspaces::create).get(workspaces::list))
        .route("/{id}", get(workspaces::get).put(workspaces::update).delete(workspaces::delete))
        .route("/{id}/pages", get(workspaces::pages))
        .route("/{id}/members", get(workspaces::members).post(workspaces::add_member))
        .route("/{id}/members/{userId}", axum::routing::delete(workspaces::remove_member))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let project_router = Router::new()
        .route("/", post(projects::create))
        .route("/workspace/{workspaceId}", get(projects::list_by_workspace))
        .route("/{id}", get(projects::get).put(projects::update).delete(projects::delete))
        .route("/{id}/restore", post(projects::restore))
        .route("/{id}/pin", axum::routing::patch(projects::pin))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let page_router = Router::new()
        .route("/", post(pages::create))
        .route("/recent", get(pages::recent))
        .route("/search", get(pages::search))
        .route("/project/{projectId}", get(pages::list_by_project))
        .route("/trash", get(pages::trash).delete(pages::empty_trash))
        .route("/trash/bulk-delete", post(pages::bulk_delete))
        .route("/cleanup/archived", axum::routing::delete(pages::cleanup_archived))
        .route("/{id}", get(pages::get).put(pages::update).delete(pages::delete))
        .route("/{id}/archive", post(pages::archive))
        .route("/{id}/restore", post(pages::restore))
        .route("/{id}/pin", axum::routing::patch(pages::pin))
        .route("/{id}/icon", axum::routing::patch(pages::icon))
        .route("/{pageId}/blocknote-content", get(pages::get_blocknote).put(pages::put_blocknote).post(pages::put_blocknote))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let content_router = Router::new()
        .route("/", get(content::overview))
        .route("/workspace", get(content::workspace_overview))
        .route("/projects", get(content::projects).post(content::create_project))
        .route("/pages", get(content::pages).post(content::create_page))
        .route("/projects/{id}", put(content::update_project).delete(content::delete_project))
        .route("/pages/{id}", axum::routing::delete(content::delete_page))
        .route("/projects/{id}/pin", axum::routing::patch(content::pin_project))
        .route("/pages/{id}/pin", axum::routing::patch(content::pin_page))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let ai_router = Router::new()
        .route("/chat", post(ai::chat))
        .route("/models", get(ai::list_models))
        .route_layer(axum::middleware::from_fn_with_state(ai_burst_rl.clone(), rate_limit))
        .route_layer(axum::middleware::from_fn_with_state(ai_rl.clone(), rate_limit))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let chat_alias = Router::new()
        .route("/", post(ai::chat_alias))
        .route_layer(axum::middleware::from_fn_with_state(ai_rl.clone(), rate_limit))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let credits_router = Router::new()
        .route("/deduct", post(credits::deduct))
        .route("/remaining", get(credits::remaining))
        .route("/can-use", get(credits::can_use))
        .route("/refund", post(credits::refund))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let conversations_router = Router::new()
        .route("/", get(conversations::list).post(conversations::create))
        .route("/{id}", get(conversations::get).put(conversations::update).delete(conversations::delete))
        .route("/{id}/messages", get(conversations::messages).post(conversations::add_message))
        .route("/{id}/generate-title", post(conversations::generate_title))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let quiz_router = Router::new()
        .route("/generate", post(quiz::generate))
        .route("/history", get(quiz::history))
        .route("/preferences", get(quiz::get_preferences).put(quiz::put_preferences))
        .route("/{id}", get(quiz::get))
        .route("/{id}/submit", post(quiz::submit))
        .route("/{id}/complete", post(quiz::complete))
        .route("/preset/start", post(quiz::preset_start))
        .route("/sequence/{sequenceId}", get(quiz::sequence_get))
        .route("/sequence/{sequenceId}/next", post(quiz::sequence_next))
        .route("/sequence/{sequenceId}/results", get(quiz::sequence_results))
        .route_layer(axum::middleware::from_fn_with_state(quiz_rl.clone(), rate_limit))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let billing_router = Router::new()
        .route("/subscription", get(billing::subscription))
        .route("/stats", get(billing::stats))
        .route("/checkout-session", post(billing::checkout_session))
        .route("/portal-url", get(billing::portal_url))
        .route("/cancel", post(billing::cancel))
        .route("/change-plan", post(billing::change_plan))
        .route("/prices", get(billing::prices))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let limits_router = Router::new()
        .route("/", get(limits::get_limits))
        .route("/sync", put(limits::sync_limits))
        .route("/increment", post(limits::increment))
        .route("/decrement", post(limits::decrement))
        .route("/can-create/{kind}", get(limits::can_create))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let agents_router = Router::new()
        .route("/presets", get(agents::presets))
        .route("/custom", get(agents::list_custom).post(agents::create_custom))
        .route("/custom/{id}", put(agents::update_custom).delete(agents::delete_custom))
        .route("/favorites", get(agents::favorites).post(agents::add_favorite))
        .route("/favorites/{agentId}", axum::routing::delete(agents::remove_favorite))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let admin_router = Router::new()
        .route("/check", get(admin::check_admin))
        .route("/health", get(admin::health))
        .route("/dashboard", get(admin::dashboard))
        .route("/users", get(admin::list_users))
        .route("/users/{userId}/notes", get(admin::get_notes).post(admin::create_note))
        .route("/users/{userId}/toggle-status", post(admin::toggle_status))
        .route("/users/{userId}/quizzes", get(admin::user_quizzes))
        .route("/alerts", get(admin::alerts))
        .route("/alerts/{id}/acknowledge", axum::routing::patch(admin::acknowledge_alert))
        .route("/impersonate/end", post(admin::end_impersonation))
        .route("/impersonate/{userId}", post(admin::start_impersonation))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let beta_router = Router::new()
        .route("/reactivate", post(beta::reactivate))
        .route("/deactivate", post(beta::deactivate))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate))
        .merge(beta_public);

    let updates_router = Router::new()
        .route("/", get(updates::list))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let jobs_router = Router::new()
        .route("/{jobId}", get(jobs::get_job).delete(jobs::cancel_job))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    let assistant_router = Router::new()
        .route("/wikipedia/search", get(ai::wikipedia_search))
        .route_layer(axum::middleware::from_fn_with_state(assistant_rl.clone(), rate_limit))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    // Auth-scoped router (brute-force protection).
    let auth_router = Router::new()
        .route("/profile", get(users::profile))
        .route_layer(axum::middleware::from_fn_with_state(auth_rl.clone(), rate_limit))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), authenticate));

    // ── Main router: everything behind the global rate limit ──────────────
    let api = Router::new()
        .nest("/auth", auth_router)
        .nest("/content", content_router)
        .nest("/workspaces", workspace_router)
        .nest("/projects", project_router)
        .nest("/pages", page_router)
        .nest("/ai", ai_router)
        .nest("/assistant", assistant_router)
        .nest("/conversations", conversations_router)
        .nest("/quiz", quiz_router)
        .nest("/billing", billing_router)
        .nest("/limits", limits_router)
        .nest("/ai-credits", credits_router)
        .nest("/agents", agents_router)
        .nest("/admin", admin_router)
        .nest("/beta", beta_router)
        .nest("/updates", updates_router)
        .nest("/jobs", jobs_router)
        .nest("/user", user_router);

    let protected = Router::new()
        .merge(api)
        .layer(axum::middleware::from_fn_with_state(global_rl, rate_limit));

    // 🏓 Paddle webhook — raw body, registered BEFORE rate limiting (parity).
    let webhooks = paddle::router();

    // BlockNote AI alias: POST /api/chat → ai chat handler.
    let chat = Router::new().nest("/api/chat", chat_alias);

    let cors = build_cors(&cfg.client_urls);

    protected
        .merge(webhooks)
        .merge(chat)
        .merge(health_router)
        .layer(RequestBodyLimitLayer::new(10 * 1024 * 1024))
        .layer(compression_layer())
        .layer(cors)
}

fn build_cors(client_urls: &[String]) -> CorsLayer {
    let origins: Vec<axum::http::HeaderValue> = client_urls
        .iter()
        .filter_map(|u| u.parse().ok())
        .collect();
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_credentials(AllowCredentials::yes())
        .allow_methods([
            axum::http::Method::GET,
            axum::http::Method::POST,
            axum::http::Method::PUT,
            axum::http::Method::DELETE,
            axum::http::Method::PATCH,
            axum::http::Method::OPTIONS,
        ])
        .allow_headers([
            axum::http::header::CONTENT_TYPE,
            axum::http::header::AUTHORIZATION,
            axum::http::header::ACCEPT,
            axum::http::header::ORIGIN,
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderName::from_static("x-requested-with"),
            axum::http::HeaderName::from_static("x-test-user-id"),
            axum::http::HeaderName::from_static("x-test-auth-secret"),
            axum::http::HeaderName::from_static("x-impersonation-token"),
        ])
        .expose_headers([
            axum::http::header::CONTENT_LENGTH,
            axum::http::HeaderName::from_static("x-request-id"),
        ])
        .max_age(std::time::Duration::from_secs(86400))
}

/// Compression EXCLUDING SSE streams (`text/event-stream`), parity with the
/// former `compression({ filter })` setup. tower-http's predicate inspects the
/// response only.
fn compression_layer() -> CompressionLayer<impl tower_http::compression::Predicate> {
    CompressionLayer::new().compress_when(
        |_status: axum::http::StatusCode,
         _version: axum::http::Version,
         headers: &axum::http::HeaderMap,
         _ext: &axum::http::Extensions| {
            !headers
                .get(axum::http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.contains("text/event-stream"))
                .unwrap_or(false)
        },
    )
}
