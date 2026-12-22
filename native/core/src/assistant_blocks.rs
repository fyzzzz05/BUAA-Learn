//! Only local rows can supply a citation, media link or timeline coordinate.
use crate::assistant::{rows, s};
use serde_json::{json, Value};

fn parse(text: &str) -> Value {
    let raw = text
        .trim()
        .trim_start_matches("```")
        .trim_start_matches("json")
        .trim_end_matches("```")
        .trim();
    serde_json::from_str(raw).unwrap_or_else(|_| {
        let sections: Vec<_> = raw
            .lines()
            .map(|line| {
                let ids: Vec<_> = line
                    .split('[')
                    .skip(1)
                    .filter_map(|x| x.split_once(']').map(|p| p.0))
                    .collect();
                json!({"text":line,"evidence_ids":ids})
            })
            .collect();
        json!({"sections":sections})
    })
}
pub fn attachment_names(items: &Value) -> Value {
    Value::Array(
        rows(items)
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .or_else(|| item["name"].as_str())
                    .map(|name| json!(name))
            })
            .collect(),
    )
}

pub fn public(mut turn: Value) -> Value {
    if !turn["attachments"].is_null() {
        turn["attachments"] = attachment_names(&turn["attachments"]);
    }
    if let Some(map) = turn.as_object_mut() {
        map.remove("_answers");
    }
    turn
}
pub fn reveal(turn: &mut Value) {
    let answers = turn["_answers"].take();
    if let Some(blocks) = turn["ui_blocks"].as_array_mut() {
        for b in blocks
            .iter_mut()
            .filter(|b| b["type"] == "quiz_card" && b["hidden_on_server"] == true)
        {
            if let Some(items) = b["items"].as_array_mut() {
                for (item, answer) in items.iter_mut().zip(rows(&answers)) {
                    item["answer"] = answer.clone();
                    item["revealed"] = json!(true)
                }
            }
            b["hidden_on_server"] = json!(false)
        }
    }
    turn["practice_answers_hidden"] = json!(false);
}
pub(crate) fn hydrate(
    raw: &str,
    citations: Value,
    groups: Vec<(String, Vec<Value>)>,
    input: &Value,
) -> Value {
    let parsed = parse(raw);
    let valid = |x: &Value| {
        rows(&x["evidence_ids"])
            .iter()
            .filter(|id| citations.get(s(id)).is_some())
            .cloned()
            .collect::<Vec<_>>()
    };
    let mut sections = vec![];
    let mut blocks = vec![];
    for x in rows(&parsed["sections"]) {
        let ids = valid(x);
        if ids.is_empty() || s(&x["text"]).trim().is_empty() {
            continue;
        }
        let quotes: Vec<_> = rows(&x["quotes"])
            .iter()
            .filter_map(Value::as_str)
            .filter(|q| {
                ids.iter()
                    .any(|id| s(&citations[s(id)]["quote"]).contains(q))
            })
            .collect();
        let mut text = s(&x["text"]).to_owned();
        for part in s(&x["text"]).split('[').skip(1) {
            if let Some((id, _)) = part.split_once(']') {
                if id.starts_with('E') && !ids.iter().any(|i| i == id) {
                    text = text.replace(&format!("[{id}]"), "")
                }
            }
        }
        let section = json!({"text":text,"evidence_ids":ids,"quotes":quotes});
        blocks.push(json!({"type":"prose","text":text,"evidence_ids":ids,"sections":[section]}));
        sections.push(section)
    }
    for (tool, mut items) in groups {
        let (kind, title) = match tool.as_str() {
            "get_lesson_brief" => ("lesson_outline", "课堂提纲"),
            "get_ppt_at" => ("slide_deck", "课堂课件"),
            "get_transcript_window" => ("transcript_clip", "课堂原文"),
            "get_course_digest" => ("course_map", "课程概览"),
            "get_course_deadlines" => ("deadline_list", "待办与线索"),
            _ => continue,
        };
        for (i, item) in items.iter_mut().enumerate() {
            item["index"] = json!(i + 1);
            item["evidence_ids"] = json!([item["id"]]);
            item["summary"] = item["text"].clone();
            item["brief"] = item["text"].clone();
            item["slide_image"] = item["image"].clone();
            item["slide_url"] = item["image"].clone();
            item["video_url"] = item["video"].clone();
            item["label"] = json!(format!("课件 {}", i + 1));
            if kind == "deadline_list" {
                item["deadline"] = item["due_date"].clone();
                item["kind"] = json!(if item["task_id"].is_null() {
                    "notice"
                } else {
                    "assignment"
                })
            }
        }
        let l = &items[0];
        let compare = kind == "slide_deck" && items.len() == 2;
        blocks.push(json!({"type":kind,"title":title,"course_id":l["course_id"],"course":l["course"],"course_name":l["course"],"lesson_id":l["lesson_id"],"lesson_title":l["lesson_title"],"keywords":l["keywords"],"items":items,"compare":compare,"compare_mode":compare}))
    }
    let mut answers = vec![];
    let mut items = vec![];
    let hide = input["practice_answers_hidden"] != false;
    for q in rows(&parsed["practice_items"]) {
        let ids = valid(q);
        if ids.is_empty() || s(&q["question"]).is_empty() || s(&q["answer"]).is_empty() {
            continue;
        }
        let mut item = json!({"index":items.len()+1,"question":q["question"],"evidence_ids":ids});
        if hide {
            answers.push(q["answer"].clone())
        } else {
            item["answer"] = q["answer"].clone()
        }
        items.push(item)
    }
    let insufficient = if items.is_empty() && sections.is_empty() {
        json!("本地材料不足，无法核实回答。")
    } else {
        json!(parsed["insufficient"].as_str())
    };
    if !items.is_empty() {
        blocks.push(json!({"type":"quiz_card","title":"课堂练习","record_id":input["id"],"hidden_on_server":hide,"items":items}))
    }
    for (i, b) in blocks.iter_mut().enumerate() {
        b["id"] = json!(format!("block-{i}"))
    }
    json!({"answer":{"sections":sections,"insufficient":insufficient},"citations":citations,"ui_blocks":blocks,"_answers":answers,"practice_answers_hidden":!answers.is_empty()})
}

#[test]
fn public_turn_keeps_only_attachment_names() {
    let turn = public(json!({
        "attachments":[{"name":"handout.txt","data":"private"},"legacy.md",{}],
        "_answers":["hidden"]
    }));
    assert_eq!(turn, json!({"attachments":["handout.txt","legacy.md"]}));
}
