//! Local candidates only. A match never authorizes a reminder.
use crate::materials::Segment;
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const RULES: &[(&str, &str, &str)] = &[
    (
        "homework",
        "作业",
        "作业 习题 实验报告 提交 截止 ddl 课后题 报告上交 上交报告",
    ),
    (
        "exam",
        "考试",
        "考试 期中 期末 小测 随堂测 测验 闭卷 开卷 考纲 题型 考点 必考",
    ),
    (
        "schedule",
        "课程变动",
        "调课 停课 补课 换教室 改教室 放假 改时间 线上上课 改为线上",
    ),
    (
        "grading",
        "考核要求",
        "平时分 占分 成绩构成 权重 签到 点名 加分 扣分 考核方式 考勤",
    ),
    (
        "emphasis",
        "重点强调",
        "划重点 重点掌握 一定要掌握 特别注意 容易考 记住这个 核心结论",
    ),
];
#[derive(Serialize, Debug)]
pub struct Span {
    pub start: f64,
    pub end: f64,
}
#[derive(Serialize, Debug)]
pub struct Clue {
    pub id: String,
    pub kind: &'static str,
    pub kind_label: &'static str,
    pub quote: String,
    pub context_before: String,
    pub context_after: String,
    pub start: f64,
    pub end: f64,
    pub due_hint: Option<String>,
    pub date_ambiguous: bool,
    pub updates_previous: bool,
    pub mention_count: usize,
    pub occurrences: Vec<Span>,
}
fn contains(s: &str, words: &str) -> bool {
    words.split_whitespace().any(|w| s.contains(w))
}
fn technical_term(left: &str, word: &str, right: &str) -> bool {
    match word {
        "截止" => ["频率", "角频率", "区", "电压", "电流", "波长", "态", "状态"]
            .iter()
            .any(|suffix| right.starts_with(suffix)),
        "权重" => {
            ["矩阵", "系数", "参数"]
                .iter()
                .any(|suffix| right.starts_with(suffix))
                || ["网络", "特征", "节点"]
                    .iter()
                    .any(|prefix| left.ends_with(prefix))
        }
        _ => false,
    }
}

