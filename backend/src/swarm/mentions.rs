use crate::swarm::types::ScreenshotRef;
use chrono::Utc;

pub fn validate_member_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 24 {
        return Err(format!(
            "invalid member name '{}': must be 1..=24 characters",
            name
        ));
    }
    if name.to_ascii_lowercase() != name {
        return Err(format!(
            "invalid member name '{}': must be lowercase",
            name
        ));
    }
    let first = name.chars().next().unwrap();
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return Err(format!(
            "invalid member name '{}': must start with a-z or 0-9",
            name
        ));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(format!(
            "invalid member name '{}': only a-z, 0-9, '-', '_' allowed",
            name
        ));
    }
    if name == "all" || name == "coordinator" || name.starts_with("coordinator-") {
        return Err(format!("invalid member name '{}': reserved", name));
    }
    Ok(())
}

pub fn validate_channel_name(name: &str) -> Result<(), String> {
    let clean = name.trim_start_matches('#');
    if clean.is_empty() || clean.len() > 32 {
        return Err(format!(
            "invalid channel name '{}': must be 1..=32 characters",
            name
        ));
    }
    if clean == "*" {
        return Err("invalid channel name '*': reserved".to_string());
    }
    let first = clean.chars().next().unwrap();
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return Err(format!(
            "invalid channel name '{}': must start with a-z or 0-9",
            name
        ));
    }
    if !clean
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(format!(
            "invalid channel name '{}': only a-z, 0-9, '-', '_' allowed",
            name
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct ParsedPost {
    pub mentions: Vec<String>,
    pub channel_mentions: Vec<String>,
    pub seq_refs: Vec<i64>,
    pub is_done: bool,
    pub is_stall: bool,
    pub screenshots: Vec<ScreenshotRef>,
}

pub fn parse_post(seq: i64, author: &str, text: &str) -> Result<ParsedPost, String> {
    let mut parsed = ParsedPost::default();
    let now = Utc::now();

    let mut in_fence = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("Screenshot:") {
            let rest = rest.trim();
            if let Some((path, caption)) = rest.split_once('|') {
                let path = path.trim();
                let caption = caption.trim();
                if !path.is_empty() {
                    parsed.screenshots.push(ScreenshotRef {
                        seq,
                        author: author.to_string(),
                        path: path.to_string(),
                        caption: caption.to_string(),
                        created_at: now,
                    });
                }
            } else if !rest.is_empty() {
                parsed.screenshots.push(ScreenshotRef {
                    seq,
                    author: author.to_string(),
                    path: rest.to_string(),
                    caption: String::new(),
                    created_at: now,
                });
            }
        }

        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        let mut in_code = false;
        while i < chars.len() {
            let c = chars[i];
            if c == '`' {
                in_code = !in_code;
                i += 1;
                continue;
            }
            if in_code {
                i += 1;
                continue;
            }

            if c == '@' {
                let prev_ok = i == 0
                    || (!chars[i - 1].is_ascii_alphanumeric()
                        && chars[i - 1] != '_'
                        && chars[i - 1] != '.');
                if prev_ok && i + 1 < chars.len() {
                    if chars[i + 1] == '#' {
                        let start = i + 2;
                        let mut end = start;
                        while end < chars.len()
                            && (chars[end].is_ascii_lowercase()
                                || chars[end].is_ascii_digit()
                                || chars[end] == '-'
                                || chars[end] == '_')
                        {
                            end += 1;
                        }
                        if end > start {
                            let ch: String = chars[start..end].iter().collect();
                            if ch == "main" {
                                return Err(
                                    "@#main is refused; use @all to wake everyone".to_string()
                                );
                            }
                            if !parsed.channel_mentions.contains(&ch) {
                                parsed.channel_mentions.push(ch);
                            }
                            i = end;
                            continue;
                        }
                    } else if chars[i + 1].is_ascii_lowercase() || chars[i + 1].is_ascii_digit() {
                        let start = i + 1;
                        let mut end = start;
                        while end < chars.len()
                            && (chars[end].is_ascii_lowercase()
                                || chars[end].is_ascii_digit()
                                || chars[end] == '-'
                                || chars[end] == '_')
                        {
                            end += 1;
                        }
                        if end > start {
                            let name: String = chars[start..end].iter().collect();
                            if !parsed.mentions.contains(&name) {
                                parsed.mentions.push(name);
                            }
                            i = end;
                            continue;
                        }
                    }
                }
            } else if c == '#' {
                let prev_ok =
                    i == 0 || (!chars[i - 1].is_ascii_alphanumeric() && chars[i - 1] != '@');
                if prev_ok && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
                    let start = i + 1;
                    let mut end = start;
                    while end < chars.len() && chars[end].is_ascii_digit() {
                        end += 1;
                    }
                    if end == chars.len() || !chars[end].is_ascii_alphabetic() {
                        let digits: String = chars[start..end].iter().collect();
                        if let Ok(n) = digits.parse::<i64>() {
                            if n > 0 && !parsed.seq_refs.contains(&n) {
                                parsed.seq_refs.push(n);
                            }
                        }
                        i = end;
                        continue;
                    }
                }
            }
            i += 1;
        }
    }

    if let Some(first_line) = text.lines().find(|l| !l.trim().is_empty()) {
        let lower = first_line.trim().to_ascii_lowercase();
        let without_mentions = strip_leading_mentions(&lower);
        if without_mentions.starts_with("[done]") {
            parsed.is_done = true;
        }
        if without_mentions.starts_with("[stall]") {
            parsed.is_stall = true;
        }
    }

    Ok(parsed)
}

