"""Verify the M0 sample using only local files and a read-only SQLite connection."""

import argparse
import json
import re
import sqlite3
from collections import Counter
from contextlib import closing
from pathlib import Path
from statistics import median

import pymupdf

TIME_LABEL = re.compile(r"\b(\d{2}):(\d{2}):(\d{2})\b")
LOW_TEXT_PAGES = (
    2, 3, 20, 24, 41, 47, 49, 50, 51, 63, 66, 67, 68, 69, 70, 71, 72, 73,
    86, 129, 134, 184, 195,
)
ANIMATION_RANGES = ((25, 28), (49, 53), (66, 73), (89, 92), (105, 108), (116, 122))


def read_sample(database):
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as db:
        db.execute("PRAGMA query_only=ON")
        rows = db.execute(
            """
            SELECT m.body, p.body
              FROM records AS m
              JOIN records AS p ON p.owner = m.owner AND p.id = m.id
             WHERE m.kind = 'materials' AND p.kind = 'slides_pdf'
               AND json_array_length(m.body, '$.segments') = 2977
               AND json_array_length(m.body, '$.slides') = 79
            """
        ).fetchall()
    if len(rows) != 1:
        raise SystemExit(f"应有一条 2,977 条字幕 / 79 张截图的记录，实际有 {len(rows)} 条")
    materials, export = map(json.loads, rows[0])
    return materials, export


def timestamps(text):
    return [int(h) * 3600 + int(m) * 60 + int(s) for h, m, s in TIME_LABEL.findall(text)]


def check_replay(database, screenshot_pdf):
    materials, export = read_sample(database)
    segments, slides, duration = materials["segments"], materials["slides"], materials["duration"]
    assert all(row.keys() == {"id", "start", "end", "text"} for row in segments)
    assert all(row.keys() == {"id", "start", "url"} for row in slides)
    assert all(0 <= row["start"] <= row["end"] <= duration for row in segments)
    assert all(0 <= row["start"] <= duration for row in slides)
    assert (export["original_count"], export["slide_count"], export["duplicate_count"]) == (79, 72, 7)

    with pymupdf.open(screenshot_pdf) as pdf:
        bookmarks = pdf.get_toc()
        footer_times = [timestamps(page.get_text()) for page in pdf]
        assert len(bookmarks) == len(pdf) == 72
        assert all(page.get_image_info() for page in pdf)
        assert [page for _, _, page in bookmarks] == list(range(1, 73))
        first_occurrences = [timestamps(label)[0] for _, label, _ in bookmarks]
        assert all(a < b for a, b in zip(first_occurrences, first_occurrences[1:]))
        assert [times[0] for times in footer_times] == first_occurrences
        assert Counter(t for times in footer_times for t in times) == Counter(
            int(row["start"]) for row in slides
        )
    print(f"回放样本通过：{duration} 秒，{len(segments)} 条字幕，79 个截图时间点对应 72 页")


def check_courseware(courseware_pdf):
    with pymupdf.open(courseware_pdf) as pdf:
        texts = [page.get_text(sort=True) for page in pdf]
        lengths = [len(re.sub(r"\s+", "", text)) for text in texts]
        assert len(pdf) == 195
        assert all((page.rect.width, page.rect.height) == (960, 540) for page in pdf)
        assert (median(lengths), max(lengths)) == (97, 418)
        assert tuple(i for i, size in enumerate(lengths, 1) if size < 20) == LOW_TEXT_PAGES
        assert sum("\ue000" <= char <= "\uf8ff" for text in texts for char in text) == 140
        assert all("\ufffd" not in text for text in texts)
        assert re.search(r"\b\d{3}-\d{4}-\d{4}\b", texts[0])
        assert re.search(r"[\w.+-]+@[\w.-]+\.[a-zA-Z]{2,}", texts[0])
        assert re.search(r"(?:^|\n)\s*86\s*$", texts[85])
        assert lengths[65] == 10 and pdf[65].get_image_info()

        for first, last in ANIMATION_RANGES:
            indices = range(first - 1, last)
            titles = {texts[i].strip().splitlines()[0] for i in indices}
            renders = {
                pdf[i].get_pixmap(matrix=pymupdf.Matrix(0.4, 0.4)).digest for i in indices
            }
            assert len(titles) == 1 and len(renders) == len(indices)
    print("章课件样本通过：195 页，23 页低文字量，6 组同标题候选页有画面变化")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--database", required=True, type=Path)
    parser.add_argument("--screenshot-pdf", required=True, type=Path)
    parser.add_argument("--courseware-pdf", required=True, type=Path)
    args = parser.parse_args()
    check_replay(args.database, args.screenshot_pdf)
    check_courseware(args.courseware_pdf)


if __name__ == "__main__":
    main()
