//! CLI output helpers (colors, tables, JSON pretty-print).

use colored::Colorize;
use serde_json::Value;

pub fn success(msg: &str) {
    println!("{} {}", "✓".green().bold(), msg);
}

pub fn error(msg: &str) {
    eprintln!("{} {}", "✗".red().bold(), msg);
}

pub fn info(msg: &str) {
    println!("{} {}", "▸".cyan(), msg);
}

pub fn print_json(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

/// Renders a list of key/value rows as aligned columns.
pub fn print_table(rows: &[Vec<String>], headers: &[&str]) {
    let widths: Vec<usize> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| {
            rows.iter()
                .map(|r| r.get(i).map(|c| c.chars().count()).unwrap_or(0))
                .max()
                .unwrap_or(0)
                .max(h.chars().count())
        })
        .collect();

    let header_line: String = headers
        .iter()
        .enumerate()
        .map(|(i, h)| format!("{:<width$}", h, width = widths[i]))
        .collect::<Vec<_>>()
        .join("  ");
    println!("{}", header_line.cyan().bold());

    for row in rows {
        let line: String = headers
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let cell = row.get(i).cloned().unwrap_or_default();
                format!("{:<width$}", cell, width = widths[i])
            })
            .collect::<Vec<_>>()
            .join("  ");
        println!("{line}");
    }
}

/// Truncates a string for table cells.
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

/// Alias used by raw HTTP helpers.
pub fn truncate_str(s: &str, max: usize) -> String {
    truncate(s, max)
}
