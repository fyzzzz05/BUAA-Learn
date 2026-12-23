use serde_json::Value;

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn line(v: &Value, keys: &[&str]) -> String {
    keys.iter()
        .map(|k| s(&v[*k]))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("  ")
}
fn time(v: &Value) -> String {
    v["start"]
        .as_f64()
        .map(|t| format!("[{t}s] "))
        .unwrap_or_default()
}
fn classes(items: &Value) {
    if rows(items).is_empty() {
        println!("暂无课程安排");
    }
    for r in rows(items) {
        println!(
            "{}",
            line(
                r,
                &[
                    "date",
                    "time",
                    "course_name",
                    "name",
                    "title",
                    "location",
                    "classroom",
                    "room",
                    "teacher",
                    "status"
                ]
            )
        );
    }
}
fn tasks(items: &Value, clues: &Value) {
    for t in rows(items) {
        let state = if t["done"] == true {
            "已完成"
        } else {
            "待办"
        };
        println!(
            "{state}  {}",
            line(
                t,
                &["due_date", "due_time", "course_name", "title", "content"]
            )
        );
    }
    for c in rows(clues) {
        println!(
            "待确认  {}{}",
            time(c),
            line(c, &["course_name", "lesson_title", "quote", "due_hint"])
        );
    }
}
fn summary(label: &str, body: &Value, sections: &Value) {
    let overview = body.as_str().unwrap_or_else(|| s(&body["overview"]));
    if !overview.is_empty() || !rows(sections).is_empty() {
        println!("{label}  {overview}");
        for r in rows(sections) {
            println!("  {}{}", time(r), line(r, &["title", "summary", "text"]));
        }
    }
}

pub(super) fn print(cmd: &str, v: &Value) {
    if v["materials_ready"] == false {
        println!("{}", s(&v["missing_reason"]));
    }
    if v.as_array().is_some_and(Vec::is_empty) {
        println!("暂无记录");
        return;
    }
    match cmd {
        "status" => {
            println!(
                "{}（{}）  {} 门课程  已同步 {}/{} 课次",
                s(&v["display_name"]),
                s(&v["owner"]),
                v["courses_count"],
                v["synced_lessons_count"],
                v["lessons_count"]
            );
            println!("数据目录  {}", s(&v["data_dir"]));
            if let Some(at) = v["last_synced_at"].as_str() {
                println!("最近同步  {at}");
            }
        }
        "today" => {
            println!("{}", s(&v["date"]));
            classes(&v["today_classes"]);
            tasks(&v["upcoming_tasks"], &v["pending_clues"]);
        }
        "timetable" => {
            classes(&v["rows"]);
            if v["complete"] == false {
                println!("课表数据不完整");
            }
        }
        "courses" => {
            for c in rows(v) {
                println!(
                    "{}  已同步 {} 课次",
                    line(c, &["id", "name", "teachers", "semester"]),
                    c["synced_lesson_count"]
                );
            }
        }
        "lessons" => {
            for l in rows(v) {
                let state = if l["materials_ready"] == false {
                    "材料未同步"
                } else {
                    s(&l["brief"])
                };
                println!("{}  {state}", line(l, &["id", "date", "title"]));
            }
        }
        "search" => {
            println!("共 {} 条匹配", v["total"]);
            for h in rows(&v["hits"]) {
                println!(
                    "{}  {}{}",
                    line(
                        h,
                        &[
                            "course_name",
                            "lesson_date",
                            "lesson_title",
                            "lesson_id",
                            "material_type"
                        ]
                    ),
                    time(h),
                    s(&h["text"])
                );
            }
        }
        "brief" => {
            println!("{}", line(&v["lesson"], &["date", "title", "id"]));
            summary(
                "智学课堂速览",
                &v["platform_summary"],
                &v["platform_chapters"],
            );
            summary("课堂分析", &v["analysis_summary"], &v["analysis_sections"]);
        }
        "transcript" => {
            for r in rows(&v["segments"]) {
                println!("{}{}", time(r), s(&r["text"]));
            }
            if v["truncated"] == true {
                if let Some(next) = v["next_start"].as_f64() {
                    println!("字幕已截断，继续请用 --start {next}");
                } else {
                    println!("字幕已截断，请增大 --max-chars（最多 32000）");
                }
            } else if v["materials_ready"] == true && rows(&v["segments"]).is_empty() {
                println!("该时段无字幕");
            }
        }
        "ppt" => {
            for p in rows(&v["pages"]) {
                println!(
                    "{}{}",
                    time(p),
                    p["cached_path"].as_str().unwrap_or_else(|| s(&p["url"]))
                );
            }
            if v["materials_ready"] == true && rows(&v["pages"]).is_empty() {
                println!("该时刻尚无课件页");
            }
        }
        "deadlines" => {
            println!(
                "{} 项作业  {} 条线索  {} 课次未同步",
                rows(&v["tasks"]).len(),
                rows(&v["clues"]).len(),
                v["unfetched_lessons_count"]
            );
            tasks(&v["tasks"], &v["clues"]);
        }
        "library" => {
            for f in rows(v) {
                println!(
                    "{}  {}",
                    line(f, &["course_name", "filename"]),
                    f["path"].as_str().unwrap_or("本地文件缺失")
                );
            }
        }
        _ => unreachable!(),
    }
}
