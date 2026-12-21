pub mod cache;
pub mod edge;
pub mod google;
pub mod hy_mt2;
pub mod llm;
pub mod local_nmt;
pub mod mymemory;
pub mod youdao;

use crate::models::{BatchTranslateItem, BatchTranslateResult, ProviderHealthInfo, TranslateConfig, TranslateResult};
use crate::storage::db::Database;
use cache::TranslateCache;
use edge::EdgeTranslator;
use parking_lot::RwLock;
use reqwest::Client;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
struct ProviderHealth {
    ewma_ms: f64,
    fail_streak: u32,
    cooldown_until: Option<Instant>,
    last_error: Option<String>,
}

impl Default for ProviderHealth {
    fn default() -> Self {
        Self {
            ewma_ms: 300.0,
            fail_streak: 0,
            cooldown_until: None,
            last_error: None,
        }
    }
}

pub struct TranslateRouter {
    pub client: Client,
    pub direct_client: Client,
    pub cache: TranslateCache,
    edge: EdgeTranslator,
    health: RwLock<HashMap<String, ProviderHealth>>,
}

impl TranslateRouter {
    pub fn new(db: Arc<Database>) -> Self {
        let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";
        let client = Client::builder()
            .pool_idle_timeout(Duration::from_secs(90))
            .pool_max_idle_per_host(8)
            .tcp_nodelay(true)
            .connect_timeout(Duration::from_millis(3500))
            .timeout(Duration::from_secs(12))
            .user_agent(ua)
            .build()
            .expect("reqwest client init");

        // Proxy-bypassing client for domestic China endpoints & dead-proxy resilience!
        let direct_client = Client::builder()
            .no_proxy()
            .pool_idle_timeout(Duration::from_secs(90))
            .pool_max_idle_per_host(8)
            .tcp_nodelay(true)
            .connect_timeout(Duration::from_millis(3000))
            .timeout(Duration::from_secs(10))
            .user_agent(ua)
            .build()
            .expect("reqwest direct_client init");

        let mut map = HashMap::new();
        map.insert("hy_mt2".into(), ProviderHealth { ewma_ms: 95.0, ..Default::default() });
        map.insert("local_nmt".into(), ProviderHealth { ewma_ms: 40.0, ..Default::default() });
        map.insert("youdao".into(), ProviderHealth { ewma_ms: 260.0, ..Default::default() });
        map.insert("edge".into(), ProviderHealth { ewma_ms: 280.0, ..Default::default() });
        map.insert("google".into(), ProviderHealth { ewma_ms: 300.0, ..Default::default() });
        map.insert("mymemory".into(), ProviderHealth { ewma_ms: 900.0, ..Default::default() });

        Self {
            client,
            direct_client,
            cache: TranslateCache::new(db),
            edge: EdgeTranslator::new(),
            health: RwLock::new(map),
        }
    }

    /// Silently warm HTTP/2 connections & probe reachable zero-key providers in parallel at startup
    /// so blocked/404 providers open their circuit breaker BEFORE the user ever triggers a translation!
    pub async fn prewarm(&self) {
        let probe_text = vec!["Hi".to_string()];
        let f_yd = async {
            let t0 = Instant::now();
            match youdao::translate_batch_youdao(&self.direct_client, &probe_text, "en", "zh-CN").await {
                Ok(_) => self.record_success("youdao", t0.elapsed().as_millis() as u64),
                Err(e) => self.record_failure("youdao", &e),
            }
        };
        let f_edge = async {
            let t0 = Instant::now();
            match self.edge.translate_batch(&self.client, &probe_text, "en", "zh-CN").await {
                Ok(_) => self.record_success("edge", t0.elapsed().as_millis() as u64),
                Err(e) => {
                    self.record_failure("edge", &e);
                    self.record_failure("edge", &e);
                }
            }
        };
        let f_google = async {
            let t0 = Instant::now();
            match google::translate_batch_google(&self.client, &probe_text, "en", "zh-CN").await {
                Ok(_) => self.record_success("google", t0.elapsed().as_millis() as u64),
                Err(e) => {
                    self.record_failure("google", &e);
                    self.record_failure("google", &e);
                }
            }
        };
        let f_mm = async {
            let t0 = Instant::now();
            let res = match mymemory::translate_batch_mymemory(&self.direct_client, &probe_text, "en", "zh-CN").await {
                Ok(v) => Ok(v),
                Err(_) => mymemory::translate_batch_mymemory(&self.client, &probe_text, "en", "zh-CN").await,
            };
            match res {
                Ok(_) => self.record_success("mymemory", t0.elapsed().as_millis() as u64),
                Err(e) => self.record_failure("mymemory", &e),
            }
        };
        tokio::join!(f_yd, f_edge, f_google, f_mm);
    }

