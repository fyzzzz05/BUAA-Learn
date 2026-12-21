use super::*;

pub(super) async fn app_state(State(state): State<Shared>) -> ApiResult {
    let auth = state.auth.status();
    let root = state.data_directory.clone();
    let manager = state.auth.clone();
    let Json(mut snapshot) = database(state, move |store, owner, name| {
        if auth["profile"]["owner"].as_str().unwrap_or_default() != owner {
            return Err(ApiError(StatusCode::CONFLICT, "账户已切换，请重试"));
        }
        snapshot(store, owner, name, auth, &root)
    })
    .await?;
    // A job may have finished while the blocking database read was queued.
    let latest = manager.status();
    if latest["profile"]["owner"] != snapshot["auth"]["profile"]["owner"] {
        return Err(ApiError(StatusCode::CONFLICT, "账户已切换，请重试"));
    }
    for k in ["state", "message", "logged_in", "recording_authorized"] {
        snapshot["auth"][k] = latest[k].clone()
    }
    Ok(Json(snapshot))
}

fn snapshot(
    store: &Store,
    owner: &str,
    name: &str,
    auth: Value,
    root: &std::path::Path,
) -> Result<Value, ApiError> {
    let model = model_service::settings(store, owner)?;
    let mut result = json!({
        "auth":auth,
        "semester":{}, "courses":[], "schedule":{"rows":[]}, "timetable":{"rows":[],"complete":false},
        "jobs":[], "automations":[], "tasks":[], "notices":[],
        "model":model_service::config(root,&model,owner)
    });
    if owner.is_empty() {
        return Ok(result);
    }
    result["auth"]["profile"] = json!({"owner":owner,"name":name});
    let semester = store
        .get(owner, Kind::Meta, "semester")?
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let mut courses = store.list(owner, Kind::Course)?;
    if let Some(id) = semester["id"].as_str() {
        courses.retain(|c| c["semester"] == id);
    }
    apply_lesson_counts(&mut courses, &store.list(owner, Kind::Lesson)?);
    courses.sort_by_key(|c| {
        (
            std::cmp::Reverse(c["recording_count"].as_u64().unwrap_or(0)),
            c["code"].as_str().unwrap_or_default().to_owned(),
        )
    });
    let schedule = store
        .get(owner, Kind::Meta, "schedule")?
        .filter(|v| v["rows"].is_array())
        .unwrap_or_else(|| json!({"rows":[]}));
    result["timetable"] =
        with_teaching_calendar(timetable(store, owner, &semester, &schedule)?, &semester);
    result["schedule"] = schedule;
    result["semester"] = semester;
    result["courses"] = Value::Array(courses);
    result["jobs"] = Value::Array(store.recent_jobs(owner)?);
    result["automations"] = Value::Array(store.list(owner, Kind::Automation)?);
    let mut tasks = store.list(owner, Kind::Task)?;
    tasks.retain(|task| task["superseded"] != true);
    result["tasks"] = Value::Array(tasks);
    let mut notices = Vec::new();
    for group in store.list_notice_groups(owner)? {
        for point in rows(&group["notices"]).iter().filter(|v| v.is_object()) {
            let mut notice = point.clone();
            for key in ["course_id", "course_name", "lesson_id", "lesson_title"] {
                notice[key] = group[key].clone();
            }
            notices.push(notice);
        }
    }
    result["notices"] = Value::Array(notices);
    Ok(result)
}

#[derive(Deserialize)]
pub(super) struct TaskInput {
    done: bool,
}

pub(super) async fn task(
    State(state): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<TaskInput>, JsonRejection>,
) -> ApiResult {
    account(state, move |store, owner| {
        let Json(input) = input?;
        Ok(store.set_task_done(owner, &id, input.done)?)
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct AutomationInput {
    enabled: bool,
    #[serde(default)]
    auto_analyze: bool,
    interval_minutes: Option<u32>,
}

pub(super) async fn automation_rule(
    State(state): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<AutomationInput>, JsonRejection>,
) -> ApiResult {
    account(state, move |store, owner| {
        let Json(input) = input?;
        if !input.enabled && input.auto_analyze {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "开启自动笔记前请先开启自动获取",
            ));
        }
        if input.interval_minutes.unwrap_or(120) != 120 {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "自动检查间隔必须为 120 分钟",
            ));
        }
        store.get(owner, Kind::Course, &id)?.ok_or(MISSING)?;
        let mut rule = store
            .get(owner, Kind::Automation, &id)?
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({"known":[]}));
        let now = Utc::now();
        rule["course_id"] = json!(id);
        rule["enabled"] = json!(input.enabled);
        rule["auto_analyze"] = json!(input.auto_analyze);
        rule["updated_at"] = json!(now);
        let timetable = daily_service::schedule(store, owner)?
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect::<Vec<_>>();
        let rule = serde_json::from_value(rule).map_err(|_| INTERNAL)?;
        let planned =
            automation::plan(&rule, &timetable, now.fixed_offset()).map_err(|_| INTERNAL)?;
        let result = json!(planned);
        store.put(owner, Kind::Automation, &id, &result)?;
        Ok(result)
    })
    .await
}
