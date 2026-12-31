//! Parse recording transcripts and measure time coverage without inventing content.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum MaterialError {
    #[error("识别文本读取失败")]
    RequestFailed,
    #[error("识别文本格式异常")]
    InvalidTranscript,
    #[error("PPT 截图索引读取失败")]
    InvalidSlides,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Segment {
    pub id: String,
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Gap {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Slide {
    pub id: String,
    pub start: f64,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlatformChapter {
    pub start: f64,
    pub end: f64,
    pub title: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlatformQaPair {
    pub question: String,
    pub answer: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlatformSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub key_points: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub qa_pairs: Vec<PlatformQaPair>,
}

fn platform_groups(body: &str) -> Option<Vec<Value>> {
    let mut body: Value = serde_json::from_str(body).ok()?;
    if body["success"] != true || !matches!(json_code(&body["result"]), Some(0 | 200)) {
        return None;
    }
    match body.get_mut("result")?.get_mut("data")?.take() {
        Value::Array(groups) => Some(groups),
        _ => None,
    }
}

fn normalized(text: &str, limit: usize) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(limit)
        .collect()
}

/// A valid response with no chapters is different from a failed request.
pub fn parse_platform_chapters(body: &str, duration: f64) -> Option<Vec<PlatformChapter>> {
    let mut chapters = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for group in platform_groups(body)? {
        if group["type"] != "AutoChapters" {
            continue;
        }
        let Some(rows) = group["content"].as_array() else {
            continue;
        };
        for row in rows {
            let (Some(start), Some(end), Some(title), Some(summary)) = (
                row["start"].as_f64(),
                row["end"].as_f64(),
                row["headline"].as_str(),
                row["summary"].as_str(),
            ) else {
                continue;
            };
            if !start.is_finite() || !end.is_finite() || start < 0.0 || start >= end {
                continue;
            }
            let left = start / 1000.0;
            let mut right = end / 1000.0;
            if duration > 0.0 {
                right = right.min(duration);
            }
            if left >= right
                || title.trim().is_empty()
                || summary.trim().is_empty()
                || !seen.insert((left.to_bits(), right.to_bits()))
            {
                continue;
            }
            chapters.push(PlatformChapter {
                start: left,
                end: right,
                title: normalized(title, 80),
                summary: summary.trim().chars().take(1200).collect(),
            });
        }
    }
    chapters.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.end.total_cmp(&b.end)));
    Some(chapters)
}

fn first_text<'a>(row: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .filter_map(|key| row[*key].as_str())
        .find(|s| !s.trim().is_empty())
}

fn first_list<'a>(row: &'a Value, keys: &[&str]) -> &'a [Value] {
    keys.iter()
        .filter_map(|key| row[*key].as_array())
        .find(|rows| !rows.is_empty())
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn add_unique(rows: &[Value], keys: &[&str], output: &mut Vec<String>, limit: usize, width: usize) {
    for row in rows {
        if output.len() >= limit {
            break;
        }
        if let Some(text) = row.as_str().or_else(|| first_text(row, keys)) {
            let text = normalized(text, width);
            if !text.is_empty() && !output.contains(&text) {
                output.push(text);
            }
        }
    }
}

pub fn parse_platform_summary(body: &str) -> Option<PlatformSummary> {
    let mut result = PlatformSummary::default();
    for group in platform_groups(body)? {
        let content = &group["content"];
        match group["type"].as_str() {
            Some("Summarization") => {
                if result.overview.is_none() {
                    result.overview = first_text(
                        content,
                        &["ParagraphSummary", "paragraphSummary", "summary"],
                    )
                    .map(|text| normalized(text, 1200));
                }
                for row in first_list(
                    content,
                    &["QuestionsAnsweringSummary", "questionsAnsweringSummary"],
                ) {
                    if result.qa_pairs.len() >= 6 {
                        break;
                    }
                    if let (Some(q), Some(a)) = (
                        first_text(row, &["Question", "question"]),
                        first_text(row, &["Answer", "answer"]),
                    ) {
                        result.qa_pairs.push(PlatformQaPair {
                            question: normalized(q, 200),
                            answer: normalized(a, 400),
                        });
                    }
                }
            }
            Some("MeetingAssistance") => {
                let keywords = first_list(content, &["Keywords", "KeyWords", "keywords"]);
                add_unique(keywords, &["Text"], &mut result.keywords, 12, 40);
                for key in ["KeySentences", "Actions", "keySentences", "actions"] {
                    add_unique(
                        first_list(content, &[key]),
                        &["Text", "Description", "text"],
                        &mut result.key_points,
                        8,
                        280,
                    );
                }
            }
            _ => {}
        }
    }
    (result != PlatformSummary::default()).then_some(result)
}

