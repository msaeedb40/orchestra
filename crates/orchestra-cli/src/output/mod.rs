//! Terminal formatting helpers for CLI output.

use crate::cli::OutputFormat;
use serde::Serialize;

/// Prints a fixed-width table header and separator rule.
pub fn print_table_header(columns: &[(&str, usize)]) {
    let mut header = String::new();
    let mut total_width = 0;
    for (name, width) in columns {
        header.push_str(&format!("{name:<width$} "));
        total_width += width + 1;
    }
    println!("{header}");
    println!("{:-<width$}", "", width = total_width.saturating_sub(1));
}

/// Emits a serializable value according to the selected `OutputFormat`.
pub fn emit<T: Serialize>(value: &T, format: OutputFormat) -> Result<(), serde_json::Error> {
    match format {
        OutputFormat::Json | OutputFormat::Yaml => {
            println!("{}", serde_json::to_string_pretty(value)?);
        }
        OutputFormat::Table => {
            println!("{}", serde_json::to_string_pretty(value)?);
        }
    }
    Ok(())
}
