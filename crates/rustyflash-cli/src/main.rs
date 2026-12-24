#![forbid(unsafe_code)]

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use rustyflash_core::{
    CancellationToken, EvaluatedDrive, FlashJobReport, FlashOptions, ProgressEvent, SafetyStatus,
    TargetStage, evaluate_drive_safety, flash_image_to_targets,
};
use rustyflash_format::{
    PersistenceStyle, UnattendConfig, generate_autounattend_xml, inspect_image,
};
use rustyflash_hal::{BlockDevice, FileBlockDevice, open_physical_device, system_enumerator};
use serde::Serialize;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Parser)]
#[command(
    name = "rustyflash",
    version,
    about = "Clean-room native OS image flasher with hardware safety guardrails"
)]
struct Cli {
    /// Emit machine-readable JSON output.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// List host block devices with hard-block / soft-warning safety classification.
    Drives {
        /// Include blocked system/internal drives in output.
        #[arg(long)]
        all: bool,
    },
    /// Inspect an OS image (raw, .gz, .xz, .zst, .bz2, .zip) for MBR/GPT/ISO-9660 metadata.
    Inspect {
        /// Path to the OS image file.
        image: PathBuf,
    },
    /// Preview a clean-room Windows 11 autounattend.xml configuration.
    UnattendPreview {
        #[arg(long, default_value_t = true)]
        bypass_requirements: bool,
        #[arg(long, default_value_t = true)]
        bypass_microsoft_account: bool,
        #[arg(long)]
        local_username: Option<String>,
        #[arg(long, default_value_t = true)]
        disable_telemetry_privacy: bool,
    },
    /// Flash an OS image to one or more virtual or physical target drives.
    Flash {
        /// Source OS image (.img, .iso, .raw, .gz, .xz, .zst, .bz2, .zip).
        #[arg(long)]
        image: PathBuf,
        /// Target device IDs (e.g. /dev/disk4) or virtual file paths when --virtual-target is set.
        #[arg(long = "target", required = true)]
        targets: Vec<String>,
        /// Treat --target arguments as file-backed virtual disks (safe for automated testing).
        #[arg(long)]
        virtual_target: bool,
        /// Size in MiB when creating new virtual targets (default 16 MiB).
        #[arg(long, default_value_t = 16)]
        virtual_size_mib: u64,
        /// Skip cold read-back SHA-256 verification (not recommended).
        #[arg(long)]
        no_verify: bool,
        /// Eject target drives after successful verification.
        #[arg(long)]
        eject: bool,
        /// Linux live persistence size in MiB (0 disables).
        #[arg(long, default_value_t = 0)]
        persistence_mib: u64,
        /// Confirm destructive physical write without interactive prompt.
        #[arg(long)]
        yes: bool,
        /// Optional path to stream newline-delimited JSON progress & report events.
        #[arg(long)]
        progress_file: Option<PathBuf>,
    },
    /// Start the built-in rmcp Model Context Protocol server over stdio.
    Mcp,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ProgressRecord<'a> {
    Progress {
        drive_id: &'a str,
        stage: TargetStage,
        bytes_written: u64,
        bytes_verified: u64,
        total_bytes: Option<u64>,
        speed_mbps: f64,
    },
    Report {
        report: &'a FlashJobReport,
    },
    Error {
        error: &'a str,
    },
}

fn write_progress_line(file: &Option<Arc<Mutex<std::fs::File>>>, record: &ProgressRecord<'_>) {
    if let Some(lock) = file
        && let Ok(mut f) = lock.lock()
        && let Ok(line) = serde_json::to_string(record)
    {
        let _ = writeln!(f, "{line}");
        let _ = f.flush();
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Drives { all } => cmd_drives(all, cli.json),
        Commands::Inspect { image } => cmd_inspect(&image, cli.json),
        Commands::UnattendPreview {
            bypass_requirements,
            bypass_microsoft_account,
            local_username,
            disable_telemetry_privacy,
        } => {
            let cfg = UnattendConfig {
                bypass_requirements,
                bypass_microsoft_account,
                local_username: local_username.or_else(|| Some("rusty".to_string())),
                disable_telemetry_privacy,
            };
            let xml = generate_autounattend_xml(&cfg);
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "config": cfg,
                        "xml": xml,
                    }))?
                );
            } else {
                print!("{xml}");
            }
            Ok(())
        }
        Commands::Flash {
            image,
            targets,
            virtual_target,
            virtual_size_mib,
            no_verify,
            eject,
            persistence_mib,
            yes,
            progress_file,
        } => cmd_flash(
            &image,
            &targets,
            virtual_target,
            virtual_size_mib,
            !no_verify,
            eject,
            persistence_mib,
            yes,
            cli.json,
            progress_file.as_deref(),
        ),
        Commands::Mcp => rustyflash_mcp::run_stdio_server().await,
    }
}

fn cmd_drives(include_all: bool, as_json: bool) -> Result<()> {
    let enumerator = system_enumerator();
    let drives = enumerator
        .enumerate()
        .context("failed to enumerate drives")?;
    let evaluated: Vec<EvaluatedDrive> = drives
        .into_iter()
        .map(|drive| {
            let safety = evaluate_drive_safety(&drive, None, None);
            EvaluatedDrive { drive, safety }
        })
        .filter(|e| include_all || e.safety.is_eligible())
        .collect();

    if as_json {
        println!("{}", serde_json::to_string_pretty(&evaluated)?);
    } else if evaluated.is_empty() {
        println!("No eligible removable drives detected. Pass --all to view locked system drives.");
    } else {
        for item in &evaluated {
            let status = match &item.safety {
                SafetyStatus::Eligible { warnings } if warnings.is_empty() => {
                    "ELIGIBLE".to_string()
                }
                SafetyStatus::Eligible { warnings } => {
                    format!("ELIGIBLE ({} warning(s))", warnings.len())
                }
                SafetyStatus::Blocked { reasons } => format!("BLOCKED ({reasons:?})"),
            };
            let gib = item.drive.size_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            println!(
                "{:<14} {:>7.2} GiB  {:<28}  {}",
                item.drive.id, gib, item.drive.display_name, status
            );
        }
    }
    Ok(())
}