fn valid_school_host(authority: &str) -> bool {
    let host = authority.to_ascii_lowercase();
    if host.is_empty()
        || host.contains('@')
        || host.contains(':')
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
    {
        return false;
    }
    host == "buaa.edu.cn" || host.ends_with(".buaa.edu.cn")
}

/// Sanitized `scheme://host` label for diagnostics only (never path, query, or credentials).
pub(crate) fn extract_url_origin(value: &str) -> Option<String> {
    let trimmed = value.trim();
    let (scheme, rest) = if let Some(rest) = trimmed.strip_prefix("//") {
        ("protocol-rel", rest)
    } else {
        trimmed.split_once("://")?
    };
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https" | "protocol-rel") {
        return Some(format!(
            "other-scheme:{}",
            scheme.chars().take(12).collect::<String>()
        ));
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = rest[..end].rsplit('@').next().unwrap_or("");
    let safe_auth: String = authority
        .to_ascii_lowercase()
        .chars()
        .take(64)
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
        .collect();
    if safe_auth.is_empty() {
        None
    } else {
        Some(format!("{scheme}://{safe_auth}"))
    }
}

/// Keep only known BUAA school URLs (upgrading http/protocol-relative to HTTPS)
/// and strip temporary query parameters.
pub(crate) fn clean_school_url(value: &str) -> Option<String> {
    let trimmed = value.trim();
    let rest = if let Some(rest) = trimmed.strip_prefix("//") {
        rest
    } else {
        let (scheme, rest) = trimmed.split_once("://")?;
        if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
            return None;
        }
        rest
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if !valid_school_host(authority) {
        return None;
    }
    let path = &rest[end..];
    let path_end = path.find(['?', '#']).unwrap_or(path.len());
    Some(format!(
        "https://{}{}",
        authority.to_ascii_lowercase(),
        &path[..path_end]
    ))
}

pub fn is_trusted_school_url(value: &str) -> bool {
    clean_school_url(value).as_deref() == Some(value)
}

/// Parse PPT rows from all pages, keeping only unique trusted image URLs.
pub fn parse_slides(rows: &[Value]) -> Result<Vec<Slide>, MaterialError> {
    let (slides, _) = parse_slides_with_dropped(rows)?;
    Ok(slides)
}

pub(crate) fn parse_slides_with_dropped(
    rows: &[Value],
) -> Result<(Vec<Slide>, Vec<String>), MaterialError> {
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut dropped_hosts = Vec::new();
    for row in rows {
        let item: Value = match row.get("content") {
            Some(Value::String(body)) => match serde_json::from_str(body) {
                Ok(v) => v,
                Err(_) => continue,
            },
            Some(value @ Value::Object(_)) => value.clone(),
            _ => continue,
        };
        let raw_url = ["pptimgurl", "ppt_img_url", "img_url", "url"]
            .iter()
            .find_map(|key| {
                item.get(*key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            });
        let Some(raw_url) = raw_url else {
            continue;
        };
        let Some(url) = clean_school_url(raw_url) else {
            if let Some(origin) = extract_url_origin(raw_url) {
                if !dropped_hosts.contains(&origin) && dropped_hosts.len() < 4 {
                    dropped_hosts.push(origin);
                }
            }
            continue;
        };
        let Ok(start) = number(row.get("created_sec"), 0.0) else {
            continue;
        };
        if !start.is_finite() || start < 0.0 || !seen.insert(url.clone()) {
            continue;
        }
        result.push(Slide {
            id: format!("p{}", result.len()),
            start,
            url,
        });
    }
    Ok((result, dropped_hosts))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Coverage {
    pub seconds: f64,
    pub ratio: Option<f64>,
    pub gaps: Vec<Gap>,
    pub note: String,
}

fn number(value: Option<&Value>, default: f64) -> Result<f64, MaterialError> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => n.as_f64().ok_or(MaterialError::InvalidTranscript),
        Some(Value::String(s)) if s.is_empty() => Ok(default),
        Some(Value::String(s)) => s.parse().map_err(|_| MaterialError::InvalidTranscript),
        _ => Err(MaterialError::InvalidTranscript),
    }
}