fn strip_leading_mentions(s: &str) -> &str {
    let mut rest = s.trim_start();
    loop {
        if rest.starts_with('@') {
            if let Some(idx) = rest.find(|c: char| c.is_whitespace()) {
                rest = rest[idx..].trim_start();
                continue;
            } else {
                return "";
            }
        }
        break;
    }
    rest
}

pub fn should_wake_member(
    member_name: &str,
    member_group: Option<&str>,
    member_channels: &[String],
    mentions_only: bool,
    post_author: &str,
    post_channel: &str,
    post_mentions: &[String],
    post_channel_mentions: &[String],
    archived_channels: &[String],
) -> bool {
    if post_author == member_name {
        return false;
    }

    for m in post_mentions {
        if m == "all" || m == member_name {
            return true;
        }
        if let Some(group) = member_group {
            if m == group {
                return true;
            }
        }
    }

    for ch in post_channel_mentions {
        if archived_channels.iter().any(|a| a == ch) {
            continue;
        }
        if member_channels.iter().any(|mc| mc == ch) {
            return true;
        }
    }

    if !mentions_only
        && (post_channel == "main" || member_channels.iter().any(|mc| mc == post_channel))
    {
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mentions_channels_seqs_tags_and_screenshots() {
        let text = "@verifier @backend-1 @#api [done] Finished #4 and #12. Contact a@b.com.\n\
                    `ignored @fake #99`\n\
                    Screenshot: /tmp/shot.png | After layout polish";
        let p = parse_post(15, "ui-author", text).unwrap();
        assert_eq!(p.mentions, vec!["verifier", "backend-1"]);
        assert_eq!(p.channel_mentions, vec!["api"]);
        assert_eq!(p.seq_refs, vec![4, 12]);
        assert!(p.is_done);
        assert!(!p.is_stall);
        assert_eq!(p.screenshots.len(), 1);
        assert_eq!(p.screenshots[0].path, "/tmp/shot.png");
        assert_eq!(p.screenshots[0].caption, "After layout polish");
    }

    #[test]
    fn refuses_channel_main_mention() {
        assert!(parse_post(1, "coordinator", "@#main hello").is_err());
    }

    #[test]
    fn validates_member_names() {
        assert!(validate_member_name("parser").is_ok());
        assert!(validate_member_name("ui-author_1").is_ok());
        assert!(validate_member_name("all").is_err());
        assert!(validate_member_name("coordinator").is_err());
        assert!(validate_member_name("coordinator-1").is_err());
    }
}
