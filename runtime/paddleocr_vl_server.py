"""Local CUDA FastAPI inference server for PaddleOCR-VL-1.8 (Transformers >= 5.27)."""

from __future__ import annotations

import argparse
import base64
import gc
import html
import io
import os
import re
import sys
import threading
import time
from typing import Any

# Limit CPU OpenMP/MKL arena bloat when only lightweight pre/post-processing uses CPU
os.environ.setdefault("OMP_NUM_THREADS", "2")
os.environ.setdefault("MKL_NUM_THREADS", "2")
os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")

import torch
import uvicorn
from fastapi import FastAPI, HTTPException
from PIL import Image
from pydantic import BaseModel
from transformers import AutoModelForImageTextToText, AutoProcessor

LOC_RE = re.compile(r"<\|LOC_(\d+)\|>")
SPECIAL_TOKEN_RE = re.compile(r"(?:<\|[^|>]+\|>|</s>|<s>|<pad>|<unk>)")

TASK_PROMPTS = {
    "ocr": "OCR:",
    "spotting": "Spotting:",
    "table": "Table Recognition:",
    "formula": "Formula Recognition:",
}

TASK_MAX_TOKENS = {
    "ocr": 1536,
    "spotting": 2048,
    "table": 2048,
    "formula": 1024,
}


class OcrRequest(BaseModel):
    image_base64: str
    task: str = "spotting"
    max_new_tokens: int | None = None


class EngineState:
    def __init__(self, model_dir: str, dtype_name: str) -> None:
        self.model_dir = model_dir
        self.dtype_name = dtype_name
        self.status = "loading"
        self.error: str | None = None
        self.device = "cuda" if torch.cuda.is_available() else "cpu"
        self.load_ms = 0
        self.processor: Any = None
        self.model: Any = None
        self.lock = threading.Lock()

    def load(self) -> None:
        t0 = time.perf_counter()
        if self.device == "cuda":
            torch_dtype = torch.bfloat16 if self.dtype_name == "bfloat16" else torch.float16
        else:
            torch_dtype = torch.float32

        try:
            self.processor = AutoProcessor.from_pretrained(
                self.model_dir,
                local_files_only=True,
            )
            self.model = AutoModelForImageTextToText.from_pretrained(
                self.model_dir,
                dtype=torch_dtype,
                low_cpu_mem_usage=True,
                local_files_only=True,
            )
        except Exception as native_err:
            # Fallback only if checkpoint requires custom remote processor code
            print(
                f"[paddleocr-vl] native load failed ({native_err}); retrying with trust_remote_code=True",
                file=sys.stderr,
                flush=True,
            )
            self.processor = AutoProcessor.from_pretrained(
                self.model_dir,
                local_files_only=True,
                trust_remote_code=True,
            )
            self.model = AutoModelForImageTextToText.from_pretrained(
                self.model_dir,
                dtype=torch_dtype,
                low_cpu_mem_usage=True,
                local_files_only=True,
                trust_remote_code=True,
            )

        self.model.to(self.device)
        self.model.eval()

        # Single warmup pass so first user screenshot avoids JIT/CUDA allocator latency
        dummy = Image.new("RGB", (64, 32), color=(255, 255, 255))
        self._infer_raw(dummy, "OCR:", 8)
        gc.collect()
        if self.device == "cuda":
            torch.cuda.empty_cache()
        self.load_ms = int((time.perf_counter() - t0) * 1000)
        self.status = "ready"
        print(
            f"[paddleocr-vl] ready on {self.device} in {self.load_ms}ms (vram={vram_used_mb()} MB)",
            flush=True,
        )

    def _infer_raw(self, image: Image.Image, prompt_text: str, max_new_tokens: int) -> str:
        messages = [
            {
                "role": "user",
                "content": [
                    {"type": "image", "image": image},
                    {"type": "text", "text": prompt_text},
                ],
            }
        ]
        inputs = None
        outputs = None
        generated = None
        try:
            inputs = self.processor.apply_chat_template(
                messages,
                add_generation_prompt=True,
                tokenize=True,
                return_dict=True,
                return_tensors="pt",
            )
            inputs = {
                k: v.to(self.device) if hasattr(v, "to") else v
                for k, v in inputs.items()
            }
            input_len = inputs["input_ids"].shape[-1]
            with torch.inference_mode():
                outputs = self.model.generate(
                    **inputs,
                    max_new_tokens=max_new_tokens,
                    do_sample=False,
                    use_cache=True,
                )
            generated = outputs[0][input_len:]
            return self.processor.decode(generated, skip_special_tokens=False)
        finally:
            del inputs, outputs, generated
            if self.device == "cuda":
                reserved = torch.cuda.memory_reserved()
                allocated = torch.cuda.memory_allocated()
                if reserved - allocated > 256 * 1024 * 1024:
                    torch.cuda.empty_cache()


