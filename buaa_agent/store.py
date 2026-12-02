import json
import sqlite3
import threading
from datetime import datetime, timezone
from pathlib import Path


def now():
    return datetime.now(timezone.utc).isoformat()


class Store:
    """One local account per data directory; each row is scoped to that account."""

    def __init__(self, directory: Path):
        self.directory = directory
        directory.mkdir(parents=True, exist_ok=True, mode=0o700)
        directory.chmod(0o700)
        self.lock = threading.RLock()
        self.db = sqlite3.connect(directory / "learning.sqlite3", check_same_thread=False)
        self.db.row_factory = sqlite3.Row
        with self.db:
            self.db.executescript("""
            PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS records(
              owner TEXT NOT NULL, kind TEXT NOT NULL, id TEXT NOT NULL,
              body TEXT NOT NULL, updated TEXT NOT NULL,
              PRIMARY KEY(owner,kind,id));
            CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            """)
        (directory / "learning.sqlite3").chmod(0o600)

    def put(self, owner, kind, identifier, body):
        with self.lock, self.db:
            self.db.execute(
                "INSERT INTO records VALUES(?,?,?,?,?) ON CONFLICT(owner,kind,id) "
                "DO UPDATE SET body=excluded.body,updated=excluded.updated",
                (owner, kind, str(identifier), json.dumps(body, ensure_ascii=False), now()),
            )

    def put_if_absent(self, owner, kind, identifier, body):
        with self.lock, self.db:
            inserted = self.db.execute(
                "INSERT INTO records VALUES(?,?,?,?,?) ON CONFLICT(owner,kind,id) DO NOTHING",
                (owner, kind, str(identifier), json.dumps(body, ensure_ascii=False), now()),
            )
            return inserted.rowcount == 1

    def get(self, owner, kind, identifier, default=None):
        with self.lock:
            row = self.db.execute(
                "SELECT body FROM records WHERE owner=? AND kind=? AND id=?",
                (owner, kind, str(identifier)),
            ).fetchone()
        return json.loads(row[0]) if row else default

    def remove(self, owner, kind, identifier):
        with self.lock, self.db:
            self.db.execute("DELETE FROM records WHERE owner=? AND kind=? AND id=?", (owner, kind, str(identifier)))

    def list(self, owner, kind):
        with self.lock:
            rows = self.db.execute(
                "SELECT body FROM records WHERE owner=? AND kind=? ORDER BY updated DESC,id",
                (owner, kind),
            ).fetchall()
        return [json.loads(row[0]) for row in rows]

    def recent(self, owner, kind, limit):
        with self.lock:
            rows = self.db.execute(
                "SELECT id,body,updated FROM records WHERE owner=? AND kind=? "
                "ORDER BY updated DESC,id LIMIT ?", (owner, kind, limit),
            ).fetchall()
        return [{"id": row["id"], "updated": row["updated"], "body": json.loads(row["body"])}
                for row in rows]

    def replay_usage(self, owner, scope, conversation=None):
        with self.lock:
            rows = self.db.execute(
                """SELECT json_extract(body,'$.model') AS model,
                          json_extract(body,'$.context_window') AS window,
                          json_array_length(body,'$.requests') AS requests,
                          json_extract(body,'$.model_requests') AS usage
                     FROM records WHERE owner=? AND kind='replay_request'
                      AND json_extract(body,'$.conversation') IS ?
                      AND (? IS NOT NULL OR json_extract(body,'$.scope')=?)
                    ORDER BY COALESCE(json_extract(body,'$.started_at'),updated) DESC,id""",
                (owner, conversation, conversation, scope),
            ).fetchall()
        return [{**dict(row), "usage": reversed(json.loads(row["usage"] or "[]"))} for row in rows]

    def replay_turns(self, owner, scopes, conversation, *, before=None, related_course=None, lesson=None,
                     limit=3, oldest=False):
        with self.lock:
            rows = self.db.execute(
                """SELECT id,body FROM records
                    WHERE owner=? AND kind='replay_question'
                      AND (
                          json_extract(body,'$.scope') IN (SELECT value FROM json_each(?))
                          OR (
                              json_extract(body,'$.scope')=?
                              AND COALESCE(json_array_length(body,'$.required_lessons'),0)<=1
                              AND COALESCE(json_array_length(body,'$.attachments'),0)=0
                              AND json_extract(body,'$.attachment_set') IS NULL
                              AND (
                                  json_extract(body,'$.focus_lesson')=?
                                  OR EXISTS (
                                      SELECT 1 FROM json_each(body,'$.citations') AS item
                                       WHERE json_extract(item.value,'$.lesson_id')=?
                                  )
                              )
                              AND NOT EXISTS (
                                  SELECT 1 FROM json_each(body,'$.citations') AS item
                                   WHERE json_extract(item.value,'$.lesson_id') IS NOT ?
                              )
                          )
                      )
                      AND json_extract(body,'$.conversation') IS ?
                      AND COALESCE(json_extract(body,'$.model_info'),0)=0
                      AND (? IS NULL OR updated < (
                          SELECT updated FROM records WHERE owner=? AND kind='replay_question' AND id=?
                      ))
                    ORDER BY CASE WHEN ? THEN updated END ASC,updated DESC,id LIMIT ?""",
                (owner, json.dumps(scopes), related_course, lesson, lesson, lesson, conversation, before, owner, before,
                 oldest, limit),
            ).fetchall()
        return [{**json.loads(row["body"]), "id": row["id"]} for row in (rows if oldest else reversed(rows))]

    def replay_attachment_sets(self, owner, scope, conversation):
        with self.lock:
            rows = self.db.execute(
                """SELECT json_extract(body, '$.attachment_set') AS attachment_set
                     FROM records WHERE owner=? AND kind='replay_question'
                      AND json_extract(body, '$.scope')=? AND json_extract(body, '$.conversation')=?
                      AND json_extract(body, '$.attachment_set') IS NOT NULL
                    GROUP BY attachment_set ORDER BY MAX(updated) DESC, attachment_set""",
                (owner, scope, conversation),
            ).fetchall()
        return [row["attachment_set"] for row in rows]

    def pending_replay_materials(self, owner, *, recheck_all=False):
        with self.lock:
            rows = self.db.execute(
                """SELECT m.id FROM records m LEFT JOIN records r
                     ON r.owner=m.owner AND r.kind='replay_index' AND r.id=m.id
                    WHERE m.owner=? AND m.kind='materials' AND json_array_length(m.body,'$.segments')>0
                      AND (? OR r.id IS NULL OR json_extract(r.body,'$.status') NOT IN ('ready','manual')
                           OR json_extract(r.body,'$.material_digest') IS NOT json_extract(m.body,'$.digest'))
                    ORDER BY m.updated DESC""", (owner, recheck_all),
            ).fetchall()
        return [row["id"] for row in rows]

    def setting(self, key, default=None):
        with self.lock:
            row = self.db.execute("SELECT value FROM settings WHERE key=?", (key,)).fetchone()
        return json.loads(row[0]) if row else default

    def set_setting(self, key, value):
        with self.lock, self.db:
            self.db.execute(
                "INSERT INTO settings VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                (key, json.dumps(value, ensure_ascii=False)),
            )

    def close(self):
        self.db.close()
