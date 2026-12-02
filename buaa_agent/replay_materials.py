"""Adapters for existing local BUAA Learn replay exports."""

import hashlib
import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import unicodedata
from collections import Counter
from contextlib import closing
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path

TIME = re.compile(r"(?<!\d)(\d{2,}):(\d{2}):(\d{2})(?!\d)")
TRANSCRIPT_LINE = re.compile(r"^\[(.*?)–(.*?)\] (.*)$")
EMAIL = re.compile(r"[\w.+-]+@[\w.-]+\.[A-Za-z]{2,}")
PHONE = re.compile(
    r"(?<!\d)(?:\+?86[ -]?)?(?:1[3-9]\d(?:[ -]?\d{4}){2}|0\d{2,3}[ -]?\d{7,8})(?!\d)"
)
COVER_COURSE = re.compile(r"《([^》\n]{2,60})》\s*课程")


@dataclass(frozen=True)
class CoursewarePage:
    chapter: int
    number: int
    text: str
    diagram: bool
    ocr: str | None


@dataclass(frozen=True)
class Capture:
    number: int
    times: tuple[int, ...]
    ocr: str | None
    omitted_visits: int = 0


def readonly(path):
    db = sqlite3.connect(Path(path).resolve().as_uri() + "?mode=ro", uri=True)
    db.row_factory = sqlite3.Row
    db.execute("PRAGMA query_only=ON")
    return db


def cached_transcript(path, lesson):
    with closing(readonly(path)) as db:
        rows = db.execute(
            """SELECT m.body, json_extract(l.body, '$.course_name') AS course
                 FROM records m LEFT JOIN records l
                   ON l.owner=m.owner AND l.id=m.id AND l.kind='lesson'
                WHERE m.kind='materials' AND m.id=?""", (lesson,)
        ).fetchall()
    if len(rows) != 1:
        raise ValueError("本地缓存中应有一条对应课次的材料记录")
    material = json.loads(rows[0]["body"])
    times = [row["start"] for row in material["slides"]]
    return material["segments"], material["duration"], times, rows[0]["course"]


def seconds(match):
    hours, minutes, secs = map(int, match.groups())
    if minutes >= 60 or secs >= 60:
        raise ValueError("时间戳格式无效")
    return hours * 3600 + minutes * 60 + secs


def exported_transcript(path):
    result = []
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        row = TRANSCRIPT_LINE.fullmatch(line)
        if not row and result:
            result[-1]["text"] += "\n" + line
            continue
        if not row:
            raise ValueError("课堂文本应使用 BUAA Learn 的带时间戳导出格式")
        start, end, text = row.groups()
        start, end = TIME.fullmatch(start), TIME.fullmatch(end)
        if not start or not end:
            raise ValueError("课堂文本时间戳格式无效")
        result.append({
            "id": f"s{len(result)}",
            "start": seconds(start),
            "end": seconds(end),
            "text": text,
        })
    return result


def clean_text(text):
    text = unicodedata.normalize("NFKC", text)
    text = "".join(
        char for char in text
        if char in "\r\n\t" or unicodedata.category(char) not in {"Co", "Cc"}
    )
    text = EMAIL.sub(" ", PHONE.sub(" ", text))
    return "\n".join(line.strip() for line in text.splitlines() if line.strip())


def comparable(text):
    return "".join(char for char in text.casefold() if char.isalnum())


def macos_pinyin():
    """Use the system transliterator when pypinyin is unavailable on macOS."""
    import ctypes as c

    system = c.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
    utf8 = 0x08000100
    for name, arguments, result in (
        ("CFStringCreateWithCString", [c.c_void_p, c.c_char_p, c.c_uint32], c.c_void_p),
        ("CFStringCreateMutableCopy", [c.c_void_p, c.c_long, c.c_void_p], c.c_void_p),
        ("CFStringTransform", [c.c_void_p, c.c_void_p, c.c_void_p, c.c_bool], c.c_bool),
        ("CFStringGetLength", [c.c_void_p], c.c_long),
        ("CFStringGetCString", [c.c_void_p, c.c_char_p, c.c_long, c.c_uint32], c.c_bool),
        ("CFRelease", [c.c_void_p], None),
    ):
        function = getattr(system, name)
        function.argtypes, function.restype = arguments, result
    mandarin = c.c_void_p.in_dll(system, "kCFStringTransformMandarinLatin")
    strip_marks = c.c_void_p.in_dll(system, "kCFStringTransformStripDiacritics")

    def convert(text):
        source = system.CFStringCreateWithCString(None, text.encode(), utf8)
        if not source:
            return ""
        buffer = system.CFStringCreateMutableCopy(None, 0, source)
        system.CFRelease(source)
        if not buffer:
            return ""
        try:
            if not system.CFStringTransform(buffer, None, mandarin, False):
                return ""
            if not system.CFStringTransform(buffer, None, strip_marks, False):
                return ""
            encoded = c.create_string_buffer(4 * system.CFStringGetLength(buffer) + 1)
            if not system.CFStringGetCString(buffer, encoded, len(encoded), utf8):
                return ""
            return comparable(encoded.value.decode())
        finally:
            system.CFRelease(buffer)

    return convert


def open_pdf(path):
    try:
        from pypdfium2 import PdfDocument, PdfiumError
    except ImportError as exc:
        raise ValueError("处理回放 PDF 需要安装项目的 replay 依赖") from exc
    try:
        return PdfDocument(path)
    except PdfiumError as exc:
        raise ValueError("无法打开本地 PDF") from exc