    /// Lightweight refresh called when user begins dragging selection (only refreshes healthy Edge token).
    pub async fn prewarm_on_capture(&self) {
        if self.is_available("edge") {
            self.edge.prewarm(&self.client).await;
        }
    }

    pub fn health_snapshot(&self) -> Vec<ProviderHealthInfo> {
        let now = Instant::now();
        let h = self.health.read();
        let mut out: Vec<ProviderHealthInfo> = h
            .iter()
            .map(|(id, st)| ProviderHealthInfo {
                id: id.clone(),
                healthy: st.cooldown_until.map(|t| t <= now).unwrap_or(true) && st.fail_streak < 3,
                ewma_ms: st.ewma_ms.round() as u64,
                last_error: st.last_error.clone(),
            })
            .collect();
        out.sort_by_key(|p| p.ewma_ms);
        out
    }

    fn record_success(&self, provider: &str, ms: u64) {
        let mut h = self.health.write();
        let entry = h.entry(provider.to_string()).or_default();
        entry.ewma_ms = entry.ewma_ms * 0.65 + (ms as f64) * 0.35;
        entry.fail_streak = 0;
        entry.cooldown_until = None;
        entry.last_error = None;
    }

    fn record_failure(&self, provider: &str, err: &str) {
        let mut h = self.health.write();
        let entry = h.entry(provider.to_string()).or_default();
        entry.fail_streak = entry.fail_streak.saturating_add(1);
        entry.last_error = Some(err.to_string());
        // Circuit breaker: open for 120s after 2 consecutive failures (never waste 10s repeatedly!)
        if entry.fail_streak >= 2 {
            entry.cooldown_until = Some(Instant::now() + Duration::from_secs(120));
        }
    }

    fn is_available(&self, provider: &str) -> bool {
        let now = Instant::now();
        let h = self.health.read();
        h.get(provider)
            .and_then(|s| s.cooldown_until)
            .map(|until| now >= until)
            .unwrap_or(true)
    }

    fn ewma_ms(&self, provider: &str) -> u64 {
        self.health
            .read()
            .get(provider)
            .map(|s| s.ewma_ms.round() as u64)
            .unwrap_or(300)
    }

