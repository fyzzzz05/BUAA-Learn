//! Orchestrates fetch, cache and publication. Pack construction also works offline.
use super::*;

fn set_run(s: &Bridge, owner: &str, course_id: &str, value: Value) {
    s.pack_runs
        .lock()
        .unwrap()
        .insert((owner.to_owned(), course_id.to_owned()), value);
}

pub(in crate::bridge) async fn run_status(
    State(s): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult {
    let cid = id.clone();
    let Json(owner_val) = account(s.clone(), move |db, o| {
        db.get(o, Kind::Course, &cid)?.ok_or(MISSING)?;
        Ok(json!(o))
    })
    .await?;
    let owner = text(&owner_val).to_owned();
    let mut current = s
        .pack_runs
        .lock()
        .unwrap()
        .get(&(owner.clone(), id.clone()))
        .cloned()
        .unwrap_or_else(|| {
            json!({
                "run_id": null,
                "status": "idle",
                "stage": "idle",
                "label": "",
                "done": 0,
                "total": 0,
                "percent": 0,
                "result": null,
                "error": null
            })
        });
    // While syncing materials, enrich live lesson counts from batch_state.
    if current["status"] == "running" && current["stage"] == "sync_materials" {
        let db = s.store.lock().map_err(|_| INTERNAL)?;
        if let Ok(b) = batch_state(&db, &owner, &id) {
            let total = b["total"].as_u64().unwrap_or(0);
            let done = b["completed"].as_u64().unwrap_or(0)
                + b["partial"].as_u64().unwrap_or(0)
                + b["no_recording"].as_u64().unwrap_or(0)
                + b["failed"].as_u64().unwrap_or(0);
            if let Some(pct) = (done * 45).checked_div(total) {
                let pct = pct.clamp(4, 45);
                current["done"] = json!(done);
                current["total"] = json!(total);
                current["percent"] = json!(pct);
                current["label"] = json!(format!("正在并行获取课堂材料（{done} / {total} 讲）"));
            }
        }
    }
    Ok(Json(current))
}

pub(in crate::bridge) async fn run_start(
    State(s): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<Value>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let cid = id.clone();
    let Json(owner_val) = account(s.clone(), move |db, o| {
        db.get(o, Kind::Course, &cid)?.ok_or(MISSING)?;
        Ok(json!(o))
    })
    .await?;
    let owner = text(&owner_val).to_owned();
    let payload = input?.0;
    {
        let runs = s.pack_runs.lock().unwrap();
        if let Some(existing) = runs.get(&(owner.clone(), id.clone())) {
            if existing["status"] == "running" {
                return Ok((StatusCode::ACCEPTED, Json(existing.clone())));
            }
        }
    }
    let run_id = token();
    let initial = json!({
        "run_id": run_id,
        "status": "running",
        "stage": "sync_materials",
        "label": "正在检查课程材料…",
        "done": 0,
        "total": 0,
        "percent": 4,
        "result": null,
        "error": null
    });
    set_run(&s, &owner, &id, initial.clone());
    let shared = s.clone();
    std::thread::spawn(move || {
        let root = shared.data_directory.clone();
        let can_fetch = shared.auth.can_fetch_course(&owner);
        let force_sync = payload
            .get("sync_before_export")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut export_payload = payload.clone();
        if let Some(obj) = export_payload.as_object_mut() {
            obj.remove("sync_before_export");
        }
        // Stage 1: fetch missing/unfetched lessons automatically when online.
        let batch = {
            let db = shared.store.lock().unwrap();
            batch_state(&db, &owner, &id)
        };
        let Ok(batch) = batch else {
            set_run(
                &shared,
                &owner,
                &id,
                json!({"run_id":run_id,"status":"failed","stage":"error","label":"读取材料失败","done":0,"total":0,"percent":0,"error":"无法读取批量获取进度"}),
            );
            return;
        };
        let need_fetch = batch["total"] == 0
            || rows(&batch["lessons"])
                .iter()
                .any(|l| matches!(text(&l["status"]), "pending" | "failed" | "fetching"));
        let has_material = rows(&batch["lessons"]).iter().any(|l| {
            [
                "has_transcript",
                "has_slides",
                "has_summary",
                "has_chapters",
            ]
            .iter()
            .any(|k| l[*k] == true)
        });
        if force_sync
            && need_fetch
            && !can_fetch
            && !has_material
            && shared.auth.status()["logged_in"] == true
        {
            set_run(
                &shared,
                &owner,
                &id,
                json!({"run_id":run_id,"status":"failed","stage":"error","label":"获取材料失败","done":0,"total":0,"percent":0,"error":"录播授权不可用，请重新登录"}),
            );
            return;
        }
        if force_sync && can_fetch && need_fetch {
            set_run(
                &shared,
                &owner,
                &id,
                json!({
                    "run_id": run_id,
                    "status": "running",
                    "stage": "sync_materials",
                    "label": "正在并行获取课堂材料…",
                    "done": 0,
                    "total": 0,
                    "percent": 6,
                    "result": null,
                    "error": null
                }),
            );
            if let Err(err_msg) =
                shared
                    .sync
                    .run_batch_sync(&owner, &id, Batch::default(), root.clone())
            {
                set_run(
                    &shared,
                    &owner,
                    &id,
                    json!({
                        "run_id": run_id,
                        "status": "failed",
                        "stage": "error",
                        "label": "获取材料失败",
                        "done": 0,
                        "total": 0,
                        "percent": 0,
                        "result": null,
                        "error": err_msg
                    }),
                );
                return;
            }
        }
        // Stage 2: if slides PDF is requested, concurrently cache any missing PPT images with live counts.
        let (wants_pdf, allowed_ids) = {
            let db = shared.store.lock().unwrap();
            let saved = db
                .get(&owner, Kind::Meta, &format!("pack_config:{id}"))
                .ok()
                .flatten();
            resolve_slide_cache_plan(saved.as_ref(), &export_payload)
        };
        if wants_pdf {
            let missing_urls: Vec<String> = {
                let db = shared.store.lock().unwrap();
                let mut seen = std::collections::HashSet::new();
                let mut urls = Vec::new();
                if let Ok(lessons) = db.list(&owner, Kind::Lesson) {
                    for l in lessons.into_iter().filter(|l| l["course_id"] == id) {
                        let lid = text(&l["id"]);
                        if let Some(ref allowed) = allowed_ids {
                            if !allowed.iter().any(|x| x == lid) {
                                continue;
                            }
                        }
                        if let Ok(Some(m)) = db.get(&owner, Kind::Material, lid) {
                            for slide in rows(&m["slides"]) {
                                let u = text(&slide["url"]);
                                if u.starts_with("https://resource.msa.buaa.edu.cn/")
                                    && !slide_path(&root, &owner, u).exists()
                                    && seen.insert(u.to_owned())
                                {
                                    urls.push(u.to_owned());
                                }
                            }
                        }
                    }
                }
                urls
            };
            if !missing_urls.is_empty() {
                cache_slides_with_progress(&root, &owner, missing_urls, |done, total| {
                    let pct = 45 + ((done * 35) / total.max(1));
                    set_run(
                        &shared,
                        &owner,
                        &id,
                        json!({
                            "run_id": run_id,
                            "status": "running",
                            "stage": "cache_slides",
                            "label": format!("正在并行下载 PPT 课件（{done} / {total} 张）"),
                            "done": done,
                            "total": total,
                            "percent": pct,
                            "result": null,
                            "error": null
                        }),
                    );
                });
            }
        }
        // Stage 3: package files (deduplicated PDF + per-lesson Markdown + ZIP).
        set_run(
            &shared,
            &owner,
            &id,
            json!({
                "run_id": run_id,
                "status": "running",
                "stage": "packaging",
                "label": if wants_pdf { "正在生成去重课件 PDF 并打包…" } else { "正在按课次打包资料…" },
                "done": 0,
                "total": 0,
                "percent": 86,
                "result": null,
                "error": null
            }),
        );
        let outcome = export_pack_with_store(
            &shared.store,
            &owner,
            &id,
            &root,
            export_payload,
            |event| {
                let (label, done, total, percent) = match event {
                    PackProgress::Pdf { done, total } => (
                        format!("正在生成去重课件 PDF（{done} / {total} 讲）"),
                        done,
                        total,
                        86 + 11 * done / total,
                    ),
                    PackProgress::Packaging => ("正在打包资料…".to_owned(), 0, 0, 98),
                };
                set_run(
                    &shared,
                    &owner,
                    &id,
                    json!({"run_id":run_id,"status":"running","stage":"packaging","label":label,"done":done,"total":total,"percent":percent,"result":null,"error":null}),
                );
            },
        );
        match outcome {
            Ok(res) => set_run(
                &shared,
                &owner,
                &id,
                json!({
                    "run_id": run_id,
                    "status": "completed",
                    "stage": "done",
                    "label": "资料包已生成",
                    "done": 1,
                    "total": 1,
                    "percent": 100,
                    "result": res,
                    "error": null
                }),
            ),
            Err(err) => set_run(
                &shared,
                &owner,
                &id,
                json!({
                    "run_id": run_id,
                    "status": "failed",
                    "stage": "error",
                    "label": "导出失败",
                    "done": 0,
                    "total": 0,
                    "percent": 0,
                    "result": null,
                    "error": err.1
                }),
            ),
        }
    });
    Ok((StatusCode::ACCEPTED, Json(initial)))
}

fn resolve_slide_cache_plan(saved: Option<&Value>, payload: &Value) -> (bool, Option<Vec<String>>) {
    let effective_format = payload
        .get("format")
        .and_then(Value::as_str)
        .or_else(|| saved.and_then(|s| s.get("format")).and_then(Value::as_str))
        .unwrap_or("zip");
    let effective_preset = payload
        .get("preset")
        .and_then(Value::as_str)
        .or_else(|| saved.and_then(|s| s.get("preset")).and_then(Value::as_str))
        .unwrap_or("exam_review");
    let custom_include_slides = payload
        .get("custom")
        .and_then(|c| c.get("include_slides_pdf"))
        .and_then(Value::as_bool)
        .or_else(|| {
            saved
                .and_then(|s| s.get("custom"))
                .and_then(|c| c.get("include_slides_pdf"))
                .and_then(Value::as_bool)
        })
        .unwrap_or(false);
    let wants_pdf = effective_format == "pdf"
        || effective_preset == "full"
        || (effective_preset == "custom" && custom_include_slides);
    let allowed_ids = if effective_preset == "custom" {
        let raw = payload
            .get("custom")
            .and_then(|c| c.get("lesson_ids"))
            .or_else(|| {
                saved
                    .and_then(|s| s.get("custom"))
                    .and_then(|c| c.get("lesson_ids"))
            });
        raw.and_then(Value::as_array)
            .filter(|arr| !arr.is_empty())
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
    } else {
        None
    };
    (wants_pdf, allowed_ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slide_cache_plan_covers_full_preset_and_saved_config() {
        assert_eq!(
            resolve_slide_cache_plan(None, &json!({"preset": "full", "format": "zip"})),
            (true, None)
        );
        assert_eq!(
            resolve_slide_cache_plan(
                Some(&json!({"preset": "full", "format": "zip"})),
                &json!({})
            ),
            (true, None)
        );
        assert_eq!(
            resolve_slide_cache_plan(
                Some(&json!({
                    "preset": "custom",
                    "format": "zip",
                    "custom": {"include_slides_pdf": true, "lesson_ids": ["l1"]}
                })),
                &json!({"preset": "exam_review"})
            ),
            (false, None)
        );
        assert_eq!(
            resolve_slide_cache_plan(
                None,
                &json!({
                    "preset": "custom",
                    "format": "zip",
                    "custom": {"include_slides_pdf": true, "lesson_ids": ["l1", "l2"]}
                })
            ),
            (true, Some(vec!["l1".into(), "l2".into()]))
        );
        assert_eq!(
            resolve_slide_cache_plan(None, &json!({"preset": "light", "format": "pdf"})),
            (true, None)
        );
    }
}