def vram_used_mb() -> int:
    if not torch.cuda.is_available():
        return 0
    return int(torch.cuda.memory_allocated() // (1024 * 1024))


def strip_special_tokens(text: str) -> str:
    cleaned = SPECIAL_TOKEN_RE.sub("", text)
    return cleaned.strip()


def parse_spotting(raw: str, width: int, height: int) -> tuple[str, list[dict[str, Any]]]:
    blocks: list[dict[str, Any]] = []
    plain_lines: list[str] = []

    for line in raw.splitlines():
        locs = [int(v) for v in LOC_RE.findall(line)]
        text = strip_special_tokens(line)
        if not text:
            continue
        plain_lines.append(text)
        if len(locs) >= 4:
            pairs = [(locs[i], locs[i + 1]) for i in range(0, len(locs) - 1, 2)]
            xs = [p[0] for p in pairs]
            ys = [p[1] for p in pairs]
            x0 = max(0, min(width, round(min(xs) * width / 1000.0)))
            y0 = max(0, min(height, round(min(ys) * height / 1000.0)))
            x1 = max(x0 + 1, min(width, round(max(xs) * width / 1000.0)))
            y1 = max(y0 + 1, min(height, round(max(ys) * height / 1000.0)))
            blocks.append(
                {
                    "text": text,
                    "x": x0,
                    "y": y0,
                    "width": max(1, x1 - x0),
                    "height": max(1, y1 - y0),
                }
            )

    if not blocks and plain_lines:
        blocks.append(
            {
                "text": "\n".join(plain_lines),
                "x": 0,
                "y": 0,
                "width": max(1, width),
                "height": max(1, height),
            }
        )

    return "\n".join(plain_lines), blocks


def parse_otsl_table(raw: str) -> dict[str, Any]:
    """Parse PaddleOCR-VL OTSL table output (<fcel>/<ecel>/<lcel>/<ucel>/<xcel>/<nl>) into grid."""
    body = (
        raw.replace("<|endoftext|>", "")
        .replace("<|im_end|>", "")
        .replace("</s>", "")
        .replace("<s>", "")
        .strip()
    )
    token_re = re.compile(r"(<fcel>|<ecel>|<lcel>|<ucel>|<xcel>|<nl>)")
    parts = token_re.split(body)

    rows: list[list[str]] = []
    current_row: list[str] = []
    pending_tag: str | None = None

    def flush_cell(tag: str | None, text: str) -> None:
        if tag is None:
            return
        cleaned = strip_special_tokens(text).replace("\n", " ").strip()
        if tag in ("<fcel>", "<ecel>"):
            current_row.append(cleaned)
        elif tag in ("<lcel>", "<ucel>", "<xcel>"):
            # Span placeholders map cleanly to empty cell slot in plain grid export
            current_row.append("")

    for part in parts:
        if not part:
            continue
        if part == "<nl>":
            flush_cell(pending_tag, "")
            pending_tag = None
            if current_row:
                rows.append(current_row)
                current_row = []
        elif part in ("<fcel>", "<ecel>", "<lcel>", "<ucel>", "<xcel>"):
            flush_cell(pending_tag, "")
            pending_tag = part
        else:
            if pending_tag is not None:
                flush_cell(pending_tag, part)
                pending_tag = None

    if pending_tag is not None:
        flush_cell(pending_tag, "")
    if current_row:
        rows.append(current_row)

    # Fallback if model returned Markdown table directly
    if not rows and "|" in body:
        md_lines = [ln.strip() for ln in body.splitlines() if "|" in ln]
        for ln in md_lines:
            stripped = ln.strip("|").strip()
            if stripped and set(stripped.replace("|", "").replace("-", "").replace(":", "").strip()) == set():
                continue
            cells = [c.strip() for c in ln.strip("|").split("|")]
            if cells:
                rows.append(cells)

    col_count = max((len(r) for r in rows), default=0)
    if col_count == 0 or not rows:
        plain = strip_special_tokens(body)
        return {
            "rowCount": 1 if plain else 0,
            "colCount": 1 if plain else 0,
            "rows": [[plain]] if plain else [],
            "markdown": plain,
            "tsv": plain,
            "html": f"<table><tbody><tr><td>{html.escape(plain)}</td></tr></tbody></table>" if plain else "",
            "rawText": plain,
        }

    normalized = [r + [""] * (col_count - len(r)) for r in rows]
    tsv = "\n".join("\t".join(r) for r in normalized)

    def md_esc(cell: str) -> str:
        return cell.replace("|", "\\|")

    md_lines = ["| " + " | ".join(md_esc(c) for c in normalized[0]) + " |"]
    md_lines.append("| " + " | ".join("---" for _ in range(col_count)) + " |")
    for row in normalized[1:]:
        md_lines.append("| " + " | ".join(md_esc(c) for c in row) + " |")
    markdown = "\n".join(md_lines)

    html_rows = []
    for idx, row in enumerate(normalized):
        tag = "th" if idx == 0 else "td"
        cells_html = "".join(f"<{tag}>{html.escape(c)}</{tag}>" for c in row)
        html_rows.append(f"<tr>{cells_html}</tr>")
    html_str = "<table><tbody>" + "".join(html_rows) + "</tbody></table>"

    return {
        "rowCount": len(normalized),
        "colCount": col_count,
        "rows": normalized,
        "markdown": markdown,
        "tsv": tsv,
        "html": html_str,
        "rawText": tsv,
    }


def build_app(state: EngineState) -> FastAPI:
    app = FastAPI(title="OXO PaddleOCR-VL Local Server")

    @app.get("/health")
    def health() -> dict[str, Any]:
        return {
            "ok": state.status == "ready",
            "status": state.status,
            "error": state.error,
            "device": state.device,
            "vramUsedMb": vram_used_mb(),
            "loadMs": state.load_ms,
            "modelDir": state.model_dir,
        }

    @app.post("/ocr")
    def ocr(req: OcrRequest) -> dict[str, Any]:
        if state.status != "ready":
            raise HTTPException(status_code=503, detail=state.error or "model loading")

        task = req.task if req.task in TASK_PROMPTS else "spotting"
        prompt = TASK_PROMPTS[task]
        max_tokens = req.max_new_tokens or TASK_MAX_TOKENS[task]

        raw_b64 = req.image_base64.split(",", 1)[-1]
        try:
            img_bytes = base64.b64decode(raw_b64)
            image = Image.open(io.BytesIO(img_bytes)).convert("RGB")
        except Exception as err:
            raise HTTPException(status_code=400, detail=f"invalid image payload: {err}") from err

        t0 = time.perf_counter()
        with state.lock:
            raw_output = state._infer_raw(image, prompt, max_tokens)
        elapsed_ms = int((time.perf_counter() - t0) * 1000)

        w, h = image.size
        if task == "spotting":
            plain_text, blocks = parse_spotting(raw_output, w, h)
            return {
                "text": plain_text,
                "blocks": blocks,
                "table": None,
                "elapsedMs": elapsed_ms,
                "raw": raw_output,
            }
        if task == "table":
            table = parse_otsl_table(raw_output)
            return {
                "text": table["rawText"],
                "blocks": [
                    {"text": table["rawText"], "x": 0, "y": 0, "width": w, "height": h}
                ]
                if table["rawText"]
                else [],
                "table": table,
                "elapsedMs": elapsed_ms,
                "raw": raw_output,
            }

        plain_text = strip_special_tokens(raw_output)
        blocks = (
            [{"text": plain_text, "x": 0, "y": 0, "width": w, "height": h}]
            if plain_text
            else []
        )
        return {
            "text": plain_text,
            "blocks": blocks,
            "table": None,
            "elapsedMs": elapsed_ms,
            "raw": raw_output,
        }

    return app


def main() -> None:
    parser = argparse.ArgumentParser(description="OXO PaddleOCR-VL CUDA server")
    parser.add_argument("--model-dir", required=True)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=18181)
    parser.add_argument("--dtype", default="bfloat16", choices=["bfloat16", "float16"])
    args = parser.parse_args()

    os.environ.setdefault("HF_HUB_OFFLINE", "1")
    os.environ.setdefault("TRANSFORMERS_OFFLINE", "1")

    state = EngineState(model_dir=args.model_dir, dtype_name=args.dtype)
    try:
        state.load()
    except Exception as err:
        state.status = "error"
        state.error = str(err)
        print(f"[paddleocr-vl] failed to load model: {err}", file=sys.stderr, flush=True)
        sys.exit(1)

    app = build_app(state)
    uvicorn.run(app, host=args.host, port=args.port, log_level="warning")


if __name__ == "__main__":
    main()