    /// Translate single text string with bidirectional CN↔EN direction support.
    pub async fn translate_text(
        &self,
        text: &str,
        direction: &str,
        cfg: &TranslateConfig,
        override_provider: Option<&str>,
    ) -> Result<TranslateResult, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(TranslateResult {
                text: String::new(),
                provider: "-".into(),
                from_used: "auto".into(),
                to_used: "zh-CN".into(),
                duration_ms: 0,
                cached: true,
            });
        }
        let (from, to) = resolve_direction(trimmed, direction);
        if from == to {
            return Ok(TranslateResult {
                text: trimmed.to_string(),
                provider: "same".into(),
                from_used: from,
                to_used: to,
                duration_ms: 0,
                cached: true,
            });
        }

        let batch = self
            .translate_batch(&[trimmed.to_string()], &from, &to, cfg, override_provider)
            .await?;
        let first = batch.items.into_iter().next().unwrap_or(BatchTranslateItem {
            text: String::new(),
            cached: false,
        });
        Ok(TranslateResult {
            text: first.text,
            provider: batch.provider,
            from_used: from,
            to_used: to,
            duration_ms: batch.duration_ms,
            cached: first.cached,
        })
    }

    /// High-speed batch translation for In-Region Overlay blocks:
    /// 1) Per-block L1/L2 BLAKE3 cache lookup (< 2 ms)
    /// 2) Only sends cache misses in ONE batched request
    /// 3) Hedged racing across healthy providers (zero 10 s timeout stalls!)
    pub async fn translate_batch(
        &self,
        texts: &[String],
        from: &str,
        to: &str,
        cfg: &TranslateConfig,
        override_provider: Option<&str>,
    ) -> Result<BatchTranslateResult, String> {
        let t0 = Instant::now();
        if texts.is_empty() {
            return Ok(BatchTranslateResult {
                items: Vec::new(),
                provider: "-".into(),
                duration_ms: 0,
            });
        }

        let wanted = override_provider.unwrap_or(cfg.provider.as_str());
        let cache_ns = if wanted == "auto" { "any" } else { wanted };

        // Step 1: Per-block BLAKE3 cache check
        let mut final_items: Vec<Option<BatchTranslateItem>> = vec![None; texts.len()];
        let mut miss_indices = Vec::new();
        let mut miss_texts = Vec::new();
        let mut hit_provider = String::new();

        for (i, text) in texts.iter().enumerate() {
            let t = text.trim();
            if t.is_empty() || should_skip_translation(t) {
                final_items[i] = Some(BatchTranslateItem {
                    text: text.clone(),
                    cached: true,
                });
                continue;
            }
            if let Some((cached_text, prov)) = self.cache.get(cache_ns, from, to, t) {
                if hit_provider.is_empty() {
                    hit_provider = prov;
                }
                final_items[i] = Some(BatchTranslateItem {
                    text: cached_text,
                    cached: true,
                });
            } else {
                miss_indices.push(i);
                miss_texts.push(t.to_string());
            }
        }

        if miss_texts.is_empty() {
            return Ok(BatchTranslateResult {
                items: final_items.into_iter().map(|x| x.unwrap()).collect(),
                provider: if hit_provider.is_empty() { "cache".into() } else { hit_provider },
                duration_ms: t0.elapsed().as_millis() as u64,
            });
        }

        // Step 2: Execute routed/hedged batch call on misses only
        let (translated_misses, used_provider) = self
            .dispatch_routed(&miss_texts, from, to, cfg, wanted)
            .await?;

        // Step 3: Populate both provider-specific and "any" cache namespaces
        for ((idx, src), dst) in miss_indices
            .into_iter()
            .zip(miss_texts.iter())
            .zip(translated_misses.into_iter())
        {
            self.cache.put(&used_provider, from, to, src, &dst);
            self.cache.put("any", from, to, src, &dst);
            final_items[idx] = Some(BatchTranslateItem {
                text: dst,
                cached: false,
            });
        }

        Ok(BatchTranslateResult {
            items: final_items.into_iter().map(|x| x.unwrap()).collect(),
            provider: used_provider,
            duration_ms: t0.elapsed().as_millis() as u64,
        })
    }

    async fn dispatch_routed(
        &self,
        texts: &[String],
        from: &str,
        to: &str,
        cfg: &TranslateConfig,
        wanted: &str,
    ) -> Result<(Vec<String>, String), String> {
        if wanted != "auto" {
            let t0 = Instant::now();
            let res = self.call_provider(wanted, texts, from, to, cfg).await;
            match res {
                Ok(out) => {
                    self.record_success(wanted, t0.elapsed().as_millis() as u64);
                    return Ok((out, wanted.to_string()));
                }
                Err(e) => {
                    self.record_failure(wanted, &e);
                    return Err(e);
                }
            }
        }

        // Tier-0a: Local GPU Hy-MT2-1.8B first (~90-120 ms, offline & high quality)
        if cfg.hy_mt2_enabled && self.is_available("hy_mt2") {
            let t0 = Instant::now();
            match self.call_provider("hy_mt2", texts, from, to, cfg).await {
                Ok(out) => {
                    self.record_success("hy_mt2", t0.elapsed().as_millis() as u64);
                    return Ok((out, "hy_mt2".to_string()));
                }
                Err(e) => self.record_failure("hy_mt2", &e),
            }
        }

        // Tier-0b: Optional local HTTP NMT (~20–60 ms!)
        if cfg.local_nmt_enabled && self.is_available("local_nmt") {
            let t0 = Instant::now();
            match self.call_provider("local_nmt", texts, from, to, cfg).await {
                Ok(out) => {
                    self.record_success("local_nmt", t0.elapsed().as_millis() as u64);
                    return Ok((out, "local_nmt".to_string()));
                }
                Err(e) => self.record_failure("local_nmt", &e),
            }
        }

        // Build ranked candidate list: healthy providers sorted by EWMA RTT first
        let mut candidates = vec!["youdao", "edge", "google", "mymemory"];
        candidates.sort_by_key(|p| {
            let penalty = if self.is_available(p) { 0u64 } else { 50_000u64 };
            penalty + self.ewma_ms(p)
        });

        let healthy_count = candidates.iter().filter(|p| self.is_available(p)).count();
        let mut errors = Vec::new();

        // Fast direct path when only 1 healthy provider exists (avoids wasting hedge on dead/blocked provider!)
        if healthy_count <= 1 {
            for prov in candidates {
                let t0 = Instant::now();
                match self.call_provider(prov, texts, from, to, cfg).await {
                    Ok(out) => {
                        self.record_success(prov, t0.elapsed().as_millis() as u64);
                        return Ok((out, prov.to_string()));
                    }
                    Err(e) => {
                        self.record_failure(prov, &e);
                        errors.push(format!("{prov}: {e}"));
                    }
                }
            }
            return Err(format!("翻译服务不可用（{}）", errors.join("；")));
        }

        // Hedged Racing between top 2 healthy candidates!
        let p1 = candidates[0];
        let p2 = candidates[1];
        let hedge_ms = (self.ewma_ms(p1) * 18 / 10).clamp(550, 1400);

        let f1 = async {
            let t0 = Instant::now();
            let r = self.call_provider(p1, texts, from, to, cfg).await;
            (p1, r, t0.elapsed().as_millis() as u64)
        };
        let f2 = async {
            tokio::time::sleep(Duration::from_millis(hedge_ms)).await;
            let t0 = Instant::now();
            let r = self.call_provider(p2, texts, from, to, cfg).await;
            (p2, r, t0.elapsed().as_millis() as u64)
        };

        tokio::pin!(f1);
        tokio::pin!(f2);

        tokio::select! {
            (prov, res, ms) = &mut f1 => {
                match res {
                    Ok(out) => {
                        self.record_success(prov, ms);
                        return Ok((out, prov.to_string()));
                    }
                    Err(e) => {
                        self.record_failure(prov, &e);
                        errors.push(format!("{prov}: {e}"));
                        // Wait on p2 without sleeping further by invoking p2 immediately
                        let t0 = Instant::now();
                        match self.call_provider(p2, texts, from, to, cfg).await {
                            Ok(out) => {
                                self.record_success(p2, t0.elapsed().as_millis() as u64);
                                return Ok((out, p2.to_string()));
                            }
                            Err(e2) => {
                                self.record_failure(p2, &e2);
                                errors.push(format!("{p2}: {e2}"));
                            }
                        }
                    }
                }
            }
            (prov, res, ms) = &mut f2 => {
                match res {
                    Ok(out) => {
                        self.record_success(prov, ms);
                        return Ok((out, prov.to_string()));
                    }
                    Err(e) => {
                        self.record_failure(prov, &e);
                        errors.push(format!("{prov}: {e}"));
                        // Finish awaiting f1
                        let (prov1, res1, ms1) = f1.await;
                        match res1 {
                            Ok(out) => {
                                self.record_success(prov1, ms1);
                                return Ok((out, prov1.to_string()));
                            }
                            Err(e1) => {
                                self.record_failure(prov1, &e1);
                                errors.push(format!("{prov1}: {e1}"));
                            }
                        }
                    }
                }
            }
        }

        // Remaining fallback candidates (index 2..)
        for &p_rem in &candidates[2..] {
            let t0 = Instant::now();
            match self.call_provider(p_rem, texts, from, to, cfg).await {
                Ok(out) => {
                    self.record_success(p_rem, t0.elapsed().as_millis() as u64);
                    return Ok((out, p_rem.to_string()));
                }
                Err(e_rem) => {
                    self.record_failure(p_rem, &e_rem);
                    errors.push(format!("{p_rem}: {e_rem}"));
                }
            }
        }
        Err(format!("翻译服务不可用（{}）", errors.join("；")))
    }

    async fn call_provider(
        &self,
        provider: &str,
        texts: &[String],
        from: &str,
        to: &str,
        cfg: &TranslateConfig,
    ) -> Result<Vec<String>, String> {
        match provider {
            "hy_mt2" => {
                hy_mt2::translate_batch_hy_mt2(&self.direct_client, &cfg.hy_mt2_url, texts, to).await
            }
            "youdao" => youdao::translate_batch_youdao(&self.direct_client, texts, from, to).await,
            "edge" => self.edge.translate_batch(&self.client, texts, from, to).await,
            "google" => google::translate_batch_google(&self.client, texts, from, to).await,
            "local_nmt" => {
                local_nmt::translate_batch_local_nmt(&self.direct_client, &cfg.local_nmt_url, texts, from, to).await
            }
            "llm" => {
                match llm::translate_batch_llm(&self.direct_client, &cfg.llm_base_url, &cfg.llm_model, texts, to).await {
                    Ok(v) => Ok(v),
                    Err(_) => llm::translate_batch_llm(&self.client, &cfg.llm_base_url, &cfg.llm_model, texts, to).await,
                }
            }
            "mymemory" => {
                match mymemory::translate_batch_mymemory(&self.direct_client, texts, from, to).await {
                    Ok(v) => Ok(v),
                    Err(_) => mymemory::translate_batch_mymemory(&self.client, texts, from, to).await,
                }
            }
            other => Err(format!("未知翻译引擎: {other}")),
        }
    }
}

