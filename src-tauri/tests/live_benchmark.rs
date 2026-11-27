use oxo_ocr_v2_lib::capture::CaptureStore;
use oxo_ocr_v2_lib::models::{Rect, TranslateConfig};
use oxo_ocr_v2_lib::ocr::winrt::{list_winrt_languages, recognize_winrt};
use oxo_ocr_v2_lib::overlay::block_merger::build_overlay_blocks;
use oxo_ocr_v2_lib::storage::db::Database;
use oxo_ocr_v2_lib::translate::TranslateRouter;
use std::sync::Arc;
use std::time::Instant;

/// Real-machine hardware benchmark comparing OXO OCR v2 against legacy oxo-ocr v0.1.4 baselines.
/// Run with: `cargo test --test live_benchmark -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn benchmark_real_capture_ocr_and_translation() {
    // 1. OS OCR language packs check
    let langs = list_winrt_languages();
    println!("[BENCH] Installed Windows OCR Packs: {:?}", langs);

    // 2. Live Multi-Monitor Virtual Screen Capture (vs oxo-ocr's 713 ms)
    let store = CaptureStore::new();
    match store.capture_virtual_screen("in_place") {
        Ok(meta) => {
            println!(
                "[BENCH] Virtual Screen Capture ({}x{}, {} monitors): {} ms (oxo-ocr baseline: 713 ms)",
                meta.virtual_bounds.w,
                meta.virtual_bounds.h,
                meta.monitors.len(),
                meta.capture_ms
            );
            let t_crop = Instant::now();
            let crop_rect = Rect {
                x: meta.virtual_bounds.x,
                y: meta.virtual_bounds.y,
                w: 800.min(meta.virtual_bounds.w),
                h: 450.min(meta.virtual_bounds.h),
            };
            let _ = store.crop_from_session(&meta.session_id, crop_rect).expect("crop");
            println!(
                "[BENCH] In-Memory Crop (800x450): {} ms (oxo-ocr baseline: 552-1151 ms)",
                t_crop.elapsed().as_millis()
            );
        }
        Err(e) => {
            println!("[BENCH] Live GDI screen capture skipped (workstation locked/headless): {e}");
        }
    }

    // 3. Real In-Memory Windows.Media.Ocr benchmark on bundled fixture image
    let sample_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ocr-test.png");
    let test_img = image::open(&sample_path)
        .expect("open tests/fixtures/ocr-test.png")
        .to_rgba8();

    // Warm up once + measure real hot latency
    let t_cold = Instant::now();
    let ocr_cold = recognize_winrt(&test_img, "auto", true).expect("winrt cold ocr");
    let cold_ms = t_cold.elapsed().as_millis();

    let t_warm = Instant::now();
    let ocr_warm = recognize_winrt(&test_img, "auto", true).expect("winrt warm ocr");
    let warm_ms = t_warm.elapsed().as_millis();

    println!(
        "[BENCH] In-Memory WinRT OCR ({}x{}, {} lines, lang={}): cold={} ms (engine {} ms) | warm={} ms (engine {} ms) [oxo-ocr baseline: 431 ms]",
        test_img.width(),
        test_img.height(),
        ocr_warm.lines.len(),
        ocr_warm.lang,
        cold_ms,
        ocr_cold.duration_ms,
        warm_ms,
        ocr_warm.duration_ms
    );
    println!("[BENCH] OCR Text Sample: {:?}", ocr_warm.text);

    // 4. Spatial Block Merger + Color Sampling
    let t_merge = Instant::now();
    let blocks = build_overlay_blocks(&ocr_warm.lines, &test_img);
    println!(
        "[BENCH] Spatial Block Merge + BG/FG Sampling: {} lines -> {} blocks in {} us",
        ocr_warm.lines.len(),
        blocks.len(),
        t_merge.elapsed().as_micros()
    );

    // 5. Live Batch Translation + BLAKE3 Cache Hit (vs oxo-ocr's 1,500-16,000 ms)
    let db = Arc::new(Database::open_in_memory().unwrap());
    let router = TranslateRouter::new(db);
    let cfg = TranslateConfig {
        provider: "auto".into(),
        direction: "auto".into(),
        auto_translate: true,
        local_nmt_enabled: false,
        local_nmt_url: "http://127.0.0.1:8989/translate".into(),
        llm_base_url: String::new(),
        llm_model: String::new(),
    };

    let t_pw = Instant::now();
    router.prewarm().await;
    println!("[BENCH] Background Edge JWT Pre-warm: {} ms", t_pw.elapsed().as_millis());

    let sample_blocks = vec![
        "Fast in-region Chinese-English screenshot translation".to_string(),
        "Settings".to_string(),
        "Export to Excel".to_string(),
    ];
    match router
        .translate_batch(&sample_blocks, "en", "zh-CN", &cfg, None)
        .await
    {
        Ok(batch) => {
            println!(
                "[BENCH] Batch Translate (3 blocks in 1 call) via {}: {} ms -> {:?}",
                batch.provider,
                batch.duration_ms,
                batch.items.iter().map(|i| &i.text).collect::<Vec<_>>()
            );
            let batch2 = router
                .translate_batch(&sample_blocks, "en", "zh-CN", &cfg, None)
                .await
                .unwrap();
            println!(
                "[BENCH] Repeat Translate (BLAKE3 Cache Hit): {} ms (all_cached={})",
                batch2.duration_ms,
                batch2.items.iter().all(|i| i.cached)
            );
        }
        Err(e) => {
            println!("[BENCH] Live online translation error: {e}");
        }
    }
}
