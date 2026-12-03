"""Extract text from files attached to a replay question."""

import binascii
from base64 import b64decode
from pathlib import PurePosixPath
from threading import Lock

from pydantic import BaseModel, Field

from .learning import LearningError
from .replay_materials import clean_text, open_pdf

MAX_FILES = 4
MAX_FILE_BYTES = 8 * 1024 * 1024
MAX_ENCODED_LENGTH = 4 * ((MAX_FILE_BYTES + 2) // 3)
TEXT_EXTENSIONS = {".txt", ".md", ".csv"}
PDF_LOCK = Lock()
CHUNK_LENGTH = 1200
CHUNK_OVERLAP = 100


class AttachmentUpload(BaseModel):
    name: str = Field(min_length=1, max_length=255)
    data: str = Field(min_length=1, max_length=MAX_ENCODED_LENGTH)


def extract_attachments(uploads):
    attachments = {}
    for index, upload in enumerate(uploads, 1):
        filename = PurePosixPath(upload.name.replace("\\", "/")).name
        extension = PurePosixPath(filename).suffix.lower()
        name = " ".join(clean_text(filename).split()) or f"附件 {index}"
        try:
            data = b64decode(upload.data, validate=True)
        except (binascii.Error, ValueError):
            raise LearningError(f"无法读取附件「{name}」") from None
        if len(data) > MAX_FILE_BYTES:
            raise LearningError(f"附件「{name}」超过 8 MB")
        if extension == ".pdf":
            try:
                pages = pdf_text(data)
            except (ValueError, RuntimeError, OSError) as exc:
                raise LearningError(f"无法读取 PDF「{name}」 · {exc}") from None
        elif extension in TEXT_EXTENSIONS:
            try:
                pages = [(None, clean_text(data.decode("utf-8-sig")))]
            except UnicodeDecodeError:
                raise LearningError(f"请把「{name}」保存为 UTF-8 后重新添加") from None
        else:
            raise LearningError("附件支持 PDF、TXT、Markdown 和 CSV")
        pages = [(page, content) for page, content in pages if content]
        if not pages:
            raise LearningError(f"附件「{name}」没有可提取的文字")
        attachments[f"A{index}"] = {"name": name, "pages": pages}
    return attachments


def pdf_text(data):
    with PDF_LOCK, open_pdf(data) as pdf:
        pages = []
        for number, page in enumerate(pdf, 1):
            try:
                textpage = page.get_textpage()
                try:
                    pages.append((number, clean_text(textpage.get_text_bounded())))
                finally:
                    textpage.close()
            finally:
                page.close()
        return pages


def attachment_chunks(pages):
    for page, content in pages:
        for offset in range(0, max(1, len(content) - CHUNK_OVERLAP), CHUNK_LENGTH - CHUNK_OVERLAP):
            yield page, content[offset:offset + CHUNK_LENGTH]
