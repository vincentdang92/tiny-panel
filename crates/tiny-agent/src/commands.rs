//! CLI commands that run locally (no HTTP): `tiny status`, `tiny logs`.

use std::time::Duration;

use anyhow::Result;
use sysinfo::System;
use tiny_core::format::{human_bytes, human_duration_vi, percent};

use crate::docker::{ContainerView, DockerService};
use crate::metrics::{Sampler, Snapshot};

pub async fn status() -> Result<()> {
    let mut sampler = Sampler::new();
    // CPU usage needs two samples some time apart.
    tokio::time::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(300))).await;
    let snap = sampler.sample();
    print_host(&snap);

    let docker = DockerService::connect();
    match docker.list(true).await {
        Ok(list) => print_containers(&list),
        Err(e) => println!("\n⚠  {e}"),
    }
    Ok(())
}

fn print_host(s: &Snapshot) {
    println!(
        "TinyPanel {} — {} ({}), uptime {}",
        tiny_core::VERSION,
        System::host_name().unwrap_or_else(|| "?".into()),
        System::long_os_version().unwrap_or_else(|| "?".into()),
        human_duration_vi(s.uptime_secs),
    );
    println!();
    println!(
        "CPU   {:>5.1}%  ({} nhân, load {:.2} {:.2} {:.2})",
        s.cpu_percent, s.cpu_count, s.load_avg[0], s.load_avg[1], s.load_avg[2]
    );
    println!(
        "RAM   {} / {} ({:.0}%)",
        human_bytes(s.mem_used),
        human_bytes(s.mem_total),
        s.mem_percent()
    );
    if s.swap_total > 0 {
        println!(
            "Swap  {} / {} ({:.0}%)",
            human_bytes(s.swap_used),
            human_bytes(s.swap_total),
            percent(s.swap_used, s.swap_total)
        );
    } else {
        println!("Swap  không có");
    }
    for d in &s.disks {
        println!(
            "Disk  {:<10} {} / {} ({:.0}%)",
            d.mount,
            human_bytes(d.total.saturating_sub(d.available)),
            human_bytes(d.total),
            d.used_percent
        );
    }
}

fn print_containers(list: &[ContainerView]) {
    let running = list.iter().filter(|c| c.is_running()).count();
    println!("\nContainer ({running} đang chạy / {})", list.len());
    if list.is_empty() {
        return;
    }
    let w_name = list
        .iter()
        .map(|c| c.name.chars().count())
        .max()
        .unwrap_or(4)
        .max(4);
    let w_state = list
        .iter()
        .map(|c| c.state.len())
        .max()
        .unwrap_or(10)
        .max(10);
    println!(
        "{:<w_name$}  {:<w_state$}  {:>10}  IMAGE",
        "TÊN", "TRẠNG THÁI", "RAM"
    );
    for c in list {
        let mem = c.mem_usage.map(human_bytes).unwrap_or_else(|| "-".into());
        println!(
            "{:<w_name$}  {:<w_state$}  {:>10}  {}",
            c.name, c.state, mem, c.image
        );
    }
}

pub async fn logs(container: &str, tail: usize, follow: bool) -> Result<()> {
    let docker = DockerService::connect();
    let mut rx = docker.spawn_logs(container, tail, follow)?;
    while let Some(item) = rx.recv().await {
        let line = item?;
        if line.stream == "stderr" {
            eprintln!("{}", line.text);
        } else {
            println!("{}", line.text);
        }
    }
    Ok(())
}
