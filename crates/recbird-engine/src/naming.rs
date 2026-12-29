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

/// Parses a sequential equation like `x=x+1`, `x=x+5`, or `x=10+x+2` -> `(start, step)`.
/// Defaults to `(1, 1)` if unparseable.
pub fn parse_sequential_equation(eq: &str) -> (i64, i64) {
    let clean: String = eq.chars().filter(|c| !c.is_whitespace()).collect();
    let rhs = clean.split('=').nth(1).unwrap_or(&clean);
    if let Some(rest) = rhs.strip_prefix("x+").or_else(|| rhs.strip_prefix("X+")) {
        if let Ok(step) = rest.parse::<i64>() {
            return (1, step.max(1));
        }
    } else if let Some(rest) = rhs.strip_suffix("+x").or_else(|| rhs.strip_suffix("+X")) {
        if let Ok(step) = rest.parse::<i64>() {
            return (1, step.max(1));
        }
    }
    (1, 1)
}

/// Builds a sequential output path in `output_dir` using optional `prefix`, `equation` (`x=x+1`, `x=x+5`),
/// and optional `suffix`: `<prefix> <num> <suffix>.<ext>` (skipping empty prefix/suffix cleanly).
pub fn resolve_sequential_output_path(
    output_dir: &Path,
    prefix: &str,
    equation: &str,
    suffix: &str,
    extension: &str,
) -> PathBuf {
    let (start, step) = parse_sequential_equation(equation);
    let ext = extension.trim_start_matches('.');
    let p_trim = prefix.trim();
    let s_trim = suffix.trim();
    let p_clean = if p_trim.is_empty() {
        String::new()
    } else {
        sanitize_filename_component(p_trim)
    };
    let s_clean = if s_trim.is_empty() {
        String::new()
    } else {
        sanitize_filename_component(s_trim)
    };

    let format_stem = |n: i64| -> String {
        let mut parts = Vec::new();
        if !p_clean.is_empty() {
            parts.push(p_clean.clone());
        }
        parts.push(n.to_string());
        if !s_clean.is_empty() {
            parts.push(s_clean.clone());
        }
        parts.join(" ")
    };

    // Find highest existing number matching `<prefix> <num> <suffix>.<ext>` in output_dir
    let mut max_existing: Option<i64> = None;
    if let Ok(entries) = std::fs::read_dir(output_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|s| s.to_str()).map(|e| e.eq_ignore_ascii_case(ext)) != Some(true) {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let mut rem = stem;
            if !p_clean.is_empty() {
                let Some(after_p) = rem.strip_prefix(&format!("{p_clean} ")) else {
                    continue;
                };
                rem = after_p;
            }
            if !s_clean.is_empty() {
                let Some(before_s) = rem.strip_suffix(&format!(" {s_clean}")) else {
                    continue;
                };
                rem = before_s;
            }
            if let Ok(num) = rem.trim().parse::<i64>() {
                max_existing = Some(max_existing.map_or(num, |m| m.max(num)));
            }
        }
    }

    let mut next_num = match max_existing {
        Some(m) => m + step,
        None => start,
    };

    loop {
        let candidate = output_dir.join(format!("{}.{ext}", format_stem(next_num)));
        if !candidate.exists() {
            return candidate;
        }
        next_num += step;
    }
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

    #[test]
    fn sequential_equation_naming_works() {
        assert_eq!(parse_sequential_equation("x=x+1"), (1, 1));
        assert_eq!(parse_sequential_equation("x = x + 5"), (1, 5));

        let temp = std::env::temp_dir().join("recbird_seq_test");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();

        let p1 = resolve_sequential_output_path(&temp, "Clip", "x=x+5", "Final", "mkv");
        assert_eq!(p1.file_name().unwrap().to_str().unwrap(), "Clip 1 Final.mkv");
        std::fs::write(&p1, b"x").unwrap();

        let p2 = resolve_sequential_output_path(&temp, "Clip", "x=x+5", "Final", "mkv");
        assert_eq!(p2.file_name().unwrap().to_str().unwrap(), "Clip 6 Final.mkv");

        let _ = std::fs::remove_dir_all(&temp);
    }
}
