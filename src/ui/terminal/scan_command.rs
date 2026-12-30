//! `scan` / `scan status`: ask a Subsonic server to rescan its library, or report scan progress.

use super::AppState;
use crate::subsonic::client::{ScanStatus, SubsonicClient};
use anyhow::Result;

/// Handles `scan` and `scan status`. Returns `Ok(false)` if `command` is not a scan command.
pub(super) async fn handle_scan_command(app: &mut AppState, explicit_server: Option<&str>, command: &str) -> Result<bool> {
    let command = command.trim();
    let start = if command.eq_ignore_ascii_case("scan") {
        true
    } else if command.eq_ignore_ascii_case("scan status") {
        false
    } else {
        return Ok(false);
    };

    let server = match explicit_server {
        Some(alias) => app.config.find_server(alias).cloned().ok_or_else(|| anyhow::anyhow!("No such server: {}", alias))?,
        None => app.config.primary_server().cloned().ok_or_else(|| anyhow::anyhow!("No primary server configured"))?,
    };
    let label = format!("{} [{}]", server.name, server.alias);
    let client = SubsonicClient::new(server);

    let status = if start { client.start_scan().await? } else { client.scan_status().await? };
    let prefix = if start { format!("Scan requested on {}", label) } else { format!("Scan status for {}", label) };
    app.push_message(format!("{}: {}", prefix, describe(&status)));
    Ok(true)
}

fn describe(status: &ScanStatus) -> String {
    let count = status.count.map(|n| format!(", {} items counted", n)).unwrap_or_default();
    if status.scanning {
        format!("scanning{}. Run 'scan status' to check progress.", count)
    } else {
        format!("idle{}.", count)
    }
}
