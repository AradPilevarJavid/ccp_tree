use anyhow::{bail, Result};
use ccp_tree::clean::{
    display_path, execute_cleanup, plan_cleanup, CleanConfig, CleanOptions, CleanPlan,
    TargetReport, TargetStatus,
};
use ccp_tree::cli::CleanCommand;
use std::io::{self, IsTerminal, Write};

pub fn run(command: CleanCommand, config: &CleanConfig) -> Result<()> {
    let options = CleanOptions {
        root: command.root,
        languages: command.languages,
        auto: command.auto,
        deps: command.deps,
        recursive: command.recursive,
    };
    let plan = plan_cleanup(&options, config)?;
    print_plan(&plan);

    for issue in &plan.errors {
        eprintln!(
            "Warning: cleanup scan issue at {}: {}",
            display_path(&issue.path),
            issue.message
        );
    }

    if plan.projects.is_empty()
        || plan
            .projects
            .iter()
            .all(|project| project.targets.is_empty())
    {
        if !plan.errors.is_empty() {
            bail!(
                "cleanup planning encountered {} issue(s); nothing was deleted",
                plan.errors.len()
            );
        }
        println!("Nothing to clean.");
        return Ok(());
    }

    if command.dry_run {
        println!("Dry run: no files were deleted.");
        if !plan.errors.is_empty() {
            bail!(
                "cleanup planning encountered {} issue(s)",
                plan.errors.len()
            );
        }
        return Ok(());
    }

    if !command.yes {
        confirm_cleanup()?;
    }

    let report = execute_cleanup(&plan);
    print_report(
        &report.targets,
        report.files,
        report.directories,
        report.bytes,
    );
    if plan.errors.is_empty() && !report.has_errors() {
        Ok(())
    } else {
        bail!(
            "cleanup completed with {} planning issue(s) and errors on {} target(s)",
            plan.errors.len(),
            report
                .targets
                .iter()
                .filter(|target| !target.errors.is_empty())
                .count()
        )
    }
}

fn confirm_cleanup() -> Result<()> {
    if !io::stdin().is_terminal() {
        bail!("refusing to delete files without --yes in a non-interactive session");
    }
    print!("Delete the planned paths? [y/N] ");
    io::stdout().flush()?;
    let mut response = String::new();
    io::stdin().read_line(&mut response)?;
    let response = response.trim().to_ascii_lowercase();
    if response == "y" || response == "yes" {
        Ok(())
    } else {
        bail!("cleanup cancelled");
    }
}

fn print_plan(plan: &CleanPlan) {
    println!("Cleanup root: {}", plan.root.display());
    for project in &plan.projects {
        if !project.ecosystems.is_empty() {
            let ecosystems = project
                .ecosystems
                .iter()
                .map(|ecosystem| format!("{} ({})", ecosystem.display, ecosystem.name))
                .collect::<Vec<_>>()
                .join(", ");
            println!(
                "Project {}: detected {}",
                display_path(&project.display_root),
                ecosystems
            );
        }
        for target in &project.targets {
            let path = join_display(&project.display_root, &target.relative);
            println!(
                "  {} [{}]: {} file(s), {} director{}, {}",
                path,
                target.ecosystem,
                target.files,
                target.directories,
                if target.directories == 1 { "y" } else { "ies" },
                format_bytes(target.bytes)
            );
        }
        for skipped in &project.skipped {
            println!(
                "  skipped {}: {}",
                join_display(&project.display_root, &skipped.relative),
                skipped.reason
            );
        }
    }
    println!(
        "Total: {} file(s), {} director{}, {}",
        plan.files,
        plan.directories,
        if plan.directories == 1 { "y" } else { "ies" },
        format_bytes(plan.bytes)
    );
}

fn print_report(targets: &[TargetReport], files: u64, directories: u64, bytes: u64) {
    for target in targets {
        let path = join_display(&target.project, &target.relative);
        let label = match target.status {
            TargetStatus::Removed => "removed",
            TargetStatus::Partial => "partially removed",
            TargetStatus::Skipped => "skipped",
            TargetStatus::Failed => "failed",
        };
        println!(
            "{} {} [{}]: {} file(s), {} director{}, {}",
            label,
            path,
            target.ecosystem,
            target.files,
            target.directories,
            if target.directories == 1 { "y" } else { "ies" },
            format_bytes(target.bytes)
        );
        for skipped in &target.skipped {
            println!(
                "  kept {}: {}",
                join_display(&target.project, &skipped.relative),
                skipped.reason
            );
        }
        for error in &target.errors {
            eprintln!("Error: {}: {}", path, error);
        }
    }
    println!(
        "Removed {} file(s), {} director{}, freed {}",
        files,
        directories,
        if directories == 1 { "y" } else { "ies" },
        format_bytes(bytes)
    );
}

fn join_display(project: &std::path::Path, relative: &std::path::Path) -> String {
    let project = display_path(project);
    let relative = display_path(relative);
    if project == "." {
        relative
    } else if relative == "." {
        project
    } else {
        format!("{project}/{relative}")
    }
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
