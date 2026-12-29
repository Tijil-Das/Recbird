use chrono::{DateTime, Local};
use std::path::{Path, PathBuf};

/// Context used to expand filename templates.
#[derive(Debug, Clone)]
pub struct NamingContext {
    pub app: String,
    pub title: String,
    pub part: u32,
    pub timestamp: DateTime<Local>,
}

impl Default for NamingContext {
    fn default() -> Self {
        Self {
            app: "Desktop".to_string(),
            title: "Recording".to_string(),
            part: 1,
            timestamp: Local::now(),
        }
    }
}

/// Sanitizes a single filename component for Windows NTFS/Win32 rules.
pub fn sanitize_filename_component(input: &str) -> String {
    let invalid_chars = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_control() || invalid_chars.contains(&ch) {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches(|c: char| c == ' ' || c == '.');
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut result = if collapsed.is_empty() {
        "Recording".to_string()
    } else {
        collapsed
    };

    // Guard reserved Windows device names (CON, PRN, AUX, NUL, COM1..9, LPT1..9)
    let upper = result.to_ascii_uppercase();
    let is_reserved = matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    );
    if is_reserved {
        result.push('_');
    }

    // Keep individual components reasonably bounded for MAX_PATH safety
    if result.chars().count() > 80 {
        result = result.chars().take(80).collect();
    }
    result
}

/// Expands a filename template (`{app}`, `{title}`, `{date}`, `{time}`, `{part}`) and sanitizes it.
pub fn expand_template(template: &str, ctx: &NamingContext) -> String {
    let app = sanitize_filename_component(&ctx.app);
    let title = sanitize_filename_component(&ctx.title);
    let date = ctx.timestamp.format("%Y-%m-%d").to_string();
    let time = ctx.timestamp.format("%H-%M-%S").to_string();
    let part = format!("part{:03}", ctx.part.max(1));

    let expanded = template
        .replace("{app}", &app)
        .replace("{title}", &title)
        .replace("{date}", &date)
        .replace("{time}", &time)
        .replace("{part}", &part);

    sanitize_filename_component(&expanded)
}

/// Resolves a unique, non-overwriting output file path inside `output_dir`.
pub fn resolve_unique_output_path(
    output_dir: &Path,
    template: &str,
    extension: &str,
    ctx: &NamingContext,
) -> PathBuf {
    let stem = expand_template(template, ctx);
    let ext = extension.trim_start_matches('.');
    let first = output_dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }

    for idx in 1..10_000u32 {
        let candidate = output_dir.join(format!("{stem} ({idx}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }

    output_dir.join(format!("{stem}_{}.{}", ctx.timestamp.timestamp_millis(), ext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn sanitizes_reserved_and_invalid_chars() {
        assert_eq!(sanitize_filename_component("CON"), "CON_");
        assert_eq!(sanitize_filename_component("a<b>c:d/e\\f|g?h*i"), "a_b_c_d_e_f_g_h_i");
        assert_eq!(sanitize_filename_component("   ...   "), "Recording");
    }

    #[test]
    fn expands_template_tokens() {
        let dt = Local.with_ymd_and_hms(2026, 12, 28, 23, 5, 9).unwrap();
        let ctx = NamingContext {
            app: "chrome.exe".to_string(),
            title: "Docs: Architecture?".to_string(),
            part: 2,
            timestamp: dt,
        };
        let name = expand_template("{date}_{time}_{app}_{title}_{part}", &ctx);
        assert_eq!(name, "2026-12-28_23-05-09_chrome.exe_Docs_ Architecture__part002");
    }

    #[test]
    fn resolves_unique_without_overwrite() {
        let temp = std::env::temp_dir().join("recbird_naming_test");
        let _ = std::fs::create_dir_all(&temp);
        let existing = temp.join("test_unique.mkv");
        std::fs::write(&existing, b"x").unwrap();

        let ctx = NamingContext {
            app: "app".into(),
            title: "unique".into(),
            part: 1,
            timestamp: Local::now(),
        };
        let resolved = resolve_unique_output_path(&temp, "test_{title}", "mkv", &ctx);
        assert_eq!(resolved.file_name().unwrap().to_str().unwrap(), "test_unique (1).mkv");

        let _ = std::fs::remove_file(&existing);
        let _ = std::fs::remove_dir(&temp);
    }
}