def render_for_ocr(page, ocr, footer=0):
    bitmap = page.render(scale=1.5, crop=(0, footer, 0, 0))
    try:
        return clean_text(ocr(bitmap.to_pil()))
    finally:
        bitmap.close()


def courseware_pages(path, chapter, ocr, course_name=None):
    pages = []
    with open_pdf(path) as pdf:
        for number, page in enumerate(pdf, 1):
            try:
                textpage = page.get_textpage()
                text = textpage.get_text_bounded()
                if number == 1 and course_name and (title := COVER_COURSE.search(text)):
                    if comparable(title[1]) != comparable(course_name):
                        raise ValueError("教师课件封面标注的课程与当前回放课程不一致")
                footer = textpage.get_text_bounded(top=page.get_height() * 0.08).strip()
                if footer == str(number) and text.rstrip().endswith("\n" + footer):
                    text = text.rstrip().rsplit("\n", 1)[0]
                text = clean_text(text)
                diagram = len("".join(text.split())) < 20
                ocr_text = render_for_ocr(page, ocr) if diagram and ocr else None
                pages.append(CoursewarePage(chapter, number, text, diagram, ocr_text))
            finally:
                page.close()
    return pages


def screenshot_pages(path, ocr):
    captures = []
    with open_pdf(path) as pdf:
        for number, page in enumerate(pdf, 1):
            try:
                # BUAA Learn keeps the timestamp strip beneath the image.
                footer = page.get_textpage().get_text_bounded(top=22)
                times = tuple(seconds(match) for match in TIME.finditer(footer))
                if not times:
                    raise ValueError(f"截图 PDF 第 {number} 页缺少 BUAA Learn 时间戳")
                omitted = re.search(r"\(\+(\d+)\)", footer)
                captures.append(Capture(
                    number, times, render_for_ocr(page, ocr, footer=22) if ocr else None,
                    int(omitted[1]) if omitted else 0,
                ))
            finally:
                page.close()
    return captures


def versioned_ocr(executable, language=None):
    """Invoke Tesseract or the macOS Vision helper using only standard streams."""
    executable = list(executable) if isinstance(executable, (list, tuple)) else [str(executable)]
    engine = "本地 Tesseract" if language else "本地 Vision OCR"
    try:
        revision = subprocess.run(
            [*executable, "--version"], check=True, capture_output=True, timeout=10
        ).stdout.decode("utf-8", errors="replace").splitlines()[0]
    except (OSError, subprocess.SubprocessError, IndexError) as exc:
        raise ValueError(f"无法启动{engine}") from exc
    command = [*executable, "stdin", "stdout", "-l", language, "--psm", "11"] if language else executable

    def recognize(image):
        from io import BytesIO

        body = BytesIO()
        image.save(body, "PNG")
        try:
            result = subprocess.run(
                command, input=body.getvalue(), capture_output=True, check=True, timeout=45,
            )
        except (OSError, subprocess.SubprocessError) as exc:
            raise ValueError(f"{engine} 识别失败") from exc
        return result.stdout.decode("utf-8")

    return recognize, f"{revision} ({language})" if language else revision


@lru_cache(maxsize=4)
def local_ppt_ocr(vision, tesseract):
    script = Path(__file__).resolve().parent.parent / "scripts" / "replay_vision_ocr.swift"
    try:
        if vision:
            return versioned_ocr(vision)
        if tesseract or (tesseract := shutil.which("tesseract")):
            return versioned_ocr(tesseract, "chi_sim+eng")
        if sys.platform == "darwin" and script.is_file() and shutil.which("swift"):
            subprocess.run(["xcode-select", "-p"], capture_output=True, check=True, timeout=5)
            return versioned_ocr(["swift", str(script)])
    except (ValueError, OSError, subprocess.SubprocessError):
        pass
    return None


def read_cached_ppt_ocr(store, owner, lesson, start):
    """Recognize the school screenshot for a unique cached timestamp and reuse it by source URL."""
    from httpx import Client

    from .portal import PortalError
    from .slide_export import decode_image, download_image

    materials = store.get(owner, "materials", lesson, {})
    urls = {slide["url"] for slide in materials.get("slides", []) if int(slide["start"]) == start}
    if len(urls) != 1:
        return None
    engine = local_ppt_ocr(os.getenv("BUAA_REPLAY_VISION", ""), os.getenv("BUAA_REPLAY_OCR", ""))
    if not engine:
        return None
    url = urls.pop()
    recognize, version = engine
    key = hashlib.sha256(json.dumps((lesson, url, version)).encode()).hexdigest()
    cached = store.get(owner, "replay_ppt_ocr", key)
    if cached is not None:
        return cached["text"]
    try:
        with Client(timeout=10, follow_redirects=False, trust_env=False) as client:
            image = decode_image(download_image(client, {"url": url}))
        with image:
            text = clean_text(recognize(image))
    except (PortalError, OSError, ValueError):
        return None
    store.put(owner, "replay_ppt_ocr", key, {"text": text})
    return text


def contained(left, right):
    if len(left) < 2 or len(right) < 2:
        return 0.0
    a = Counter(zip(left, left[1:]))
    b = Counter(zip(right, right[1:]))
    return sum((a & b).values()) / (len(left) - 1)