fn positive(s: &str, words: &str) -> bool {
    // Keep negation local so “没有小测，但期末闭卷” retains the second clause.
    const BEFORE:&str="不用 无需 没有 不是 不交 不作 不算 不计 不会 不需要 不要求 不布置 不安排 不参加 取消 不做 免交 不纳入 不涉及 不考 不用提交 不再";
    const AFTER:&str="不考 不用交 不需要交 不算分 不计分 不算平时分 取消 不作要求 不要求 不提交 不用提交 不涉及 不需要提交 无需提交 免交";
    s.split(['，', ',', '。', '；', '！', '？', '但'])
        .any(|part| {
            words.split_whitespace().any(|word| {
                part.match_indices(word).any(|(i, _)| {
                    let left = &part[..i];
                    let window = &left[left.char_indices().rev().nth(7).map_or(0, |(i, _)| i)..];
                    let right: String = part[i + word.len()..].chars().take(8).collect();
                    !technical_term(left, word, &right)
                        && !contains(window, BEFORE)
                        && !window.ends_with(['不', '没', '无'])
                        && !contains(&right, AFTER)
                })
            })
        })
}
fn timing(s: &str) -> (Option<String>, bool) {
    let mut ambiguous = contains(s, "大概 左右 暂定 之后再说 可能");
    let mut hint = None;
    for (i, c) in s.char_indices() {
        let rest = &s[i..];
        if c.is_ascii_digit() && i > 0 && s.as_bytes()[i - 1].is_ascii_digit() {
            continue;
        }
        if let Some(t) = [
            "下下周",
            "下周",
            "本周",
            "这周",
            "周",
            "星期",
            "下节课",
            "下次课",
            "月底",
            "明天",
            "后天",
            "今天",
            "之后再说",
        ]
        .into_iter()
        .find(|t| rest.starts_with(t))
        {
            let mut n = t.len();
            if contains(t, "周 星期") {
                if let Some(day) = rest[n..]
                    .chars()
                    .next()
                    .filter(|d| "一二三四五六日天".contains(*d))
                {
                    n += day.len_utf8()
                }
            }
            if rest[n..].starts_with('前') {
                n += '前'.len_utf8()
            }
            hint = Some(rest[..n].to_owned());
            ambiguous = true;
            break;
        }
        if c.is_ascii_digit() || c == '第' {
            let token: String = rest
                .chars()
                .take_while(|x| x.is_ascii_digit() || "第年月日号周前点分:-".contains(*x))
                .collect();
            if contains(&token, "月 周 日 号 点 :") || token.matches('-').count() == 2 {
                ambiguous |= token.contains('周') || !contains(&token, "月 日 号 -");
                hint = Some(token);
                break;
            }
        }
    }
    (hint, ambiguous)
}
pub fn extract(course: &str, lesson: &str, segments: &[Segment]) -> Vec<Clue> {
    let lines: Vec<_> = segments
        .iter()
        .map(|s| s.text.to_ascii_lowercase().replace(' ', ""))
        .collect();
    let mut out = Vec::new();
    for &(kind, kind_label, words) in RULES {
        let mut groups: Vec<Clue> = vec![];
        let mut last = None;
        for (i, s) in segments.iter().enumerate() {
            let line = lines[i].as_str();
            let change = "推迟到 改到 延后到 提前到";
            let update = positive(line, change);
            let continuation =
                last == Some(i) && groups.last().is_some_and(|g| s.start - g.end <= 20.);
            let standalone_change = update
                && !RULES.iter().any(|(_, _, w)| contains(line, w))
                && timing(line).0.is_some()
                && (continuation
                    || (kind == "homework"
                        && (i == 0 || !RULES.iter().any(|(_, _, w)| contains(&lines[i - 1], w)))));
            if !(positive(line, words) || standalone_change) {
                continue;
            }
            let anchor: String = line.chars().filter(|c| c.is_alphanumeric()).collect();
            let id = format!(
                "{:x}",
                Sha256::digest(format!("{course}|{lesson}|{kind}|{anchor}"))
            )[..24]
                .to_owned();
            let (due_hint, mut date_ambiguous) = timing(if update {
                change
                    .split_whitespace()
                    .filter_map(|w| line.rsplit_once(w).map(|(_, t)| t))
                    .min_by_key(|t| t.len())
                    .unwrap_or(line)
            } else {
                line
            });
            date_ambiguous |= contains(line, "大概 左右 暂定 可能");
            let after = segments
                .get(i + 1)
                .map(|x| x.text.clone())
                .unwrap_or_default();
            if let Some(g) = groups
                .last_mut()
                .filter(|g| last == Some(i) && s.start - g.end <= 20.)
            {
                g.end = g.end.max(s.end);
                g.occurrences[0].end = g.end;
                g.quote.push_str(&s.text);
                g.context_after = after;
                if due_hint.is_some() || update {
                    g.due_hint = due_hint;
                    g.date_ambiguous = date_ambiguous;
                }
                g.updates_previous |= update;
                g.mention_count += 1;
            } else {
                groups.push(Clue {
                    id,
                    kind,
                    kind_label,
                    quote: s.text.clone(),
                    context_before: segments[..i]
                        .last()
                        .map(|x| x.text.clone())
                        .unwrap_or_default(),
                    context_after: after,
                    start: s.start,
                    end: s.end,
                    due_hint,
                    date_ambiguous,
                    updates_previous: update,
                    mention_count: 1,
                    occurrences: vec![Span {
                        start: s.start,
                        end: s.end,
                    }],
                });
            }
            last = Some(i + 1);
        }
        let mut seen = std::collections::HashMap::<String, usize>::new();
        for mut g in groups {
            if let Some(&idx) = seen.get(&g.id) {
                let old: &mut Clue = &mut out[idx];
                g.mention_count += old.mention_count;
                old.occurrences.append(&mut g.occurrences);
                if g.updates_previous {
                    g.occurrences = std::mem::take(&mut old.occurrences);
                    *old = g;
                } else {
                    old.mention_count = g.mention_count;
                }
            } else {
                seen.insert(g.id.clone(), out.len());
                out.push(g)
            }
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    fn run(lines: &[&str]) -> Vec<Clue> {
        extract(
            "c",
            "l",
            &lines
                .iter()
                .enumerate()
                .map(|(i, t)| Segment {
                    id: i.to_string(),
                    start: i as f64 * 10.,
                    end: i as f64 * 10. + 5.,
                    text: t.to_string(),
                })
                .collect::<Vec<_>>(),
        )
    }
    #[test]
    fn technical_terms_do_not_trigger_clues() {
        for line in [
            "只能开完截止频率我们的C",
            "截止角频率",
            "截止区",
            "截止电压",
            "截止电流",
            "截止波长",
            "截止态",
            "截止状态",
            "权重矩阵",
            "权重系数",
            "权重参数",
            "网络权重",
            "特征权重",
            "节点权重",
        ] {
            assert!(run(&[line]).is_empty(), "{line}");
        }
        assert_eq!(run(&["截止频率的计算今晚截止"])[0].kind, "homework");
        assert_eq!(
            run(&["网络权重这部分的成绩权重为百分之十"])[0].kind,
            "grading"
        );
        assert_eq!(
            run(&["截止时间是12月20日"])[0].due_hint.as_deref(),
            Some("12月20日")
        );
    }
    #[test]
    fn classroom() {
        assert_eq!(
            run(&[
                "作业下周五前交",
                "期末闭卷",
                "明天调课",
                "签到算平时分",
                "重点掌握根轨迹"
            ])
            .len(),
            5
        );
        for t in [
            "这部分不考",
            "这个不作考试要求",
            "不算平时分",
            "不用交作业",
            "不是作业",
            "没有小测",
            "期末不考这个",
            "作业不用交",
            "签到不算分",
        ] {
            assert!(run(&[t]).is_empty(), "{t}")
        }
    }
    #[test]
    fn sources() {
        let x = run(&[
            "同学们",
            "作业下周五前交",
            "提交实验报告",
            "休息",
            "作业下周五前交。",
        ]);
        let g = &x[0];
        assert_eq!(x.len(), 1);
        assert_eq!(
            (g.start, g.end, g.mention_count, g.occurrences.len()),
            (10., 25., 3, 2)
        );
        assert_eq!(g.context_before, "同学们");
        assert_eq!(g.context_after, "休息");
        assert_eq!(g.due_hint.as_deref(), Some("下周五前"));
        assert!(g.date_ambiguous);
        assert_eq!(g.id, run(&["作业，下周五前交！"])[0].id);
        let u = run(&["截止日期从12月10日推迟到12月20日前"]);
        assert!(u[0].updates_previous);
        assert_eq!(u[0].due_hint.as_deref(), Some("12月20日前"));
        assert!(!u[0].date_ambiguous);
        for t in ["第14周", "下节课前", "月底", "之后再说", "大概"] {
            assert!(timing(t).1)
        }
    }
}