/// Script-aware language detection supporting Chinese, Japanese, Korean, Russian, and English.
pub fn detect_lang(text: &str) -> &'static str {
    let mut han = 0usize;
    let mut kana = 0usize;
    let mut hangul = 0usize;
    let mut cyrillic = 0usize;
    let mut latin = 0usize;
    for ch in text.chars() {
        match ch as u32 {
            0x3040..=0x30FF => kana += 1,
            0xAC00..=0xD7AF | 0x1100..=0x11FF => hangul += 1,
            0x0400..=0x04FF => cyrillic += 1,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF => han += 1,
            _ if ch.is_ascii_alphabetic() => latin += 1,
            _ => {}
        }
    }
    if kana > 0 {
        "ja"
    } else if hangul > 0 && hangul >= han {
        "ko"
    } else if cyrillic > latin && cyrillic >= han {
        "ru"
    } else if han * 2 > latin {
        "zh-CN"
    } else {
        "en"
    }
}

pub fn resolve_direction(text: &str, direction: &str) -> (String, String) {
    let detected = detect_lang(text);
    match direction {
        "zh" => (detected.to_string(), "zh-CN".to_string()),
        "en" => (detected.to_string(), "en".to_string()),
        "ja" => (detected.to_string(), "ja".to_string()),
        "ko" => (detected.to_string(), "ko".to_string()),
        _ => {
            if detected.starts_with("zh") {
                ("zh-CN".to_string(), "en".to_string())
            } else {
                (detected.to_string(), "zh-CN".to_string())
            }
        }
    }
}

/// Skip pure numbers, prices, symbols, or URLs without prose in In-Region overlays.
pub fn should_skip_translation(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    let has_translatable = t.chars().any(|c| c.is_alphabetic());
    !has_translatable
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_and_skip_heuristics() {
        assert_eq!(resolve_direction("Hello world from Rust", "auto"), ("en".into(), "zh-CN".into()));
        assert_eq!(resolve_direction("这是一段中文测试文本", "auto"), ("zh-CN".into(), "en".into()));
        assert_eq!(resolve_direction("こんにちは世界", "auto"), ("ja".into(), "zh-CN".into()));
        assert_eq!(resolve_direction("안녕하세요 OCR", "auto"), ("ko".into(), "zh-CN".into()));
        assert_eq!(resolve_direction("Hello", "en"), ("en".into(), "en".into()));
        assert_eq!(resolve_direction("Hello", "ja"), ("en".into(), "ja".into()));
        assert!(should_skip_translation("12,345.67%"));
        assert!(should_skip_translation("$99.00 / ¥199"));
        assert!(!should_skip_translation("Total: $99"));
        assert!(!should_skip_translation("こんにちは"));
    }
}
