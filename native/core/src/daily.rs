use crate::automation::{plan, Rule};
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
pub type InstantLocal = DateTime<FixedOffset>;
pub fn local(now: InstantLocal) -> InstantLocal {
    now.with_timezone(&FixedOffset::east_opt(28800).unwrap())
}
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Categories {
    pub daily_digest: bool,
    pub materials_ready: bool,
    pub important_clues: bool,
    pub confirmed_deadlines: bool,
    pub login_expired: bool,
}
impl Default for Categories {
    fn default() -> Self {
        Self {
            daily_digest: true,
            materials_ready: true,
            important_clues: true,
            confirmed_deadlines: true,
            login_expired: true,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QuietHours {
    pub enabled: bool,
    pub start: String,
    pub end: String,
}
impl Default for QuietHours {
    fn default() -> Self {
        Self {
            enabled: true,
            start: "23:00".into(),
            end: "07:30".into(),
        }
    }
}
fn clock(t: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(t, "%H:%M")
        .ok()
        .filter(|v| v.format("%H:%M").to_string() == t)
}
impl QuietHours {
    pub fn valid(&self) -> bool {
        clock(&self.start).is_some() && clock(&self.end).is_some()
    }
    pub fn contains(&self, now: InstantLocal) -> bool {
        let t = local(now).format("%H:%M").to_string();
        self.enabled
            && if self.start > self.end {
                t >= self.start || t < self.end
            } else {
                t >= self.start && t < self.end
            }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DailyPreferences {
    pub enabled: bool,
    pub categories: Categories,
    pub quiet_hours: QuietHours,
    pub auto_sync_latest: bool,
    pub desktop_background_resident: bool,
    pub desktop_autostart: bool,
}

#[derive(Default)]
pub struct Dashboard {
    pub classes: Vec<Value>,
    pub replays: Vec<Value>,
    pub read: Vec<Value>,
    pub clues: Vec<Value>,
    pub tasks: Vec<Value>,
    pub progress: Vec<Value>,
    pub packs: Vec<Value>,
}
pub fn today(mut data: Dashboard, now: InstantLocal) -> Value {
    let now = local(now);
    let date = now.date_naive();
    let mut classes = vec![];
    for mut row in data.classes {
        let Ok(day) = s(&row["date"]).parse::<chrono::NaiveDate>() else {
            continue;
        };
        let time = s(&row["time"]).replace(['—', '–'], "-");
        let Some((a, b)) = time.split_once('-') else {
            continue;
        };
        let parse = |t: &str| NaiveTime::parse_from_str(t.trim(), "%H:%M").ok();
        let (Some(a), Some(b)) = (parse(a), parse(b)) else {
            continue;
        };
        if day < date || b <= a {
            continue;
        }
        row["is_today"] = json!(day == date);
        row["status"] = json!(if day > date || now.time() < a {
            "upcoming"
        } else if now.time() < b {
            "ongoing"
        } else {
            "finished"
        });
        classes.push(((day, a), row))
    }
    classes.sort_by_key(|x| x.0);
    let next = classes
        .iter()
        .find(|x| x.1["status"] == "upcoming")
        .map(|x| x.1.clone());
    let current: Vec<_> = classes
        .into_iter()
        .filter(|x| x.1["is_today"] == true)
        .map(|x| x.1)
        .collect();
    for r in &mut data.replays {
        r["unread"] = json!(!data.read.contains(&r["lesson_id"]))
    }
    data.replays
        .sort_by(|a, b| s(&b["date"]).cmp(s(&a["date"])));
    data.clues.retain(|c| c["status"] == "pending");
    data.clues
        .sort_by(|a, b| s(&b["lesson_date"]).cmp(s(&a["lesson_date"])));
    data.clues.truncate(8);
    data.tasks.retain(|t| {
        t["done"] != true
            && t["superseded"] != true
            && t["confirmed"] != false
            && t["status"] != "pending"
            && (t["confirmed"] == true
                || t["status"] == "confirmed"
                || t["source_clue_id"].is_string())
    });
    data.tasks
        .sort_by(|a, b| s(&a["due_date"]).cmp(s(&b["due_date"])));
    data.progress
        .sort_by(|a, b| s(&b["updated_at"]).cmp(s(&a["updated_at"])));
    json!({"date":date,"weekday":now.weekday().number_from_monday(),"is_free_day":current.is_empty(),"today_classes":current,"next_class":next,"recent_replays":data.replays,"pending_clues":data.clues,"upcoming_tasks":data.tasks,"continue_reading":data.progress,"pack_updates":data.packs})
}

// Persist the individual event keys alongside a merged notification so a replay
// after midnight cannot increment the count a second time.
pub fn coalesce_notifications(
    feed: &mut Vec<Value>,
    events: Vec<Value>,
    prefs: &DailyPreferences,
    now: InstantLocal,
) {
    let categories = json!(prefs.categories);
    let mut seen: HashSet<String> = feed
        .iter()
        .flat_map(|n| {
            n["event_keys"]
                .as_array()
                .into_iter()
                .flatten()
                .chain([&n["dedup_key"]])
        })
        .map(|k| s(k).to_owned())
        .collect();
    for mut e in events {
        let key = s(&e["dedup_key"]).to_owned();
        if key.is_empty() || !seen.insert(key.clone()) {
            continue;
        }
        let category = s(&e["category"]);
        let deliver =
            prefs.enabled && categories[category] == true && !prefs.quiet_hours.contains(now);
        let materials = category == "materials_ready";
        if materials {
            if let Some(n) = feed.iter_mut().find(|n| {
                n["category"] == e["category"]
                    && n["course_id"] == e["course_id"]
                    && s(&n["created_at"]).parse::<InstantLocal>().is_ok_and(|at| {
                        (Duration::zero()..Duration::minutes(30)).contains(&(now - at))
                    })
            }) {
                let count = n["coalesced_count"].as_u64().unwrap_or(1) + 1;
                n["coalesced_count"] = json!(count);
                if let Some(keys) = n["event_keys"].as_array_mut() {
                    keys.push(json!(key))
                } else {
                    n["event_keys"] = json!([n["dedup_key"], key]);
                }
                n["message"] = json!(format!("《{}》新增 {} 讲材料", s(&e["course_name"]), count));
                n["read"] = json!(false);
                n["deliver_system"] = json!(deliver);
                n["updated_at"] = json!(now);
                continue;
            }
            e["message"] = json!(format!("《{}》新增 1 讲材料", s(&e["course_name"])));
        }
        e["id"] = json!(key);
        e["event_keys"] = json!([key]);
        e["coalesced_count"] = json!(1);
        e["read"] = json!(false);
        e["deliver_system"] = json!(deliver);
        e["created_at"] = json!(now);
        e["updated_at"] = json!(now);
        feed.insert(0, e)
    }
}
pub fn select_due_courses(
    rules: &[Rule],
    now: InstantLocal,
    busy: &HashSet<String>,
    attempts: &HashMap<String, InstantLocal>,
) -> Vec<String> {
    let mut selected = busy.clone();
    rules
        .iter()
        .filter_map(|r| {
            if !r.enabled || !selected.insert(r.course_id.clone()) {
                return None;
            }
            let planned = plan(r, &[], now).ok()?;
            let interval = Duration::minutes(if r.interval_minutes == 0 {
                120
            } else {
                r.interval_minutes.into()
            });
            let last = attempts.get(&r.course_id);
            // An older waiting watch must not mask a later one that just became due.
            let due = planned
                .watches
                .values()
                .filter(|w| w.status == "waiting")
                .any(|w| {
                    let Ok(at) = w.due_at.parse::<InstantLocal>() else {
                        return false;
                    };
                    let check = w
                        .next_check
                        .as_deref()
                        .and_then(|v| v.parse::<InstantLocal>().ok())
                        .unwrap_or(at)
                        .max(at);
                    check <= now && last.is_none_or(|l| check > *l)
                });
            (last
                .is_none_or(|l| now - *l >= interval || (due && now - *l >= Duration::minutes(30))))
            .then(|| r.course_id.clone())
        })
        .collect()
}
impl Default for DailyPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            categories: Categories::default(),
            quiet_hours: QuietHours::default(),
            auto_sync_latest: true,
            desktop_background_resident: false,
            desktop_autostart: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(t: &str) -> InstantLocal {
        format!("2026-06-01T{t}:00+08:00").parse().unwrap()
    }
    #[test]
    fn calendar() {
        let mut data = Dashboard::default();
        data.classes
            .push(json!({"date":"2026-06-02","time":"8:00-09:00"}));
        let v = today(data, at("23:00"));
        assert_eq!(v["is_free_day"], true);
        assert_eq!(v["next_class"]["is_today"], false);
        let data = Dashboard {
            classes: ["14:00-15:00", "09:00-11:00", "08:00-09:00"]
                .map(|time| json!({"date":"2026-06-01","time":time}))
                .into(),
            ..Default::default()
        };
        let v = today(
            data,
            at("10:00").with_timezone(&FixedOffset::east_opt(0).unwrap()),
        );
        for (i, status) in ["finished", "ongoing", "upcoming"].iter().enumerate() {
            assert_eq!(v["today_classes"][i]["status"], *status)
        }
        assert_eq!(v["next_class"]["is_today"], true);
    }
    #[test]
    fn quiet() {
        let q = QuietHours::default();
        for (t, b) in [
            ("22:59", false),
            ("23:00", true),
            ("00:00", true),
            ("07:29", true),
            ("07:30", false),
        ] {
            assert_eq!(q.contains(at(t)), b)
        }
        for t in ["7:30", "24:00", "12:60", "09:00 "] {
            assert!(clock(t).is_none())
        }
    }
    #[test]
    fn merge_and_retry() {
        let mut feed = vec![];
        let mut p = DailyPreferences::default();
        let event = |n| json!({"category":"materials_ready","course_name":"数学","course_id":"c","dedup_key":format!("materials:c:{n}")});
        for n in 0..3 {
            coalesce_notifications(
                &mut feed,
                vec![event(n)],
                &p,
                at("12:00") + Duration::minutes(n * 14),
            )
        }
        assert_eq!(feed.len(), 1);
        assert_eq!(feed[0]["coalesced_count"], 3);
        assert_eq!(feed[0]["deliver_system"], true);
        coalesce_notifications(
            &mut feed,
            vec![event(1)],
            &p,
            at("12:00") + Duration::days(1),
        );
        assert_eq!(feed.len(), 1);
        p.categories.materials_ready = false;
        coalesce_notifications(&mut feed, vec![event(4)], &p, at("12:30"));
        assert_eq!(feed.len(), 2);
        assert_eq!(feed[0]["deliver_system"], false);
        p.enabled = false;
        for k in ["deadline:t:1", "deadline:t:1", "deadline:t:2"] {
            coalesce_notifications(
                &mut feed,
                vec![json!({"category":"confirmed_deadlines","dedup_key":k})],
                &p,
                at("14:00"),
            )
        }
        assert_eq!(feed.len(), 4);
        assert_eq!(feed[0]["deliver_system"], false)
    }
    #[test]
    fn cooldown() {
        let mut r: Rule =
            serde_json::from_value(json!({"course_id":"c","enabled":false,"auto_analyze":true}))
                .unwrap();
        let t = at("12:00");
        assert_eq!(plan(&r, &[], t).unwrap().extra["auto_analyze"], false);
        let mut busy = HashSet::new();
        let mut attempts = HashMap::new();
        assert!(select_due_courses(&[r.clone()], t, &busy, &attempts).is_empty());
        r.enabled = true;
        assert_eq!(
            select_due_courses(&[r.clone(), r.clone()], t, &busy, &attempts),
            ["c"]
        );
        attempts.insert("c".into(), t);
        assert!(select_due_courses(&[r.clone()], at("13:59"), &busy, &attempts).is_empty());
        assert_eq!(
            select_due_courses(&[r.clone()], at("14:00"), &busy, &attempts),
            ["c"]
        );
        busy.insert("c".into());
        assert!(select_due_courses(&[r], at("15:00"), &busy, &attempts).is_empty());
    }

    #[test]
    fn watch_respects_retry_and_cooldown() {
        let rule: Rule = serde_json::from_value(json!({"course_id":"c","enabled":true})).unwrap();
        let row = crate::automation::TimetableRow {
            course_id: "c".into(),
            date: "2026-05-31".into(),
            time: "08:00-09:00".into(),
        };
        let mut planned = plan(&rule, &[row], at("00:00")).unwrap();
        planned.watches.values_mut().next().unwrap().next_check = Some(at("12:30").to_rfc3339());
        let attempts = HashMap::from([("c".into(), at("12:10"))]);
        let select = |time| {
            select_due_courses(
                std::slice::from_ref(&planned),
                at(time),
                &HashSet::new(),
                &attempts,
            )
        };
        assert!(select("12:29").is_empty());
        assert!(select("12:30").is_empty());
        assert_eq!(select("12:40"), ["c"]);
    }
}
