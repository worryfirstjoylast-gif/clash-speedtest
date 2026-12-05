//! Measures upload and download throughput through a selected proxy node.

use anyhow::{Context as _, Result, ensure};
use clash_verge_logging::{Type, logging};
use serde::{Deserialize, Serialize};
use std::{env, time::Duration};
use tokio::{sync::Mutex, time::Instant};

use crate::{
    config::{Config, MixedPort},
    core::handle::Handle,
};
use tauri_plugin_mihomo::models::ProxyType;

static SPEED_TEST_LOCK: Mutex<()> = Mutex::const_new(());
const DOWNLOAD_URL: &str = "https://speed.cloudflare.com/__down";
const UPLOAD_URL: &str = "https://speed.cloudflare.com/__up";
const SAMPLE_BYTES: u64 = 10 * 1024 * 1024;
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NodeSpeedResult {
    pub node_name: String,
    pub group_name: Option<String>,
    pub download_bps: f64,
    pub upload_bps: f64,
    pub download_display: String,
    pub upload_display: String,
}

/// Temporarily selects a node in the supplied Selector group, measures traffic
/// through the live mixed port, then restores the previous selection.
pub async fn test_node_speed(group_name: String, proxy_name: String) -> Result<NodeSpeedResult> {
    let _guard = SPEED_TEST_LOCK.lock().await;
    ensure!(!group_name.trim().is_empty(), "Proxy group name is empty");
    ensure!(!proxy_name.trim().is_empty(), "Proxy node name is empty");

    let mihomo = Handle::mihomo();
    let proxies = mihomo
        .get_proxies()
        .await
        .context("Failed to read Mihomo proxies")?;
    let group = proxies
        .proxies
        .get(&group_name)
        .with_context(|| format!("Proxy group not found: {group_name}"))?;

    ensure!(
        group.proxy_type == ProxyType::Selector,
        "Bandwidth testing requires a Selector group: {group_name}"
    );
    let members = group
        .all
        .as_ref()
        .context("The selector group has no member list")?;
    let matching_members = members
        .iter()
        .filter(|name| name.as_str() == proxy_name.as_str())
        .count();
    ensure!(
        matching_members == 1,
        "Expected one occurrence of {proxy_name} in {group_name}, found {matching_members}"
    );
    let previous = group
        .now
        .clone()
        .filter(|name| !name.is_empty())
        .context("The selector group has no current node to restore")?;

    let verge = Config::verge().await.latest_arc();
    let host = env::var("CLASH_VERGE_REV_IP")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| verge.proxy_host.as_ref().map(|host| host.to_string()))
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let port = MixedPort::effective().await;
    let transfer = build_transfer_client(&host, port)?;

    let switched = previous != proxy_name;
    if switched
        && let Err(error) = mihomo.select_node_for_group(&group_name, &proxy_name).await
    {
        if let Err(restore_error) = mihomo.select_node_for_group(&group_name, &previous).await {
            return Err(anyhow::anyhow!(
                "Failed to select {proxy_name} for {group_name}: {error}; restoring {previous} also failed: {restore_error}"
            ));
        }
        return Err(error).context("Failed to select the node for bandwidth testing");
    }

    let download = measure_download(&transfer).await;
    let upload = measure_upload(&transfer).await;

    if switched {
        match mihomo.get_proxy_by_name(&group_name).await {
            Ok(current) if current.now.as_deref() == Some(proxy_name.as_str()) => {
                mihomo
                    .select_node_for_group(&group_name, &previous)
                    .await
                    .with_context(|| {
                        format!("Failed to restore {group_name} to {previous} after bandwidth testing")
                    })?;
            }
            Ok(current) => {
                anyhow::bail!(
                    "The selection in {group_name} changed during bandwidth testing; preserving the current node {:?}",
                    current.now
                );
            }
            Err(error) => {
                if let Err(restore_error) =
                    mihomo.select_node_for_group(&group_name, &previous).await
                {
                    return Err(anyhow::anyhow!(
                        "Failed to verify the current selection: {error}; restoring {previous} also failed: {restore_error}"
                    ));
                }
                return Err(error).context("Failed to verify the current selection; the previous node was restored");
            }
        }
    }

    let download_bps = download.unwrap_or_else(|error| {
        logging!(
            error,
            Type::Core,
            "Download bandwidth test failed for {proxy_name}: {error:#}"
        );
        0.0
    });
    let upload_bps = upload.unwrap_or_else(|error| {
        logging!(
            error,
            Type::Core,
            "Upload bandwidth test failed for {proxy_name}: {error:#}"
        );
        0.0
    });

    Ok(NodeSpeedResult {
        node_name: proxy_name,
        group_name: Some(group_name),
        download_bps,
        upload_bps,
        download_display: display_speed(download_bps),
        upload_display: display_speed(upload_bps),
    })
}

fn build_transfer_client(host: &str, port: u16) -> Result<reqwest::Client> {
    ensure!(port != 0, "Mihomo mixed port is unavailable");
    let proxy = reqwest::Proxy::all(format!("http://{host}:{port}"))
        .context("Invalid Mihomo mixed-port proxy address")?;

    reqwest::Client::builder()
        .no_proxy()
        .proxy(proxy)
        .timeout(TRANSFER_TIMEOUT)
        .build()
        .context("Failed to build the mixed-port transfer client")
}

async fn measure_download(client: &reqwest::Client) -> Result<f64> {
    let start = Instant::now();
    let response = client
        .get(DOWNLOAD_URL)
        .query(&[("bytes", SAMPLE_BYTES)])
        .send()
        .await
        .context("Download request failed")?;
    ensure!(
        response.status().is_success(),
        "Download endpoint returned {}",
        response.status()
    );

    let bytes = response
        .bytes()
        .await
        .context("Failed to read download payload")?;
    let elapsed = start.elapsed().as_secs_f64();
    ensure!(!bytes.is_empty() && elapsed > 0.0, "Download measurement was empty");
    Ok(bytes.len() as f64 / elapsed)
}

async fn measure_upload(client: &reqwest::Client) -> Result<f64> {
    let payload = vec![0x5Au8; SAMPLE_BYTES as usize];
    let start = Instant::now();
    let response = client
        .post(UPLOAD_URL)
        .body(payload)
        .send()
        .await
        .context("Upload request failed")?;
    ensure!(
        response.status().is_success(),
        "Upload endpoint returned {}",
        response.status()
    );

    let elapsed = start.elapsed().as_secs_f64();
    ensure!(elapsed > 0.0, "Upload measurement duration was invalid");
    Ok(SAMPLE_BYTES as f64 / elapsed)
}

fn display_speed(bytes_per_second: f64) -> String {
    if !bytes_per_second.is_finite() || bytes_per_second <= 0.0 {
        return "—".to_string();
    }

    const UNITS: [&str; 5] = ["B/s", "K/s", "M/s", "G/s", "T/s"];
    let mut value = bytes_per_second;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }

    if unit == 0 {
        format!("{value:.0}{}", UNITS[unit])
    } else if value < 9.95 {
        format!("{value:.1}{}", UNITS[unit])
    } else {
        format!("{value:.0}{}", UNITS[unit])
    }
}
