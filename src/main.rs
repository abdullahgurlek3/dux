mod cli;
mod error;
mod model;
mod output;
mod scanner;
mod tui;

use std::io::{self, IsTerminal};
use std::path::PathBuf;

use clap::Parser;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use cli::Cli;
use error::Result;
use model::parse_size;
use output::json::{import_snapshot, write_json, write_ndjson};
use output::table::{TableOptions, write_table};
use scanner::{ScanConfig, ScanEvent, scan_async};

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        eprintln!("dux: {err}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    let min_size = match &cli.min_size {
        Some(s) => parse_size(s)?,
        None => 0,
    };

    let paths = if cli.paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        cli.paths.clone()
    };

    let is_tty = io::stdout().is_terminal();
    let use_tui = !cli.cli && !cli.json && !cli.ndjson && is_tty;

    if let Some(ref import_path) = cli.import {
        let tree = import_snapshot(import_path)?;
        if use_tui {
            return tui::run_tui(
                paths,
                None,
                Some(tree),
                cli.sort,
                cli.reverse,
                cli.apparent_size,
                cli.si,
                min_size,
            )
            .await;
        }
        return emit_output(&cli, &tree, min_size);
    }

    let scan_config = ScanConfig::from_cli(&cli)?;

    if use_tui {
        return tui::run_tui(
            paths,
            Some(scan_config),
            None,
            cli.sort,
            cli.reverse,
            cli.apparent_size,
            cli.si,
            min_size,
        )
        .await;
    }

    let (tx, mut rx) = mpsc::channel(64);
    let cancel = CancellationToken::new();
    let scan_handle = tokio::spawn(scan_async(paths, scan_config, tx, cancel));

    let mut tree = None;
    while let Some(ev) = rx.recv().await {
        if let ScanEvent::Finished(t) = ev {
            tree = Some(t);
            break;
        }
    }
    scan_handle.await.ok().transpose()?;

    if let Some(tree) = tree {
        emit_output(&cli, &tree, min_size)?;
    }
    Ok(())
}

fn emit_output(cli: &Cli, tree: &model::Tree, min_size: u64) -> Result<()> {
    let stdout = io::stdout();
    let handle = stdout.lock();
    if cli.json {
        write_json(tree, cli.max_depth, min_size, cli.apparent_size, handle)?;
    } else if cli.ndjson {
        write_ndjson(tree, cli.max_depth, min_size, cli.apparent_size, handle)?;
    } else {
        let opts = TableOptions {
            apparent_size: cli.apparent_size,
            max_depth: cli.max_depth.unwrap_or(2),
            limit: cli.limit,
            min_size,
            sort: cli.sort,
            reverse: cli.reverse,
            si: cli.si,
            quiet: cli.quiet,
        };
        write_table(tree, &opts, handle)?;
    }
    Ok(())
}