fn json_code(body: &Value) -> Option<i64> {
    match body.get("code") {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

pub fn parse_segments(body: &str) -> Result<Vec<Segment>, MaterialError> {
    let body: Value = serde_json::from_str(body).map_err(|_| MaterialError::InvalidTranscript)?;
    if !matches!(json_code(&body), Some(0 | 200)) {
        return Err(MaterialError::RequestFailed);
    }
    let groups = match body.get("list") {
        Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => rows.clone(),
        _ => return Err(MaterialError::InvalidTranscript),
    };
    let mut segments = Vec::new();
    for group in groups {
        let rows = match group.get("all_content") {
            Some(Value::Array(rows)) => rows.clone(),
            None | Some(Value::Null) => match group.get("trans_content") {
                Some(Value::String(text)) if !text.is_empty() => {
                    serde_json::from_str::<Vec<Value>>(text)
                        .map_err(|_| MaterialError::InvalidTranscript)?
                }
                None | Some(Value::Null) | Some(Value::String(_)) => Vec::new(),
                _ => return Err(MaterialError::InvalidTranscript),
            },
            _ => return Err(MaterialError::InvalidTranscript),
        };
        for row in rows {
            let text = row.get("Text").and_then(Value::as_str).unwrap_or("").trim();
            let start = number(row.get("BeginSec"), 0.0)?;
            let end = number(row.get("EndSec"), start)?;
            if !text.is_empty()
                && text != "-"
                && start.is_finite()
                && end.is_finite()
                && start >= 0.0
                && end >= start
            {
                segments.push(Segment {
                    id: String::new(),
                    start,
                    end,
                    text: text.to_string(),
                });
            }
        }
    }
    segments.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.end.total_cmp(&b.end)));
    for (i, segment) in segments.iter_mut().enumerate() {
        segment.id = format!("s{i}");
    }
    Ok(segments)
}

