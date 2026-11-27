use base64::Engine as _;
use parking_lot::Mutex;
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;

struct JwtEntry {
    token: String,
    exp_unix: i64,
}

pub struct EdgeTranslator {
    jwt: Mutex<Option<JwtEntry>>,
}

impl EdgeTranslator {
    pub fn new() -> Self {
        Self {
            jwt: Mutex::new(None),
        }
    }

    /// Proactive JWT refresh called in background while user drags the capture rectangle.
    pub async fn prewarm(&self, client: &Client) {
        let _ = self.get_token(client).await;
    }

    async fn get_token(&self, client: &Client) -> Result<String, String> {
        let now = chrono::Utc::now().timestamp();
        if let Some(entry) = self.jwt.lock().as_ref() {
            if entry.exp_unix > now + 45 {
                return Ok(entry.token.clone());
            }
        }

        let resp = client
            .get("https://edge.microsoft.com/translate/auth")
            .header(
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36 Edg/130.0.0.0",
            )
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .map_err(|e| format!("edge auth failed: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("edge auth HTTP {}", resp.status()));
        }
        let token = resp.text().await.map_err(|e| format!("edge auth read failed: {e}"))?.trim().to_string();
        if token.len() < 20 {
            return Err("edge auth empty token".into());
        }
        let exp = parse_jwt_exp(&token).unwrap_or(now + 480);
        *self.jwt.lock() = Some(JwtEntry {
            token: token.clone(),
            exp_unix: exp,
        });
        Ok(token)
    }

    /// Native single-RTT batch translation (up to 80 blocks in 1 HTTP/2 call!).
    pub async fn translate_batch(
        &self,
        client: &Client,
        texts: &[String],
        from: &str,
        to: &str,
    ) -> Result<Vec<String>, String> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let token = self.get_token(client).await?;
        let to_code = map_edge_lang(to);
        let from_code = map_edge_from(from);

        let url = if from_code.is_empty() {
            format!(
                "https://api-edge.cognitive.microsofttranslator.com/translate?api-version=3.0&to={}&includeSentenceLength=false",
                urlencoding::encode(to_code)
            )
        } else {
            format!(
                "https://api-edge.cognitive.microsofttranslator.com/translate?api-version=3.0&from={}&to={}&includeSentenceLength=false",
                urlencoding::encode(from_code),
                urlencoding::encode(to_code)
            )
        };

        let payload: Vec<Value> = texts.iter().map(|t| serde_json::json!({ "Text": t })).collect();
        let resp = client
            .post(&url)
            .bearer_auth(&token)
            .header("Content-Type", "application/json; charset=utf-8")
            .timeout(Duration::from_secs(5))
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("edge translate failed: {e}"))?;

        if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
            *self.jwt.lock() = None;
            return Err(format!("edge auth expired ({})", resp.status()));
        }
        if !resp.status().is_success() {
            return Err(format!("edge HTTP {}", resp.status()));
        }

        let body: Value = resp.json().await.map_err(|e| format!("edge parse failed: {e}"))?;
        let arr = body.as_array().ok_or_else(|| "edge unexpected JSON".to_string())?;
        if arr.len() != texts.len() {
            return Err(format!("edge batch count mismatch: {} vs {}", arr.len(), texts.len()));
        }

        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let translated = item
                .pointer("/translations/0/text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            out.push(translated);
        }
        Ok(out)
    }
}

fn map_edge_lang(code: &str) -> &str {
    match code {
        "zh-CN" | "zh" | "zh-Hans" => "zh-Hans",
        "zh-TW" | "zh-Hant" => "zh-Hant",
        "en" | "en-US" => "en",
        other => other,
    }
}

fn map_edge_from(code: &str) -> &str {
    if code.is_empty() || code == "auto" {
        ""
    } else {
        map_edge_lang(code)
    }
}

fn parse_jwt_exp(jwt: &str) -> Option<i64> {
    let part = jwt.split('.').nth(1)?;
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(part)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(part))
        .ok()?;
    let val: Value = serde_json::from_slice(&decoded).ok()?;
    val.get("exp").and_then(|v| v.as_i64())
}
