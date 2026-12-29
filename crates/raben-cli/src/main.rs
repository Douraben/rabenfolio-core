//! RabenFolio single-binary headless CLI (`raben`) — Phase 1 command surface.

mod commands;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "raben",
    version,
    about = "RabenFolio headless office engine CLI"
)]
struct Cli {
    /// Export machine-introspection JSON schema (same ToolRegistry SSOT as raben-mcp).
    #[arg(long, num_args = 0..=1, default_missing_value = "")]
    schema: Option<String>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Notify a running desktop workbench to open or focus a workspace/file.
    Open {
        #[arg(default_value = ".")]
        target: PathBuf,
    },
    /// Initialize .raben/ workspace metadata (and optional .mcp.json agent skill).
    Init {
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
        #[arg(long)]
        agent_skill: bool,
    },
    /// Manage machine-local trusted_workspaces.json (0600 permissions).
    Trust {
        #[command(subcommand)]
        action: TrustAction,
    },
    /// Markdown outline, bounded section read, and section patch.
    Md {
        #[arg(long, global = true, default_value = ".")]
        workspace: PathBuf,
        #[command(subcommand)]
        action: MdAction,
    },
    /// CSV schema profiling and sandboxed read-only SQL queries.
    Csv {
        #[arg(long, global = true, default_value = ".")]
        workspace: PathBuf,
        #[command(subcommand)]
        action: CsvAction,
    },
    /// Convert .xlsx <-> .csv (with formula extraction) or .docx <-> .md (with Tibetan complex-script support).
    Convert {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        workspace: Option<PathBuf>,
        #[arg(long)]
        sheet: Option<String>,
        #[arg(long)]
        bom: bool,
    },
    /// Verify data-raben-cite lineage hashes, broken links, and formula cycles across workspace.
    Check {
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
        #[arg(long)]
        strict: bool,
        #[arg(long)]
        json: bool,
    },
    /// Inspect semantic HTML DOM tree and data-raben-block IDs.
    Html {
        #[arg(long, global = true, default_value = ".")]
        workspace: PathBuf,
        #[command(subcommand)]
        action: HtmlAction,
    },
    /// Build offline single-file HTML from Markdown.
    Deck {
        #[arg(long, global = true, default_value = ".")]
        workspace: PathBuf,
        #[command(subcommand)]
        action: DeckAction,
    },
    /// List, inspect (security diff view), accept, reject, rebase, or split ChangeSets.
    Changeset {
        #[arg(long, global = true, default_value = ".")]
        workspace: PathBuf,
        #[command(subcommand)]
        action: ChangesetAction,
    },
    /// List or atomically restore local content-addressed snapshots.
    Snapshot {
        #[arg(long, global = true, default_value = ".")]
        workspace: PathBuf,
        #[command(subcommand)]
        action: SnapshotAction,
    },
    /// Export portable sidecar or check/relink orphaned metadata.
    Meta {
        #[arg(long, global = true, default_value = ".")]
        workspace: PathBuf,
        #[command(subcommand)]
        action: MetaAction,
    },
    /// Start MCP server over stdio or loopback HTTP.
    Mcp {
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
        #[arg(long, default_value = "review")]
        write_mode: String,
        #[arg(long)]
        http: Option<String>,
    },
    /// Inspect environment and optionally export a redacted local diagnostic bundle.
    Doctor {
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
        #[arg(long)]
        bundle: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum TrustAction {
    Add {
        dir: PathBuf,
        #[arg(long = "allow-mount")]
        allow_mount: Vec<String>,
    },
    List,
    Remove {
        dir: PathBuf,
    },
}

#[derive(Subcommand)]
enum MdAction {
    Outline {
        path: String,
    },
    Read {
        path: String,
        #[arg(long)]
        section: String,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long, default_value_t = 32768)]
        max_bytes: usize,
    },
    Patch {
        path: String,
        #[arg(long)]
        section: String,
        #[arg(long)]
        mode: String,
        #[arg(long)]
        content: Option<String>,
        #[arg(long)]
        expected_section_sha: Option<String>,
    },
}

#[derive(Subcommand)]
enum CsvAction {
    Profile {
        path: String,
        #[arg(long, default_value_t = 5)]
        sample_rows: usize,
    },
    /// Run a sandboxed read-only SQL query against a CSV file (default table alias: `self`).
    Query {
        path: String,
        /// Read-only SQL SELECT statement using table alias `self` (e.g. `SELECT * FROM self LIMIT 10`).
        #[arg(long)]
        sql: String,
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },
    /// Recalculate formulas and cascade updates downstream via formula-deps.json.
    Recalc {
        path: String,
        #[arg(long)]
        volatile: bool,
    },
}

#[derive(Subcommand)]
enum HtmlAction {
    Tree {
        path: String,
        #[arg(long)]
        selector: Option<String>,
        #[arg(long, default_value_t = 4)]
        max_depth: usize,
    },
}

