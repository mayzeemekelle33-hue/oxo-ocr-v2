use oxo_ocr_v2_lib::capture::CaptureStore;
use oxo_ocr_v2_lib::local_models::{find_matching_port_listeners, LocalModelManager};
use oxo_ocr_v2_lib::models::{AppConfig, Rect, TranslateConfig};
use oxo_ocr_v2_lib::ocr;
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
        hy_mt2_enabled: false,
        ..AppConfig::default().translate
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

/// Live end-to-end verification of PaddleOCR-VL-1.8 (CUDA) + Hy-MT2-1.8B-GGUF (CUDA) + WinRT fallback.
/// Run with: `cargo test --test live_benchmark benchmark_local_gpu_models_end_to_end -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn benchmark_local_gpu_models_end_to_end() {
    let mut cfg = AppConfig::default();
    cfg.ocr.paddle_vl_url = "http://127.0.0.1:18281".into();
    cfg.translate.hy_mt2_url = "http://127.0.0.1:18282".into();

    let mgr = LocalModelManager::new();
    let t_boot = Instant::now();
    // Simulate concurrent rapid hotkey triggers cleanly serialized without double-spawn leaks
    tokio::join!(
        mgr.ensure_started(&cfg),
        mgr.ensure_started(&cfg),
        mgr.ensure_started(&cfg)
    );

    let mut ready = false;
    for _ in 0..60 {
        let status = mgr.probe_status(&cfg).await;
        if status.ocr.state == "error" {
            mgr.stop_all();
            panic!("PaddleOCR-VL failed to start: {:?}", status.ocr.last_error);
        }
        if status.translate.state == "error" {
            mgr.stop_all();
            panic!("Hy-MT2 failed to start: {:?}", status.translate.last_error);
        }
        if status.ocr.state == "ready" && status.translate.state == "ready" {
            assert!(status.ocr.managed, "OCR process must be tracked as managed");
            assert!(status.translate.managed, "Hy-MT2 process must be tracked as managed");
            assert!(status.ocr.pid.is_some());
            assert!(status.translate.pid.is_some());
            println!(
                "[GPU] Both local models ready in {} ms | OCR PID={:?} VRAM={}MB (load={}ms) | Hy-MT2 PID={:?} VRAM={}MB",
                t_boot.elapsed().as_millis(),
                status.ocr.pid,
                status.ocr.vram_used_mb,
                status.ocr.load_ms,
                status.translate.pid,
                status.translate.vram_used_mb
            );
            ready = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    if !ready {
        let st = mgr.probe_status(&cfg).await;
        mgr.stop_all();
        panic!("Timed out waiting for local GPU models: ocr={:?}, tr={:?}", st.ocr, st.translate);
    }

    let sample_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ocr-test.png");
    let test_img = image::open(&sample_path)
        .expect("open tests/fixtures/ocr-test.png")
        .to_rgba8();

    let db = Arc::new(Database::open_in_memory().unwrap());
    let router = TranslateRouter::new(db);

    // 1. Live PaddleOCR-VL-1.8 Spotting OCR
    let outcome = ocr::recognize_with_task(
        &router.client,
        &test_img,
        &cfg.ocr,
        "spotting",
        None,
        None,
    )
    .await
    .expect("paddleocr_vl spotting");
    println!(
        "[GPU] PaddleOCR-VL spotting: engine={}, ms={}, lines={}, text={:?}",
        outcome.result.engine,
        outcome.result.duration_ms,
        outcome.result.lines.len(),
        outcome.result.text
    );
    assert_eq!(outcome.result.engine, "paddleocr_vl");
    assert!(!outcome.result.text.trim().is_empty());
    assert!(
        !outcome.result.text.contains("</s>"),
        "EOS token leaked: {}",
        outcome.result.text
    );
    assert!(!outcome.result.lines.is_empty());

    // 2. Live Hy-MT2-1.8B Translation (Tier-0a offline)
    let en_batch = router
        .translate_batch(
            &[
                "Fast in-region Chinese-English screenshot translation".into(),
                "Pinned Overlay".into(),
            ],
            "en",
            "zh-CN",
            &cfg.translate,
            None,
        )
        .await
        .expect("hy_mt2 en->zh");
    println!(
        "[GPU] Hy-MT2 EN->ZH via {} in {} ms: {:?}",
        en_batch.provider,
        en_batch.duration_ms,
        en_batch.items.iter().map(|i| &i.text).collect::<Vec<_>>()
    );
    assert_eq!(en_batch.provider, "hy_mt2");
    assert!(!en_batch.items[0].text.trim().is_empty());

    let zh_batch = router
        .translate_batch(
            &["保留最近50条识别历史记录与收藏原图".into()],
            "zh-CN",
            "en",
            &cfg.translate,
            None,
        )
        .await
        .expect("hy_mt2 zh->en");
    println!(
        "[GPU] Hy-MT2 ZH->EN via {} in {} ms: {:?}",
        zh_batch.provider,
        zh_batch.duration_ms,
        zh_batch.items[0].text
    );
    assert_eq!(zh_batch.provider, "hy_mt2");
    assert!(!zh_batch.items[0].text.trim().is_empty());

    // 3. Automatic WinRT fallback check when PaddleOCR-VL URL is unreachable
    let mut fallback_ocr_cfg = cfg.ocr.clone();
    fallback_ocr_cfg.paddle_vl_url = "http://127.0.0.1:19999".into();
    let fb = ocr::recognize_with_task(
        &router.client,
        &test_img,
        &fallback_ocr_cfg,
        "spotting",
        None,
        None,
    )
    .await
    .expect("winrt fallback");
    println!("[GPU] Fallback OCR check: engine={}", fb.result.engine);
    assert_eq!(fb.result.engine, "winrt (fallback)");

    // 4. Clean process tree & port sweep teardown check
    let killed = mgr.sleep_all_and_sweep(&cfg).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let after = mgr.probe_status(&cfg).await;
    println!(
        "[GPU] After sleep_all_and_sweep({:?}): ocr={} (pid={:?}), translate={} (pid={:?})",
        killed, after.ocr.state, after.ocr.pid, after.translate.state, after.translate.pid
    );
    assert!(!killed.is_empty());
    assert_ne!(after.ocr.state, "ready");
    assert_ne!(after.translate.state, "ready");
    assert!(find_matching_port_listeners(18281, &["python.exe", "pythonw.exe"]).is_empty());
    assert!(find_matching_port_listeners(18282, &["llama-server.exe"]).is_empty());
}
