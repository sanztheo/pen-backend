//! Strict environment configuration.
//!
//! Parity with `src/utils/config.ts` + `src/config/paddle.ts` + boot guards in
//! `src/index.ts`. Rule from CLAUDE.md: never silently default a required
//! variable — fail fast at boot instead.

use std::collections::HashMap;
use std::env;

use anyhow::{anyhow, bail, Context, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Env {
    Development,
    Production,
    Test,
}

impl Env {
    fn parse(raw: &str) -> Self {
        match raw {
            "production" | "prod" => Self::Production,
            "test" => Self::Test,
            _ => Self::Development,
        }
    }

    pub fn is_production(self) -> bool {
        matches!(self, Self::Production)
    }

    pub fn is_development(self) -> bool {
        matches!(self, Self::Development)
    }
}

/// Paddle billing identifiers — all mandatory (see `src/config/paddle.ts`).
#[derive(Debug, Clone)]
pub struct PaddleConfig {
    pub environment: String,
    pub api_key: String,
    pub webhook_secret: String,
    pub product_premium: String,
    pub product_ultra: String,
    pub price_premium_monthly: String,
    pub price_premium_yearly: String,
    pub price_ultra_monthly: String,
    pub price_ultra_yearly: String,
    pub trial_enabled: bool,
    pub trial_duration_days: u32,
}

impl PaddleConfig {
    pub fn is_premium_product(&self, product_id: &str) -> bool {
        product_id == self.product_premium
    }

    pub fn is_ultra_product(&self, product_id: &str) -> bool {
        !product_id.is_empty() && product_id == self.product_ultra
    }

    pub fn is_premium_price(&self, price_id: &str) -> bool {
        price_id == self.price_premium_monthly || price_id == self.price_premium_yearly
    }

    pub fn is_ultra_price(&self, price_id: &str) -> bool {
        !price_id.is_empty()
            && (price_id == self.price_ultra_monthly || price_id == self.price_ultra_yearly)
    }

    /// Map a Paddle product id to a subscription plan.
    pub fn plan_from_product(&self, product_id: &str) -> SubscriptionPlan {
        if self.is_premium_product(product_id) {
            SubscriptionPlan::Premium
        } else if self.is_ultra_product(product_id) {
            SubscriptionPlan::Ultra
        } else {
            SubscriptionPlan::FreeUser
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionPlan {
    FreeUser,
    Premium,
    Ultra,
}

impl SubscriptionPlan {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FreeUser => "free_user",
            Self::Premium => "premium",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw {
            "premium" => Self::Premium,
            "ultra" => Self::Ultra,
            _ => Self::FreeUser,
        }
    }

    /// Plan ranking used for model-access checks (PRE-MORTEM #7).
    pub fn rank(self) -> u8 {
        match self {
            Self::FreeUser => 0,
            Self::Premium => 1,
            Self::Ultra => 2,
        }
    }
}

/// Multi-provider AI keys — optional per provider (missing key disables it).
#[derive(Debug, Clone, Default)]
pub struct AiKeys {
    pub openai: Option<String>,
    pub anthropic: Option<String>,
    pub google: Option<String>,
    pub deepseek: Option<String>,
    pub xai: Option<String>,
    pub moonshot: Option<String>,
    pub mistral: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CloudinaryConfig {
    pub cloud_name: String,
    pub api_key: String,
    pub api_secret: String,
}

/// Guarded test-auth mode (5 safeguards — see `src/middlewares/auth.ts`).
#[derive(Debug, Clone)]
pub struct TestAuthConfig {
    pub secret: String,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    pub env: Env,
    pub client_urls: Vec<String>,
    pub replica_count: u32,

    pub database_url: String,
    pub embedding_database_url: String,
    pub redis_url: String,

    pub clerk_secret_key: String,
    pub clerk_issuer: Option<String>,

    pub paddle: PaddleConfig,
    pub ai: AiKeys,

    pub resend_api_key: Option<String>,
    pub cloudinary: Option<CloudinaryConfig>,
    pub mem0_api_key: Option<String>,
    pub test_auth: Option<TestAuthConfig>,
    pub enable_test_cron: bool,

    pub rate_limit_per_minute: u64,
    pub auth_rate_limit_per_15min: u64,
    pub ai_rate_limit_per_minute: u64,
    pub quiz_rate_limit_per_hour: u64,
}

fn required(map: &HashMap<String, String>, key: &str) -> Result<String> {
    map.get(key)
        .filter(|v| !v.trim().is_empty())
        .cloned()
        .ok_or_else(|| anyhow!("Missing required env: {key} — check Infisical /Backend"))
}

fn optional(map: &HashMap<String, String>, key: &str) -> Option<String> {
    map.get(key)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Production domains that must never host test-auth (safeguard #4).
const PRODUCTION_DOMAINS: [&str; 8] = [
    "pennote.app",
    "pennote.io",
    "pennote.fr",
    "vercel.app",
    "railway.app",
    ".vercel.app",
    ".railway.app",
    "app.pennote.fr",
];

impl Config {
    /// Load configuration from the process environment. Fails fast on any
    /// missing required variable (CLAUDE.md rule).
    pub fn from_env() -> Result<Self> {
        Self::build(&env::vars().collect())
    }

    pub fn build(map: &HashMap<String, String>) -> Result<Self> {
        let env_raw = map
            .get("NODE_ENV")
            .cloned()
            .unwrap_or_else(|| "development".to_string());
        let env = Env::parse(&env_raw);

        let port: u16 = map
            .get("PORT")
            .map(|v| {
                v.parse::<u16>()
                    .with_context(|| format!("Invalid PORT: {v}"))
            })
            .transpose()?
            .unwrap_or(3001);

        // 🛡️ BOOT GUARD — single-replica only (PRE-MORTEM #17): the Yjs document
        // map, page-edit mutex and tool-result cache are in-memory.
        let replica_count: u32 = map
            .get("REPLICA_COUNT")
            .map(|v| {
                v.parse::<u32>()
                    .with_context(|| format!("Invalid REPLICA_COUNT: {v}"))
            })
            .transpose()?
            .unwrap_or(1);
        if replica_count > 1 {
            bail!(
                "BOOT_GUARD: REPLICA_COUNT > 1 detected but pageEditMutex/Yjs LRU/cache are in-memory. \
                 Migrate to a distributed lock before scaling. See PRE-MORTEM.md #17."
            );
        }

        let client_urls_raw = match map.get("CLIENT_URL") {
            Some(v) if !v.trim().is_empty() => v.clone(),
            _ if env.is_production() => {
                "https://pen-frontend-ashy.vercel.app,https://app.pennote.fr".to_string()
            }
            _ => "http://localhost:5173,http://localhost:3000,http://localhost:4173".to_string(),
        };
        let client_urls: Vec<String> = client_urls_raw
            .split(',')
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .collect();

        let paddle = PaddleConfig {
            environment: required(map, "PADDLE_ENVIRONMENT")?,
            api_key: required(map, "PADDLE_API_KEY")?,
            webhook_secret: required(map, "PADDLE_WEBHOOK_SECRET")?,
            product_premium: required(map, "PRODUCT")?,
            product_ultra: required(map, "ULTRAPRODUCT")?,
            price_premium_monthly: required(map, "PREMIUMMONTHLY")?,
            price_premium_yearly: required(map, "PREMIUMYEARLY")?,
            price_ultra_monthly: required(map, "ULTRAMONTHLY")?,
            price_ultra_yearly: required(map, "ULTRAYEARLY")?,
            trial_enabled: true,
            trial_duration_days: 7,
        };

        let ai = AiKeys {
            openai: optional(map, "OPENAI_API_KEY"),
            anthropic: optional(map, "ANTHROPIC_API_KEY"),
            google: optional(map, "GEMINI_API_KEY")
                .or_else(|| optional(map, "GOOGLE_GENERATIVE_AI_API_KEY")),
            deepseek: optional(map, "DEEPSEEK_API_KEY"),
            xai: optional(map, "XAI_API_KEY"),
            moonshot: optional(map, "MOONSHOT_API_KEY").or_else(|| optional(map, "KIMI_API_KEY")),
            mistral: optional(map, "MISTRAL_API_KEY"),
        };

        let cloudinary = match (
            optional(map, "CLOUDINARY_CLOUD_NAME"),
            optional(map, "CLOUDINARY_API_KEY"),
            optional(map, "CLOUDINARY_API_SECRET"),
        ) {
            (Some(cloud_name), Some(api_key), Some(api_secret)) => Some(CloudinaryConfig {
                cloud_name,
                api_key,
                api_secret,
            }),
            _ => None,
        };

        // 🛡️ TEST AUTH — 5-layer safety (see src/middlewares/auth.ts).
        let test_auth = {
            let enabled = map.get("ENABLE_TEST_AUTH").map(String::as_str) == Some("true");
            let secret = optional(map, "TEST_AUTH_SECRET");
            let has_prod_domain = client_urls_raw
                .to_lowercase()
                .split(',')
                .any(|u| PRODUCTION_DOMAINS.iter().any(|d| u.contains(d)));
            match (env.is_development(), enabled, secret, has_prod_domain) {
                (true, true, Some(secret), false) => Some(TestAuthConfig { secret }),
                (false, true, _, _) => {
                    tracing::warn!("[TEST-AUTH] ENABLE_TEST_AUTH ignored outside development");
                    None
                }
                (true, true, None, _) => {
                    tracing::warn!(
                        "[TEST-AUTH] ENABLE_TEST_AUTH=true but TEST_AUTH_SECRET missing — disabled"
                    );
                    None
                }
                (true, true, Some(_), true) => {
                    tracing::error!(
                        "[TEST-AUTH] BLOCKED — CLIENT_URL contains a production domain"
                    );
                    None
                }
                _ => None,
            }
        };

        let rate = |key: &str, default: u64| -> Result<u64> {
            match map.get(key) {
                Some(v) => v
                    .parse::<u64>()
                    .with_context(|| format!("Invalid {key}: {v}")),
                None => Ok(default),
            }
        };

        Ok(Self {
            port,
            env,
            client_urls,
            replica_count,
            database_url: required(map, "DATABASE_URL")?,
            embedding_database_url: required(map, "EMBEDDING_DATABASE_URL")?,
            redis_url: required(map, "REDIS_URL")?,
            clerk_secret_key: required(map, "CLERK_SECRET_KEY")?,
            clerk_issuer: optional(map, "CLERK_ISSUER"),
            paddle,
            ai,
            resend_api_key: optional(map, "RESEND_API_KEY"),
            cloudinary,
            mem0_api_key: optional(map, "MEM0_API_KEY"),
            test_auth,
            enable_test_cron: map.get("ENABLE_TEST_CRON").map(String::as_str) == Some("true"),
            rate_limit_per_minute: rate("RATE_LIMIT_PER_MINUTE", 300)?,
            auth_rate_limit_per_15min: rate("AUTH_RATE_LIMIT_PER_15MIN", 30)?,
            ai_rate_limit_per_minute: rate("AI_RATE_LIMIT_PER_MINUTE", 20)?,
            quiz_rate_limit_per_hour: rate("QUIZ_RATE_LIMIT_PER_HOUR", 60)?,
        })
    }

    pub fn client_origin_allowed(&self, origin: Option<&str>) -> bool {
        match origin {
            None => !self.env.is_production(),
            Some(o) => self.client_urls.iter().any(|u| u == o),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> HashMap<String, String> {
        let mut m = HashMap::new();
        m.insert("DATABASE_URL".into(), "postgres://x".into());
        m.insert("EMBEDDING_DATABASE_URL".into(), "postgres://y".into());
        m.insert("REDIS_URL".into(), "redis://z".into());
        m.insert("CLERK_SECRET_KEY".into(), "sk_test_x".into());
        m.insert("PADDLE_ENVIRONMENT".into(), "sandbox".into());
        m.insert("PADDLE_API_KEY".into(), "k".into());
        m.insert("PADDLE_WEBHOOK_SECRET".into(), "s".into());
        m.insert("PRODUCT".into(), "prod_1".into());
        m.insert("ULTRAPRODUCT".into(), "prod_2".into());
        m.insert("PREMIUMMONTHLY".into(), "pri_1".into());
        m.insert("PREMIUMYEARLY".into(), "pri_2".into());
        m.insert("ULTRAMONTHLY".into(), "pri_3".into());
        m.insert("ULTRAYEARLY".into(), "pri_4".into());
        m
    }

    #[test]
    fn loads_valid_config() {
        let cfg = Config::build(&base()).expect("config");
        assert_eq!(cfg.port, 3001);
        assert!(cfg.env.is_development());
        assert_eq!(cfg.replica_count, 1);
    }

    #[test]
    fn rejects_missing_required_env() {
        let mut m = base();
        m.remove("CLERK_SECRET_KEY");
        assert!(Config::build(&m).is_err());
    }

    #[test]
    fn boot_guard_rejects_multi_replica() {
        let mut m = base();
        m.insert("REPLICA_COUNT".into(), "2".into());
        let err = Config::build(&m).unwrap_err().to_string();
        assert!(err.contains("BOOT_GUARD"));
    }

    #[test]
    fn paddle_plan_mapping() {
        let cfg = Config::build(&base()).unwrap();
        assert_eq!(
            cfg.paddle.plan_from_product("prod_1"),
            SubscriptionPlan::Premium
        );
        assert_eq!(
            cfg.paddle.plan_from_product("prod_2"),
            SubscriptionPlan::Ultra
        );
        assert_eq!(
            cfg.paddle.plan_from_product("prod_9"),
            SubscriptionPlan::FreeUser
        );
    }
}
