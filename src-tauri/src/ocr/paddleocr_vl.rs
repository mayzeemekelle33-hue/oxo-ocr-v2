//! HTTP client for the local CUDA PaddleOCR-VL-1.8 server (`paddleocr_vl_server.py`).

use crate::capture::encode_png;
use crate::models::{OcrLine, OcrResult, OcrWord, TableCell, TableModel};
use base64::Engine;
use image::RgbaImage;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static LOCAL_HTTP_CLIENT: OnceLock<Client> = OnceLock::new();

fn local_http_client() -> &'static Client {
    LOCAL_HTTP_CLIENT.get_or_init(|| {
        Client::builder()
            .no_proxy()
            .pool_idle_timeout(Duration::from_secs(90))
            .tcp_nodelay(true)
            .connect_timeout(Duration::from_millis(2500))
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

#[derive(Serialize)]
struct PaddleVlRequest<'a> {
    image_base64: &'a str,
    task: &'a str,
}

#[derive(Deserialize)]
struct PaddleVlBlock {
    text: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaddleVlTable {
    row_count: usize,
    col_count: usize,
    rows: Vec<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaddleVlResponse {
    text: String,
    #[serde(default)]
    blocks: Vec<PaddleVlBlock>,
    table: Option<PaddleVlTable>,
}

pub struct PaddleVlOutcome {
    pub result: OcrResult,
    pub table: Option<TableModel>,
}

pub async fn recognize_paddle_vl(
    _client: &Client,
    img: &RgbaImage,
    base_url: &str,
    task: &str,
) -> Result<PaddleVlOutcome, String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("PaddleOCR-VL 服务地址为空".into());
    }

    let t0 = Instant::now();
    let png = encode_png(img)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    let url = format!("{trimmed}/ocr");

    let resp = local_http_client()
        .post(&url)
        .timeout(Duration::from_secs(30))
        .json(&PaddleVlRequest {
            image_base64: &b64,
            task,
        })
        .send()
        .await
        .map_err(|e| format!("PaddleOCR-VL 请求失败: {e}"))?;

    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("PaddleOCR-VL HTTP {code}: {body}"));
    }

    let payload: PaddleVlResponse = resp
        .json()
        .await
        .map_err(|e| format!("解析 PaddleOCR-VL 响应失败: {e}"))?;

    let crop_w = img.width();
    let crop_h = img.height();

    let lines: Vec<OcrLine> = payload
        .blocks
        .into_iter()
        .filter(|b| !b.text.trim().is_empty())
        .map(|b| {
            let text = b.text.trim().to_string();
            let word = OcrWord {
                text: text.clone(),
                x: b.x,
                y: b.y,
                w: b.width.max(1),
                h: b.height.max(1),
            };
            OcrLine {
                text,
                x: b.x,
                y: b.y,
                w: b.width.max(1),
                h: b.height.max(1),
                words: vec![word],
                confidence: 0.98,
            }
        })
        .collect();

    let table = payload.table.and_then(|t| {
        if t.rows.is_empty() || t.col_count == 0 {
            return None;
        }
        let mut cells = Vec::new();
        for (r, row) in t.rows.into_iter().enumerate() {
            for (c, text) in row.into_iter().enumerate() {
                cells.push(TableCell {
                    r,
                    c,
                    row_span: 1,
                    col_span: 1,
                    text,
                });
            }
        }
        Some(TableModel {
            n_rows: t.row_count,
            n_cols: t.col_count,
            cells,
        })
    });

    Ok(PaddleVlOutcome {
        result: OcrResult {
            engine: "paddleocr_vl".to_string(),
            lang: "auto".to_string(),
            duration_ms: t0.elapsed().as_millis() as u64,
            text: payload.text.trim().to_string(),
            lines,
            crop_w,
            crop_h,
        },
        table,
    })
}
