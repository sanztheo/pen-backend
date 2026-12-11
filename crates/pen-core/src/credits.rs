//! AI credit middleware logic — plan-aware pricing of each AI action.
//!
//! Port of `src/middlewares/requireAICredits.ts` + `src/services/credits/*`.

use anyhow::Result;
use serde_json::{json, Value};

use crate::ai::models::{find_selectable_model, SelectableModel};
use crate::config::SubscriptionPlan;
use crate::db::billing::get_subscription_by_user;
use crate::db::credits::{deduct_credits, refund_credits, DeductionOutcome};
use crate::redis::RedisStore;
use sqlx::PgPool;

pub struct CreditDecision {
    pub cost: f64,
    pub action: String,
    pub model: Option<SelectableModel>,
}

/// STRICT model-selection validation (PRE-MORTEM #7): a composite id sent by
/// the client MUST resolve to a known model and be allowed for the user's plan.
/// No silent fallback to multiplier=1.
pub async fn resolve_cost(
    pool: &PgPool,
    user_id: &str,
    base_cost: f64,
    action: &str,
    model_composite_id: Option<&str>,
) -> Result<std::result::Result<CreditDecision, Value>> {
    let mut multiplier = 1.0;
    let mut model: Option<SelectableModel> = None;

    if let Some(composite) = model_composite_id {
        let selected = find_selectable_model(composite);
        let Some(selected) = selected else {
            return Ok(Err(json!({
                "success": false,
                "error": "INVALID_MODEL_SELECTION",
                "modelId": composite,
            })));
        };

        let sub = get_subscription_by_user(pool, user_id).await?;
        let user_plan =
            SubscriptionPlan::parse(sub.as_ref().map(|s| s.plan.as_str()).unwrap_or("free_user"));
        if user_plan.rank() < selected.required_plan.rank() {
            return Ok(Err(json!({
                "success": false,
                "error": "MODEL_NOT_IN_PLAN",
                "plan": user_plan.as_str(),
                "model": selected.id,
            })));
        }
        multiplier = selected.credit_multiplier;
        model = Some(selected);
    }

    Ok(Ok(CreditDecision {
        cost: base_cost * multiplier,
        action: action.to_string(),
        model,
    }))
}

/// Check + increment the daily quota for premium/elite models (midnight UTC reset).
pub async fn check_daily_model_limit(
    redis: &RedisStore,
    user_id: &str,
    daily_limit: f64,
    cost: f64,
) -> (bool, f64) {
    if daily_limit <= 0.0 {
        return (false, 0.0);
    }
    let key = format!(
        "daily_model_limit:{user_id}:{}",
        chrono::Utc::now().format("%Y-%m-%d")
    );
    let used: f64 = redis
        .get_json::<f64>(&key)
        .await
        .ok()
        .flatten()
        .unwrap_or(0.0);
    let remaining = (daily_limit - used).max(0.0);
    if used + cost > daily_limit {
        return (false, remaining);
    }
    let _ = redis.set_json(&key, &(used + cost), Some(60 * 60 * 26)).await;
    (true, (daily_limit - used - cost).max(0.0))
}

/// Full middleware pipeline: model gate → daily limit → deduction.
pub struct CreditsEnforcer<'a> {
    pub pool: &'a PgPool,
    pub redis: &'a RedisStore,
}

pub enum CreditsDenied {
    /// 429 — daily premium-model quota exhausted.
    DailyLimit { remaining: f64, daily_limit: f64 },
    /// 403 — not enough credits.
    Quota(DeductionOutcome),
}

impl CreditsEnforcer<'_> {
    pub async fn enforce(
        &self,
        user_id: &str,
        decision: &CreditDecision,
    ) -> std::result::Result<DeductionOutcome, CreditsDenied> {
        let model = decision.model.as_ref();
        let is_expensive = matches!(
            model.map(|m| m.credit_tier),
            Some(crate::ai::models::CreditTier::Premium | crate::ai::models::CreditTier::Elite)
        );

        if is_expensive {
            let model = model.expect("checked");
            let daily_limit = plan_daily_expensive_limit(self.pool, user_id).await;
            let (allowed, remaining) =
                check_daily_model_limit(self.redis, user_id, daily_limit, decision.cost).await;
            if !allowed {
                return Err(CreditsDenied::DailyLimit {
                    remaining,
                    daily_limit,
                });
            }
            let _ = model;
        }

        let outcome = deduct_credits(self.pool, user_id, decision.cost, Some(&decision.action))
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "[CREDITS] deduction failed");
                CreditsDenied::Quota(DeductionOutcome {
                    success: false,
                    remaining_credits: 0.0,
                    limit_reached: false,
                    message: "Erreur interne lors de la vérification des crédits".into(),
                })
            })?;

        if !outcome.success {
            return Err(CreditsDenied::Quota(outcome));
        }
        Ok(outcome)
    }

    /// Refund the full cost of a failed generation (stream error before finish).
    pub async fn refund_on_failure(&self, user_id: &str, decision: &CreditDecision) {
        if let Err(e) = refund_credits(
            self.pool,
            user_id,
            decision.cost,
            Some(&decision.action),
            Some("generation_failed"),
        )
        .await
        {
            tracing::error!(error = %e, "[CREDITS] refund failed");
        }
    }
}

async fn plan_daily_expensive_limit(pool: &PgPool, user_id: &str) -> f64 {
    let plan = get_subscription_by_user(pool, user_id)
        .await
        .ok()
        .flatten()
        .map(|s| SubscriptionPlan::parse(&s.plan))
        .unwrap_or(SubscriptionPlan::FreeUser);
    crate::models::plan_limits(plan)
        .daily_expensive_model_limit
        .max(0) as f64
}
