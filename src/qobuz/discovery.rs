//! Reads the app id and candidate signing secrets from the Qobuz web player bundle.

use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD_NO_PAD, Engine};
use regex::Regex;

const WEB_PLAYER: &str = "https://play.qobuz.com";

pub struct AppCredentials {
    pub app_id: String,
    pub secret_candidates: Vec<String>,
}

pub async fn discover(http: &reqwest::Client) -> Result<AppCredentials> {
    let page = fetch(http, &format!("{}/login", WEB_PLAYER)).await?;
    let path = Regex::new(r#"<script src="(/resources/[^"]+/bundle\.js)""#)?
        .captures(&page)
        .context("Could not find the web player bundle on the Qobuz login page")?[1]
        .to_string();
    parse_bundle(&fetch(http, &format!("{}{}", WEB_PLAYER, path)).await?)
}

async fn fetch(http: &reqwest::Client, url: &str) -> Result<String> {
    http.get(url)
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .with_context(|| format!("Could not fetch {}", url))?
        .text()
        .await
        .with_context(|| format!("Could not read {}", url))
}

fn parse_bundle(bundle: &str) -> Result<AppCredentials> {
    let app_id = Regex::new(r#"production:\{api:\{appId:"(\d{9})""#)?
        .captures(bundle)
        .context("Could not find the app id in the web player bundle")?[1]
        .to_string();

    let seeds = Regex::new(r#"[a-z]\.initialSeed\("([\w=]+)",window\.utimezone\.([a-z]+)\)"#)?;
    let mut secret_candidates = Vec::new();
    for seed in seeds.captures_iter(bundle) {
        let mut zone = seed[2].to_string();
        zone[..1].make_ascii_uppercase();
        let extras = Regex::new(&format!(
            r#"name:"\w+/{}",info:"([\w=]+)",extras:"([\w=]+)""#,
            zone
        ))?;
        if let Some(found) = extras.captures(bundle) {
            let joined = format!("{}{}{}", &seed[1], &found[1], &found[2]);
            if let Some(secret) = decode_secret(&joined) {
                secret_candidates.push(secret);
            }
        }
    }
    anyhow::ensure!(
        !secret_candidates.is_empty(),
        "Could not derive a signing secret from the web player bundle; its layout may have changed"
    );
    Ok(AppCredentials { app_id, secret_candidates })
}

/// The bundle stores each secret as base64 with 44 characters of padding appended.
fn decode_secret(joined: &str) -> Option<String> {
    let trimmed = joined.get(..joined.len().checked_sub(44)?)?.trim_end_matches('=');
    String::from_utf8(STANDARD_NO_PAD.decode(trimmed).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::parse_bundle;
    use base64::{engine::general_purpose::STANDARD, Engine};

    #[test]
    fn parses_app_id_and_secret_from_bundle() {
        let joined = format!("{}{}", STANDARD.encode("not-a-real-secret"), "x".repeat(44));
        let (seed, rest) = joined.split_at(8);
        let (info, extras) = rest.split_at(8);
        let bundle = format!(
            r#"production:{{api:{{appId:"123456789",appSecret:"x"}}}};a.initialSeed("{}",window.utimezone.berlin);name:"Europe/Berlin",info:"{}",extras:"{}""#,
            seed, info, extras
        );
        let found = parse_bundle(&bundle).unwrap();
        assert_eq!(found.app_id, "123456789");
        assert_eq!(found.secret_candidates, vec!["not-a-real-secret".to_string()]);
    }
}
