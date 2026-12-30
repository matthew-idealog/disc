//! Turns a browser auth token into a stored, verified Qobuz configuration.

use super::{api, discovery};
use crate::config::model::QobuzConfig;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;

/// Any long-available catalogue track; used only to test the token and signature.
const PROBE_TRACK_ID: &str = "5966783";

pub struct Login {
    pub config: QobuzConfig,
    /// True when Qobuz only offered a preview, i.e. no streaming subscription was detected.
    pub preview_only: bool,
}

/// `manual` supplies (app_id, app_secret) instead of reading them from the web player.
pub async fn login(token: &str, manual: Option<(String, String)>) -> Result<Login> {
    let token = token.trim().to_string();
    if token.is_empty() {
        bail!("No auth token supplied");
    }
    let http = reqwest::Client::builder().user_agent(api::USER_AGENT).build()?;
    let (app_id, secrets) = match manual {
        Some((app_id, secret)) => (app_id, vec![secret]),
        None => {
            let found = discovery::discover(&http).await?;
            (found.app_id, found.secret_candidates)
        }
    };

    for secret in secrets {
        let response = http
            .get(format!("{}/track/getFileUrl", api::BASE_URL))
            .header(api::APP_ID_HEADER, &app_id)
            .header(api::TOKEN_HEADER, &token)
            .query(&api::file_url_query(PROBE_TRACK_ID, 5, &secret))
            .send()
            .await
            .context("Could not reach Qobuz")?;
        match response.status().as_u16() {
            // Wrong secret: try the next candidate.
            400 => continue,
            401 => bail!("Qobuz rejected the auth token (HTTP 401). Copy a fresh one from the web player."),
            _ => {}
        }
        let body: Value = response
            .error_for_status()
            .context("Qobuz refused the test request")?
            .json()
            .await
            .context("Qobuz returned invalid JSON")?;
        return Ok(Login {
            preview_only: body.get("sample").and_then(Value::as_bool).unwrap_or(false),
            config: QobuzConfig {
                app_id,
                app_secret: secret,
                user_auth_token: token,
                quality: Default::default(),
            },
        });
    }
    Err(anyhow!("Qobuz rejected every signing secret. The web player may have changed."))
}