/// Merge overlapping intervals and report gaps of 45 seconds or longer.
pub fn coverage(segments: &[Segment], duration: f64) -> Result<Coverage, MaterialError> {
    if !duration.is_finite() || duration < 0.0 {
        return Err(MaterialError::InvalidTranscript);
    }
    let mut intervals: Vec<(f64, f64)> = Vec::new();
    for row in segments {
        if !row.start.is_finite() || !row.end.is_finite() || row.start < 0.0 || row.end < row.start
        {
            return Err(MaterialError::InvalidTranscript);
        }
        let (start, end) = if duration > 0.0 {
            (row.start.min(duration), row.end.min(duration))
        } else {
            (row.start, row.end)
        };
        intervals.push((start, end));
    }
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (start, end) in intervals {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    let mut gaps = Vec::new();
    let mut last = 0.0;
    let mut seconds = 0.0;
    for (start, end) in merged {
        if start - last >= 45.0 {
            gaps.push(Gap {
                start: last,
                end: start,
            });
        }
        seconds += end - start;
        last = end;
    }
    if duration - last >= 45.0 {
        gaps.push(Gap {
            start: last,
            end: duration,
        });
    }
    Ok(Coverage {
        seconds,
        ratio: if duration > 0.0 {
            Some((seconds / duration * 1000.0).round() / 1000.0)
        } else {
            None
        },
        gaps,
        note: "时间区间覆盖率不代表识别准确率；空白可能是静音、练习或漏识别。".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn envelope(data: Value) -> String {
        json!({"success": true, "result": {"code": 200, "data": data}}).to_string()
    }

    #[test]
    fn platform_envelope_distinguishes_invalid_from_empty() {
        for raw in [
            "",
            "null",
            "[]",
            "{}",
            r#"{"success":true}"#,
            r#"{"success":1,"result":{"code":200,"data":[]}}"#,
            r#"{"success":true,"result":{"code":500,"data":[]}}"#,
            r#"{"success":true,"result":{"code":200,"data":{}}}"#,
        ] {
            assert_eq!(parse_platform_chapters(raw, 1.0), None);
            assert_eq!(parse_platform_summary(raw), None);
        }
        let raw = envelope(json!([null, {"type":"AutoChapters","content":{}},
            {"type":"Summarization","content":{"summary":"  ","QuestionsAnsweringSummary":[{"Question":"?"}]}}]));
        assert_eq!(parse_platform_chapters(&raw, 0.0), Some(vec![]));
        assert_eq!(parse_platform_summary(&raw), None);
    }

    #[test]
    fn platform_chapters_validate_sort_clamp_and_keep_first() {
        let raw = envelope(json!([{"type":"AutoChapters","content":[
            {"start":1500,"end":6000,"headline":"  一  \n  二 ","summary":" 前\n后 "},
            {"start":1500,"end":5000,"headline":"重复","summary":"忽略"},
            {"start":1500,"end":3000,"headline":"中","summary":"中"},
            {"start":0,"end":2000,"headline":"章".repeat(90),"summary":"节".repeat(1300)},
            {"start":4000,"end":5000,"headline":"越界","summary":"忽略"},
            {"start":true,"end":2000,"headline":"错误","summary":"忽略"},
            {"start":0,"end":"20","headline":"错误","summary":"忽略"},
            {"start":-1,"end":10,"headline":"错误","summary":"忽略"},
            {"start":3,"end":3,"headline":"错误","summary":"忽略"},
            {"start":0,"end":3,"headline":" ","summary":"忽略"},
            {"start":0,"end":3,"headline":"错误","summary":0}
        ]}]));
        let chapters = parse_platform_chapters(&raw, 4.0).unwrap();
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[0].title, "章".repeat(80));
        assert_eq!(chapters[0].summary, "节".repeat(1200));
        assert_eq!(chapters[1].end, 3.0);
        assert_eq!(
            chapters[2],
            PlatformChapter {
                start: 1.5,
                end: 4.0,
                title: "一 二".into(),
                summary: "前\n后".into()
            }
        );
        assert_eq!(parse_platform_chapters(&raw, 0.0).unwrap().len(), 5);
    }

    #[test]
    fn platform_summary_aliases_order_and_sparse_serialization() {
        let raw = envelope(json!([
            {"type":"Summarization","content":{"paragraphSummary":" 前\t 后 ","questionsAnsweringSummary":[
                {"question":" 谁  呢 ","answer":" 同  学 "},{"Question":"","Answer":"无"}]}},
            {"type":"Summarization","content":{"summary":"忽略"}},
            {"type":"MeetingAssistance","content":{"KeyWords":[" 课 ",{"Text":"课"},"重点"],
                "KeySentences":[{"Text":"复习"}],"Actions":[{"Description":"交   作业"}],
                "keySentences":[{"text":"复习"}],"actions":["预习"]}}
        ]));
        let summary = parse_platform_summary(&raw).unwrap();
        assert_eq!(summary.overview.as_deref(), Some("前 后"));
        assert_eq!(summary.keywords, ["课", "重点"]);
        assert_eq!(summary.key_points, ["复习", "交 作业", "预习"]);
        assert_eq!(
            summary.qa_pairs,
            [PlatformQaPair {
                question: "谁 呢".into(),
                answer: "同 学".into()
            }]
        );
        let sparse = envelope(json!([{"type":"MeetingAssistance","content":{"keywords":["词"]}}]));
        assert_eq!(
            json!(parse_platform_summary(&sparse)),
            json!({"keywords":["词"]})
        );
    }

    #[test]
    fn platform_summary_limits_count_unicode_scalars() {
        let rows: Vec<_> = (0..15)
            .map(|i| format!("{i}{}", "字".repeat(500)))
            .collect();
        let qa = vec![json!({"Question":"问".repeat(300),"Answer":"答".repeat(500)}); 7];
        let raw = envelope(json!([
            {"type":"Summarization","content":{"ParagraphSummary":"文".repeat(1300),"QuestionsAnsweringSummary":qa}},
            {"type":"MeetingAssistance","content":{"Keywords":rows,"Actions":rows}}
        ]));
        let summary = parse_platform_summary(&raw).unwrap();
        assert_eq!(summary.overview.unwrap(), "文".repeat(1200));
        assert_eq!(summary.qa_pairs.len(), 6);
        assert_eq!(summary.qa_pairs[0].question, "问".repeat(200));
        assert_eq!(summary.qa_pairs[0].answer, "答".repeat(400));
        assert_eq!(summary.keywords.len(), 12);
        assert_eq!(summary.keywords[0].chars().count(), 40);
        assert_eq!(summary.key_points.len(), 8);
        assert_eq!(summary.key_points[0].chars().count(), 280);
    }
    #[test]
    fn transcript_is_sorted_and_discards_invalid_segments() {
        let body = r#"{"code":0,"list":[{"all_content":[{"Text":"后","BeginSec":20,"EndSec":30},{"Text":"  前  ","BeginSec":"0","EndSec":10},{"Text":"-","BeginSec":4},{"Text":"不合法","BeginSec":20,"EndSec":10}]}]}"#;
        let result = parse_segments(body).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].text, "前");
        assert_eq!(result[1].id, "s1");
    }
    #[test]
    fn transcript_handles_json_groups_and_rejects_bad_json() {
        let body =
            r#"{"code":0,"list":[{"trans_content":"[{\"Text\":\"内容\",\"BeginSec\":1}]"}]}"#;
        assert_eq!(parse_segments(body).unwrap()[0].text, "内容");
        assert_eq!(
            parse_segments(
                r#"{"code":"0","list":[{"all_content":[{"Text":"字符串零","BeginSec":1}]}]}"#
            )
            .unwrap()[0]
                .text,
            "字符串零"
        );
        assert_eq!(
            parse_segments(r#"{"code":200,"list":[]}"#).unwrap(),
            Vec::<Segment>::new()
        );
        assert_eq!(
            parse_segments(r#"{"code":0,"list":[{"trans_content":"bad"}]}"#),
            Err(MaterialError::InvalidTranscript)
        );
        assert_eq!(
            parse_segments(r#"{"code":5002}"#),
            Err(MaterialError::RequestFailed)
        );
    }
    #[test]
    fn coverage_merges_overlap_and_reports_real_gaps() {
        let segments = vec![
            Segment {
                id: "a".into(),
                start: 10.0,
                end: 30.0,
                text: "a".into(),
            },
            Segment {
                id: "b".into(),
                start: 20.0,
                end: 40.0,
                text: "b".into(),
            },
            Segment {
                id: "c".into(),
                start: 90.0,
                end: 110.0,
                text: "c".into(),
            },
        ];
        let result = coverage(&segments, 150.0).unwrap();
        assert_eq!(result.seconds, 50.0);
        assert_eq!(result.ratio, Some(0.333));
        assert_eq!(
            result.gaps,
            vec![Gap {
                start: 40.0,
                end: 90.0
            }]
        );
        assert_eq!(coverage(&[], 0.0).unwrap().ratio, None);
    }

    #[test]
    fn slides_reject_untrusted_hosts_and_strip_temporary_query_values() {
        let rows = vec![
            serde_json::json!({"content":{"pptimgurl":"https://resource.msa.buaa.edu.cn/a.png?secret=1"},"created_sec":10}),
            serde_json::json!({"content":{"pptimgurl":"https://resource.msa.buaa.edu.cn/a.png?secret=2"},"created_sec":11}),
            serde_json::json!({"content":{"pptimgurl":"https://resource.msa.buaa.edu.cn.evil.test/a.png"}}),
            serde_json::json!({"content":{"pptimgurl":"http://resource.msa.buaa.edu.cn/a.png"}}),
            serde_json::json!({"content":{"pptimgurl":"http://vod.hz.buaa.edu.cn/b.png?token=xyz"},"created_sec":20}),
            serde_json::json!({"content":{"pptimgurl":"http://evil.test/c.png"},"created_sec":30}),
        ];
        let (result, dropped) = parse_slides_with_dropped(&rows).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].url, "https://resource.msa.buaa.edu.cn/a.png");
        assert_eq!(result[0].start, 10.0);
        assert_eq!(result[1].url, "https://vod.hz.buaa.edu.cn/b.png");
        assert_eq!(result[1].start, 20.0);
        assert_eq!(
            dropped,
            vec![
                "https://resource.msa.buaa.edu.cn.evil.test",
                "http://evil.test"
            ]
        );
    }
}