fn cmd_inspect(image: &Path, as_json: bool) -> Result<()> {
    let info =
        inspect_image(image).with_context(|| format!("failed to inspect {}", image.display()))?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&info)?);
    } else {
        println!("File:        {}", info.file_name);
        println!("Compression: {}", info.compression.label());
        println!("Size:        {} bytes", info.compressed_size);
        println!("Partitions:  {:?}", info.partition_table);
        println!("Bootable:    {}", info.bootable);
        if let Some(ref lbl) = info.volume_label {
            println!("Volume ID:   {lbl}");
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_flash(
    image: &Path,
    target_specs: &[String],
    virtual_target: bool,
    virtual_size_mib: u64,
    verify_after_write: bool,
    auto_eject: bool,
    linux_persistence_mib: u64,
    yes: bool,
    as_json: bool,
    progress_file: Option<&Path>,
) -> Result<()> {
    let progress_sink: Option<Arc<Mutex<std::fs::File>>> = match progress_file {
        Some(path) => {
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .with_context(|| format!("failed to open progress file {}", path.display()))?;
            Some(Arc::new(Mutex::new(file)))
        }
        None => None,
    };

    let mut devices: Vec<Arc<dyn BlockDevice>> = Vec::with_capacity(target_specs.len());

    if virtual_target {
        let size_bytes = virtual_size_mib.saturating_mul(1024 * 1024);
        for (idx, spec) in target_specs.iter().enumerate() {
            let path = PathBuf::from(spec);
            let dev = if path.exists() {
                FileBlockDevice::open_existing(&path, format!("Virtual Disk #{}", idx + 1))?
            } else {
                FileBlockDevice::create(&path, format!("Virtual Disk #{}", idx + 1), size_bytes)?
            };
            devices.push(Arc::new(dev));
        }
    } else {
        if !yes {
            let msg = "Refusing destructive physical write without --yes. Use --virtual-target for safe file-backed tests.";
            write_progress_line(&progress_sink, &ProgressRecord::Error { error: msg });
            bail!("{msg}");
        }
        let enumerated = system_enumerator().enumerate()?;
        for spec in target_specs {
            let found = enumerated
                .iter()
                .find(|d| d.id == *spec || d.raw_path == *spec)
                .cloned()
                .with_context(|| format!("physical drive not found: {spec}"))?;
            let safety = evaluate_drive_safety(&found, None, Some(image));
            if let SafetyStatus::Blocked { reasons } = safety {
                let msg = format!(
                    "drive {} is hard-blocked by safety policy: {reasons:?}",
                    found.id
                );
                write_progress_line(&progress_sink, &ProgressRecord::Error { error: &msg });
                bail!("{msg}");
            }
            let dev = open_physical_device(found)?;
            devices.push(Arc::from(dev));
        }
    }

    let options = FlashOptions {
        verify_after_write,
        auto_eject,
        linux_persistence_mib,
        persistence_style: PersistenceStyle::DebianPersistence,
        ..Default::default()
    };

    let cb_sink = progress_sink.clone();
    let report = match flash_image_to_targets(
        image,
        devices,
        options,
        CancellationToken::new(),
        move |ev: ProgressEvent| {
            write_progress_line(
                &cb_sink,
                &ProgressRecord::Progress {
                    drive_id: &ev.drive_id,
                    stage: ev.stage,
                    bytes_written: ev.bytes_written,
                    bytes_verified: ev.bytes_verified,
                    total_bytes: ev.total_bytes,
                    speed_mbps: ev.bytes_per_sec / (1024.0 * 1024.0),
                },
            );
        },
    ) {
        Ok(report) => report,
        Err(err) => {
            let msg = err.to_string();
            write_progress_line(&progress_sink, &ProgressRecord::Error { error: &msg });
            return Err(err.into());
        }
    };

    write_progress_line(&progress_sink, &ProgressRecord::Report { report: &report });

    if as_json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "Flashed {} bytes (sha256: {}) in {} ms — {}/{} target(s) succeeded",
            report.uncompressed_bytes,
            report.source_sha256,
            report.elapsed_ms,
            report.succeeded_count(),
            report.targets.len()
        );
        for t in &report.targets {
            println!(
                "  - {:<24} {:?}  written={}  verified={}{}",
                t.display_name,
                t.stage,
                t.bytes_written,
                t.bytes_verified,
                t.error
                    .as_deref()
                    .map(|e| format!("  error={e}"))
                    .unwrap_or_default()
            );
        }
    }

    if !report.all_succeeded() {
        let details: Vec<String> = report
            .targets
            .iter()
            .filter(|t| t.stage != TargetStage::Completed)
            .map(|t| {
                let reason = t.error.as_deref().unwrap_or("unknown target failure");
                format!("{}: {reason}", t.drive_id)
            })
            .collect();
        let detail_msg = if details.is_empty() {
            "flash job did not complete".to_string()
        } else {
            details.join("; ")
        };
        bail!("{detail_msg}");
    }
    Ok(())
}
