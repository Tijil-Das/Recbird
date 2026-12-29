use crate::config::{TitleMatchMode, WindowMatchRule};
use crate::window_enum::WindowInfo;
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RebindResult {
    Matched { window: WindowInfo },
    Ambiguous { candidates: Vec<WindowInfo> },
    None,
}

/// Evaluates whether a single `WindowInfo` satisfies `rule`.
pub fn matches_rule(rule: &WindowMatchRule, win: &WindowInfo) -> bool {
    if !rule.enabled {
        return false;
    }

    if let Some(ref exe) = rule.exe_path {
        let exe_trim = exe.trim();
        if !exe_trim.is_empty()
            && !win.exe_path.eq_ignore_ascii_case(exe_trim)
            && !win.process_name.eq_ignore_ascii_case(exe_trim)
        {
            return false;
        }
    }

    if let Some(ref cls) = rule.window_class {
        let cls_trim = cls.trim();
        if !cls_trim.is_empty() && !win.class_name.eq_ignore_ascii_case(cls_trim) {
            return false;
        }
    }

    if let Some(ref pat) = rule.title_pattern {
        let pat_trim = pat.trim();
        if !pat_trim.is_empty() {
            let matched = match rule.title_mode {
                TitleMatchMode::Exact => win.title == pat_trim,
                TitleMatchMode::Contains => win
                    .title
                    .to_ascii_lowercase()
                    .contains(&pat_trim.to_ascii_lowercase()),
                TitleMatchMode::Regex => Regex::new(pat_trim)
                    .map(|re| re.is_match(&win.title))
                    .unwrap_or(false),
            };
            if !matched {
                return false;
            }
        }
    }

    true
}

/// Resolves a target window from saved rules sorted by priority (descending).
/// If multiple windows match the highest-priority matching rule, returns `Ambiguous`
/// so the UI can ask the user rather than silently recording the wrong window.
pub fn resolve_by_rules(rules: &[WindowMatchRule], windows: &[WindowInfo]) -> RebindResult {
    let mut sorted: Vec<&WindowMatchRule> = rules.iter().filter(|r| r.enabled).collect();
    sorted.sort_by(|a, b| b.priority.cmp(&a.priority));

    for rule in sorted {
        let hits: Vec<WindowInfo> = windows
            .iter()
            .filter(|w| matches_rule(rule, w))
            .cloned()
            .collect();
        if hits.len() == 1 {
            return RebindResult::Matched {
                window: hits.into_iter().next().unwrap(),
            };
        } else if hits.len() > 1 {
            return RebindResult::Ambiguous { candidates: hits };
        }
    }

    RebindResult::None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_enum::WindowRectInfo;

    fn mock_win(hwnd: isize, exe: &str, cls: &str, title: &str) -> WindowInfo {
        WindowInfo {
            hwnd,
            pid: hwnd as u32,
            title: title.to_string(),
            class_name: cls.to_string(),
            process_name: exe.to_string(),
            exe_path: format!("C:\\Apps\\{exe}"),
            window_rect: WindowRectInfo {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
            },
            extended_bounds: WindowRectInfo {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
            },
            dpi: 96,
            is_visible: true,
            is_minimized: false,
            is_maximized: false,
            is_cloaked: false,
            is_tool_window: false,
            is_chromium: false,
            occlusion_disabled: false,
            is_protected: false,
        }
    }

    #[test]
    fn priority_and_ambiguity_handling() {
        let rules = vec![
            WindowMatchRule {
                id: "low".into(),
                name: "Any Chrome".into(),
                exe_path: Some("chrome.exe".into()),
                window_class: None,
                title_pattern: None,
                title_mode: TitleMatchMode::Contains,
                priority: 1,
                enabled: true,
            },
            WindowMatchRule {
                id: "high".into(),
                name: "Docs Tab".into(),
                exe_path: Some("chrome.exe".into()),
                window_class: None,
                title_pattern: Some(r"^Docs.*".into()),
                title_mode: TitleMatchMode::Regex,
                priority: 10,
                enabled: true,
            },
        ];

        let wins = vec![
            mock_win(1, "chrome.exe", "Chrome_WidgetWin_1", "YouTube"),
            mock_win(2, "chrome.exe", "Chrome_WidgetWin_1", "Docs - Recbird"),
        ];

        match resolve_by_rules(&rules, &wins) {
            RebindResult::Matched { window } => assert_eq!(window.hwnd, 2),
            other => panic!("Expected Matched, got {other:?}"),
        }

        // If high-priority rule is disabled, low-priority matches 2 windows -> Ambiguous
        let mut only_low = rules.clone();
        only_low[1].enabled = false;
        match resolve_by_rules(&only_low, &wins) {
            RebindResult::Ambiguous { candidates } => assert_eq!(candidates.len(), 2),
            other => panic!("Expected Ambiguous, got {other:?}"),
        }
    }
}