#[derive(Subcommand)]
enum DeckAction {
    Build {
        input: String,
        output: String,
        #[arg(long, default_value = "lapis-sand")]
        theme: String,
        #[arg(long, default_value = "html")]
        format: String,
        #[arg(long = "param")]
        params: Vec<String>,
        #[arg(long)]
        reproducible: bool,
        #[arg(long)]
        strict: bool,
        #[arg(long)]
        slides: bool,
    },
    ExportPdf {
        input: String,
        output: String,
        #[arg(long = "param")]
        params: Vec<String>,
        #[arg(long)]
        reproducible: bool,
        #[arg(long)]
        strict: bool,
        #[arg(long)]
        allow_scripts: bool,
        #[arg(long)]
        browser_path: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum ChangesetAction {
    List,
    Show {
        id: String,
    },
    Accept {
        id: String,
    },
    Reject {
        id: String,
    },
    Rebase {
        id: String,
    },
    Split {
        id: String,
        #[arg(long = "exclude")]
        exclude: Vec<String>,
        #[arg(long)]
        strict: bool,
    },
}

#[derive(Subcommand)]
enum SnapshotAction {
    List {
        path: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    Restore {
        snapshot_id: String,
        #[arg(long)]
        cascade_recalc: bool,
    },
}

#[derive(Subcommand)]
enum MetaAction {
    Export {
        #[arg(long)]
        portable: String,
    },
    Relink {
        #[arg(long)]
        dry_run: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Some(filter_raw) = cli.schema {
        let filter = if filter_raw.is_empty() {
            None
        } else {
            Some(filter_raw.as_str())
        };
        commands::run_schema(filter);
        return ExitCode::SUCCESS;
    }

    let result = match cli.command {
        None => {
            commands::run_schema(None);
            Ok(())
        }
        Some(Commands::Open { target }) => commands::run_open(&target),
        Some(Commands::Init {
            workspace,
            agent_skill,
        }) => commands::run_init(&workspace, agent_skill),
        Some(Commands::Trust { action }) => match action {
            TrustAction::Add { dir, allow_mount } => commands::run_trust_add(&dir, &allow_mount),
            TrustAction::List => commands::run_trust_list(),
            TrustAction::Remove { dir } => commands::run_trust_remove(&dir),
        },
        Some(Commands::Md { workspace, action }) => match action {
            MdAction::Outline { path } => commands::run_md_outline(&workspace, &path),
            MdAction::Read {
                path,
                section,
                offset,
                max_bytes,
            } => commands::run_md_read(&workspace, &path, &section, offset, max_bytes),
            MdAction::Patch {
                path,
                section,
                mode,
                content,
                expected_section_sha,
            } => commands::run_md_patch(
                &workspace,
                &path,
                &section,
                &mode,
                content,
                expected_section_sha,
            ),
        },
        Some(Commands::Csv { workspace, action }) => match action {
            CsvAction::Profile { path, sample_rows } => {
                commands::run_csv_profile(&workspace, &path, sample_rows)
            }
            CsvAction::Query { path, sql, limit } => {
                commands::run_csv_query(&workspace, &path, &sql, limit)
            }
            CsvAction::Recalc { path, volatile } => {
                commands::run_csv_recalc(&workspace, &path, volatile)
            }
        },
        Some(Commands::Convert {
            input,
            output,
            workspace,
            sheet,
            bom,
        }) => commands::run_convert(&input, &output, workspace.as_deref(), sheet.as_deref(), bom),
        Some(Commands::Check {
            workspace,
            strict,
            json,
        }) => commands::run_check(&workspace, strict, json),
        Some(Commands::Html { workspace, action }) => match action {
            HtmlAction::Tree {
                path,
                selector,
                max_depth,
            } => commands::run_html_tree(&workspace, &path, selector.as_deref(), max_depth),
        },
        Some(Commands::Deck { workspace, action }) => match action {
            DeckAction::Build {
                input,
                output,
                theme,
                format,
                params,
                reproducible,
                strict,
                slides,
            } => commands::run_deck_build(
                &workspace,
                &input,
                &output,
                &theme,
                &format,
                &params,
                reproducible,
                strict,
                slides,
            ),
            DeckAction::ExportPdf {
                input,
                output,
                params,
                reproducible,
                strict,
                allow_scripts,
                browser_path,
            } => commands::run_deck_export_pdf(
                &workspace,
                &input,
                &output,
                &params,
                reproducible,
                strict,
                allow_scripts,
                browser_path.as_deref(),
            ),
        },
        Some(Commands::Changeset { workspace, action }) => match action {
            ChangesetAction::List => commands::run_changeset_list(&workspace),
            ChangesetAction::Show { id } => commands::run_changeset_show(&workspace, &id),
            ChangesetAction::Accept { id } => commands::run_changeset_accept(&workspace, &id),
            ChangesetAction::Reject { id } => commands::run_changeset_reject(&workspace, &id),
            ChangesetAction::Rebase { id } => commands::run_changeset_rebase(&workspace, &id),
            ChangesetAction::Split {
                id,
                exclude,
                strict,
            } => commands::run_changeset_split(&workspace, &id, &exclude, strict),
        },
        Some(Commands::Snapshot { workspace, action }) => match action {
            SnapshotAction::List { path, limit } => {
                commands::run_snapshot_list(&workspace, path.as_deref(), limit)
            }
            SnapshotAction::Restore {
                snapshot_id,
                cascade_recalc,
            } => commands::run_snapshot_restore(&workspace, &snapshot_id, cascade_recalc),
        },
        Some(Commands::Meta { workspace, action }) => match action {
            MetaAction::Export { portable } => commands::run_meta_export(&workspace, &portable),
            MetaAction::Relink { dry_run } => commands::run_meta_relink(&workspace, dry_run),
        },
        Some(Commands::Mcp {
            workspace,
            write_mode,
            http,
        }) => commands::run_mcp(&workspace, &write_mode, http.as_deref()),
        Some(Commands::Doctor { workspace, bundle }) => {
            commands::run_doctor(&workspace, bundle.as_deref())
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!(
                "{}",
                serde_json::to_string_pretty(&err.to_envelope())
                    .unwrap_or_else(|_| err.to_string())
            );
            ExitCode::FAILURE
        }
    }
}
