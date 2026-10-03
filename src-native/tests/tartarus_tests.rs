//! Comprehensive Feature, Integration, and Regression Tests for Tartarus.
//!
//! Validates:
//! 1. Model geometry calculations (Qwen3.8-Flash-Next, Coder, Escha 35B, 500MB Drafter).
//! 2. Native TARX, STRX & legacy STRP binary profile reader/writer, bounds checks, error reporting.
//! 3. Empirical profile generator from token routing traces.
//! 4. ExpertSlotCache with equitable per-layer quotas, O(1) lock-free residency, hit/miss telemetry.
//! 5. Multi-platform hardware backends (AMD ROCm/HIP RX 9060 XT, Apple Metal, CPU Rayon).
//! 6. Asynchronous expert streamer and PCIe prefetch overlap pipeline.
//! 7. Speculative verification engine (500MB student drafter, MTP, prompt n-grams, batched prefix acceptance).
//! 8. End-to-end TartarusEngine lifecycle and telemetry reporting.

use std::fs;
use std::sync::Arc;
use vscodium_rust::engine::tartarus::*;

// =========================================================================
// 1. Model Geometry Tests
// =========================================================================

#[test]
fn test_tartarus_model_geometry_presets_and_calculations() {
    // 1. Qwen3.8-Flash-Next (Full 24,576 experts)
    let flash = ModelGeometry::qwen3_8_flash_next();
    assert_eq!(flash.num_layers, 48);
    assert_eq!(flash.num_experts, 512);
    assert_eq!(flash.active_experts, 10);
    assert_eq!(flash.total_experts(), 24_576);
    assert!(flash.is_moe());
    assert!(flash.total_expert_gib() > 30.0); // ~33.7 GiB

    // 2. Qwen3.8-Coder (Pruned 256 experts per layer)
    let coder = ModelGeometry::qwen3_8_coder();
    assert_eq!(coder.num_layers, 48);
    assert_eq!(coder.num_experts, 256);
    assert_eq!(coder.total_experts(), 12_288);
    assert!(coder.is_moe());
    assert!(coder.total_expert_gib() > 15.0 && coder.total_expert_gib() < 18.0);

    // 3. Qwen3.6-35B-A3B-Escha (32 layers, 64 experts)
    let escha = ModelGeometry::qwen3_6_35b_escha();
    assert_eq!(escha.num_layers, 32);
    assert_eq!(escha.num_experts, 64);
    assert_eq!(escha.active_experts, 8);
    assert_eq!(escha.total_experts(), 2_048);
    assert!(escha.is_moe());

    // 4. 500MB Student Drafter (Qwen2.5-Coder-0.5B-Abliterated)
    let drafter = ModelGeometry::qwen2_5_coder_0_5b_drafter();
    assert_eq!(drafter.num_layers, 24);
    assert_eq!(drafter.num_experts, 0);
    assert!(!drafter.is_moe());
    assert_eq!(drafter.total_experts(), 0);
    assert_eq!(drafter.total_expert_bytes(), 0);

    // 5. Qwen3.8-27B Turbo Fable MTP Teacher
    let turbo_fable = ModelGeometry::qwen3_8_27b_turbo_fable();
    assert_eq!(turbo_fable.num_layers, 64);
    assert_eq!(turbo_fable.hidden_dim, 5120);
    assert_eq!(turbo_fable.vocab_size, 152064);
    assert!(!turbo_fable.is_moe());

    // 6. CyberPal 2.0 20B Threat Management & SecOps Teacher
    let cyberpal = ModelGeometry::cyberpal_2_0_20b();
    assert_eq!(cyberpal.num_layers, 48);
    assert_eq!(cyberpal.hidden_dim, 5120);
    assert_eq!(cyberpal.vocab_size, 152064);
    assert!(!cyberpal.is_moe());
}

// =========================================================================
// 2. Expert Profile Serialization & Binary Compatibility Tests
// =========================================================================

#[test]
fn test_tartarus_profile_tarx_binary_roundtrip() {
    let temp_file = std::env::temp_dir().join(format!(
        "test_tarx_profile_{}.bin",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    let ranked = vec![
        LayerExpertId::new(0, 12),
        LayerExpertId::new(0, 45),
        LayerExpertId::new(1, 52),
        LayerExpertId::new(2, 3),
        LayerExpertId::new(31, 60),
    ];
    let original = ExpertProfile::new(32, 64, 100, ranked.clone());

    // Write to TARX binary
    original.write_tarx(&temp_file).expect("write_tarx should succeed");

    // Read back and verify
    let loaded = ExpertProfile::read_from_file(&temp_file, 32, 64)
        .expect("read_from_file should parse TARX");

    assert_eq!(loaded.num_layers, 32);
    assert_eq!(loaded.num_experts, 64);
    assert_eq!(loaded.target_slots, 100);
    assert_eq!(loaded.ranked, ranked);

    // Verify out-of-bounds layer/expert rejection:
    let out_of_bounds = ExpertProfile::new(
        32,
        64,
        100,
        vec![LayerExpertId::new(1, 999)], // expert 999 > 64
    );
    let temp_oob = temp_file.with_extension("oob.bin");
    out_of_bounds.write_tarx(&temp_oob).unwrap();
    let err_res = ExpertProfile::read_from_file(&temp_oob, 32, 64);
    assert!(err_res.is_err());
    let _ = fs::remove_file(&temp_oob);

    let _ = fs::remove_file(&temp_file);
}

#[test]
fn test_tartarus_profile_legacy_strp_compatibility() {
    let temp_file = std::env::temp_dir().join(format!(
        "test_legacy_strp_{}.bin",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    let mut raw_bytes = Vec::new();
    raw_bytes.extend_from_slice(MAGIC_STRP);
    raw_bytes.extend_from_slice(&1u32.to_le_bytes());
    raw_bytes.extend_from_slice(&48u32.to_le_bytes());
    raw_bytes.extend_from_slice(&512u32.to_le_bytes());
    raw_bytes.extend_from_slice(&256u32.to_le_bytes());
    raw_bytes.extend_from_slice(&2u32.to_le_bytes());
    // Pair 0: (0, 5)
    raw_bytes.extend_from_slice(&0u16.to_le_bytes());
    raw_bytes.extend_from_slice(&5u16.to_le_bytes());
    // Pair 1: (10, 42)
    raw_bytes.extend_from_slice(&10u16.to_le_bytes());
    raw_bytes.extend_from_slice(&42u16.to_le_bytes());

    fs::write(&temp_file, &raw_bytes).unwrap();

    let loaded = ExpertProfile::read_from_file(&temp_file, 48, 512)
        .expect("read_from_file should parse legacy STRP");

    assert_eq!(loaded.num_layers, 48);
    assert_eq!(loaded.num_experts, 512);
    assert_eq!(loaded.target_slots, 256);
    assert_eq!(loaded.ranked.len(), 2);
    assert_eq!(loaded.ranked[0], LayerExpertId::new(0, 5));
    assert_eq!(loaded.ranked[1], LayerExpertId::new(10, 42));

    // Mismatched layer/expert geometry should be cleanly rejected
    let mismatch = ExpertProfile::read_from_file(&temp_file, 32, 64);
    assert!(mismatch.is_err());

    let _ = fs::remove_file(&temp_file);
}

#[test]
fn test_tartarus_profile_generator_from_routing_trace() {
    let traces = vec![
        LayerExpertId::new(0, 10),
        LayerExpertId::new(0, 10),
        LayerExpertId::new(0, 10), // Expert (0, 10) called 3 times
        LayerExpertId::new(1, 5),
        LayerExpertId::new(1, 5),  // Expert (1, 5) called 2 times
        LayerExpertId::new(2, 20), // Expert (2, 20) called 1 time
    ];

    let profile = ExpertProfile::generate_from_routing_trace(4, 32, 2, &traces);
    assert_eq!(profile.ranked.len(), 2);
    assert_eq!(profile.ranked[0], LayerExpertId::new(0, 10));
    assert_eq!(profile.ranked[1], LayerExpertId::new(1, 5));
}

// =========================================================================
// 3. Expert Slot Cache & Equitable Quota Tests
// =========================================================================

#[test]
fn test_tartarus_expert_slot_cache_equitable_layer_quotas() {
    let cache = ExpertSlotCache::new(8, 4, 16, 1024).expect("cache init");

    // Check equitable ranges: each layer gets 2 slots
    assert_eq!(cache.layer_slot_range(0), (0, 2));
    assert_eq!(cache.layer_slot_range(1), (2, 4));
    assert_eq!(cache.layer_slot_range(2), (4, 6));
    assert_eq!(cache.layer_slot_range(3), (6, 8));

    // 1. Layer 0 admits 2 experts
    let s0 = cache.admit(0, 5);
    assert_eq!(s0, Some(0));
    let s1 = cache.admit(0, 8);
    assert_eq!(s1, Some(1));

    // 2. Layer 0 quota is now full (2/2) -> third admit returns None
    let s2 = cache.admit(0, 12);
    assert_eq!(s2, None);

    // 3. Layer 1 can still admit its own quota independently!
    let s3 = cache.admit(1, 3);
    assert_eq!(s3, Some(2));

    // 4. Repeated admission returns the already assigned slot
    assert_eq!(cache.admit(0, 5), Some(0));

    // 5. Fast O(1) lookups
    assert_eq!(cache.slot_of(0, 5), Some(0));
    assert_eq!(cache.slot_of(0, 8), Some(1));
    assert_eq!(cache.slot_of(0, 12), None);

    // Verify stats
    let stats = cache.stats();
    assert_eq!(stats.total_slots, 8);
    assert_eq!(stats.admitted_slots, 3);
    assert_eq!(stats.hits, 2);
    assert_eq!(stats.misses, 1);
    assert!(stats.hit_rate_pct > 60.0);
    assert_eq!(stats.pcie_bytes_saved, 2 * 1024);
}

#[test]
fn test_tartarus_expert_slot_cache_populate_from_profile_and_clear() {
    let cache = ExpertSlotCache::new(10, 2, 8, 2048).unwrap();
    let profile = ExpertProfile::new(
        2,
        8,
        10,
        vec![
            LayerExpertId::new(0, 1),
            LayerExpertId::new(0, 2),
            LayerExpertId::new(1, 0),
            LayerExpertId::new(1, 7),
        ],
    );

    let admitted = cache.populate_from_profile(&profile);
    assert_eq!(admitted, 4);

    assert_eq!(cache.slot_of(0, 1), Some(0));
    assert_eq!(cache.slot_of(1, 0), Some(5));

    cache.clear();
    assert_eq!(cache.slot_of(0, 1), None);
    assert_eq!(cache.stats().admitted_slots, 0);
}

// =========================================================================
// 4. Multi-Platform Hardware Backend Tests
// =========================================================================

#[test]
fn test_tartarus_amd_rocm_hip_backend_rx_9060_xt() {
    let mut backend = AmdRocmHipBackend::new_rx_9060_xt();
    assert_eq!(backend.kind(), BackendKind::AmdRocmHip);
    assert!(backend.name().contains("AMD ROCm"));

    let vram = backend.probe_vram();
    assert_eq!(vram.total_bytes, 16 * 1024 * 1024 * 1024);
    assert!(vram.free_gib >= 13.0);

    let handle = backend
        .allocate_slot_arena(1000, 1_474_560)
        .expect("allocate on RX 9060 XT");
    assert_eq!(handle.num_slots, 1000);
    assert_eq!(handle.backend, BackendKind::AmdRocmHip);

    let input = vec![1.0f32; 128];
    let mut output = vec![0.0f32; 128];
    backend
        .compute_resident_experts(0, &[0, 1, 2], &input, &mut output)
        .unwrap();
    assert!(output[0] > 0.0);

    backend
        .compute_host_experts(0, &[3, 4], &input, &mut output)
        .unwrap();
    assert!(output[0] > 0.0);
}

#[test]
fn test_tartarus_apple_metal_and_cpu_backends() {
    // 1. Apple Metal
    let mut metal = AppleMetalBackend::new_apple_silicon();
    assert_eq!(metal.kind(), BackendKind::AppleMetal);
    let handle = metal.allocate_slot_arena(500, 1024).unwrap();
    assert_eq!(handle.num_slots, 500);

    // 2. CPU Rayon fallback
    let mut cpu = CpuRayonBackend::new();
    assert_eq!(cpu.kind(), BackendKind::CpuRayon);
    let handle_cpu = cpu.allocate_slot_arena(200, 1024).unwrap();
    assert_eq!(handle_cpu.num_slots, 200);
}

// =========================================================================
// 5. Asynchronous Streaming Prefetcher Tests
// =========================================================================

#[test]
fn test_tartarus_streamer_prefetch_overlap_and_execution() {
    let geometry = ModelGeometry::new("TestMoE", 4, 8, 2, 256, 128, 1024, 1000, 2048);
    let cache = Arc::new(ExpertSlotCache::new(4, 4, 8, 1024).unwrap());
    let backend = Box::new(CpuRayonBackend::new());

    cache.admit(0, 1);

    let mut streamer = ExpertStreamer::new(geometry, Arc::clone(&cache), backend);

    assert_eq!(streamer.locate_expert(0, 1), MemoryTier::Tier0Vram);
    assert_eq!(streamer.locate_expert(0, 2), MemoryTier::Tier1HostRam);

    streamer.prefetch_next_layer(1, &[0, 1]).unwrap();
    let stats = streamer.stats();
    assert_eq!(stats.total_prefetches, 1);
    assert_eq!(stats.pcie_bytes_streamed, 2048);

    let input = vec![1.0f32; 64];
    let mut output = vec![0.0f32; 64];
    streamer
        .compute_layer_moe(0, &[1, 2], &input, &mut output)
        .unwrap();
    assert!(output[0] > 0.0);
}

// =========================================================================
// 6. Speculative Verification Tests (500MB Drafter & Prompt N-Gram)
// =========================================================================

#[test]
fn test_tartarus_speculative_verifier_student_model_500mb() {
    let mut verifier = SpeculativeVerifier::new(DrafterKind::Student500Mb, 4);

    let context = vec![100, 101, 102];
    let drafts = verifier.draft_tokens(&context, 4);
    assert_eq!(drafts.len(), 4);
    assert_eq!(drafts, vec![103, 104, 105, 106]);

    let ground_truth = vec![103, 104, 105, 999];
    let result = verifier.verify_step(&drafts, &ground_truth);

    assert_eq!(result.accepted_tokens, vec![103, 104, 105]);
    assert_eq!(result.final_token, 999);
    assert_eq!(result.net_tokens_produced, 4);
    assert_eq!(result.acceptance_ratio, 0.75);

    let metrics = verifier.metrics();
    assert_eq!(metrics.rounds_total, 1);
    assert_eq!(metrics.drafted_tokens_total, 4);
    assert_eq!(metrics.accepted_tokens_total, 3);
    assert_eq!(metrics.net_tokens_total, 4);
    assert!(metrics.effective_speedup_multiplier > 2.5);
}

#[test]
fn test_tartarus_speculative_verifier_prompt_ngram_matching() {
    let mut verifier = SpeculativeVerifier::new(DrafterKind::PromptNGram, 3);

    let prompt = vec![10, 20, 30, 40, 50, 60];
    verifier.seed_prompt_ngrams(&prompt, 2);

    let context = vec![999, 10, 20];
    let drafts = verifier.draft_tokens(&context, 2);
    assert!(!drafts.is_empty());
    assert_eq!(drafts[0], 30);
}

#[test]
fn test_tartarus_speculative_verifier_teacher_coupling_and_mtp() {
    let verifier = SpeculativeVerifier::new(DrafterKind::Student500Mb, 5)
        .with_teacher(TeacherKind::Qwen3_8TurboFable27B);

    assert!(verifier.is_mtp_accelerated());
    assert_eq!(
        verifier
            .teacher_kind
            .as_ref()
            .unwrap()
            .default_reasoning_effort(),
        "xhigh"
    );

    let sec_verifier = SpeculativeVerifier::new(DrafterKind::Student500Mb, 4)
        .with_teacher(TeacherKind::CyberPal2_0_20B);

    assert!(!sec_verifier.is_mtp_accelerated());
    assert_eq!(
        sec_verifier
            .teacher_kind
            .as_ref()
            .unwrap()
            .default_reasoning_effort(),
        "medium"
    );
}

// =========================================================================
// 7. Full Tartarus Engine End-to-End Lifecycle & Telemetry
// =========================================================================

#[test]
fn test_tartarus_engine_full_lifecycle() {
    let geometry = ModelGeometry::qwen3_8_coder();
    let backend = Box::new(CpuRayonBackend::new());

    let mut engine = TartarusEngine::new(
        geometry,
        4.0, // 4 GiB VRAM slot budget
        DrafterKind::Student500Mb,
        Some(backend),
    )
    .expect("Tartarus Engine should initialize cleanly");

    let profile = ExpertProfile::new(
        48,
        256,
        100,
        vec![
            LayerExpertId::new(0, 10),
            LayerExpertId::new(1, 20),
            LayerExpertId::new(2, 30),
        ],
    );
    let admitted = engine.load_profile(profile);
    assert_eq!(admitted, 3);

    let context = vec![500, 501];
    let simulated_predictions = vec![502, 503, 9999, 8888];
    let output_tokens = engine.step_speculative(&context, &simulated_predictions);
    assert!(!output_tokens.is_empty());
    assert!(output_tokens.contains(&502));

    let input = vec![0.5f32; 128];
    let mut output = vec![0.0f32; 128];
    engine
        .forward_layer(0, &[10, 11], &input, &mut output)
        .unwrap();

    let telem = engine.telemetry();
    assert_eq!(telem.model_name, "Qwen3.8-Flash-Next-Coder");
    assert!(telem.is_moe);
    assert_eq!(telem.total_experts, 12_288);
    assert!(telem.cache_stats.admitted_slots >= 3);
    assert_eq!(telem.backend_kind, BackendKind::CpuRayon);
    assert_eq!(telem.unique_vulnerabilities_tracked, 0);
}

// =========================================================================
// 8. Reflex Drafter Binding & 2026 CRS Verification Tests
// =========================================================================

#[test]
fn test_tartarus_bind_reflex_drafter_and_deduplication() {
    let geometry = ModelGeometry::qwen3_6_35b_escha();
    let backend = Box::new(CpuRayonBackend::new());

    let mut engine = TartarusEngine::new(
        geometry,
        2.0,
        DrafterKind::PromptNGram,
        Some(backend),
    )
    .expect("Engine should initialize cleanly");

    // 1. Bind the newly merged Tartarus Reflex 500MB model
    let model_path = "training/output/tartarus_0.5b_reflex_merged";
    engine.bind_reflex_drafter(model_path);
    assert_eq!(engine.speculative.drafter_kind, DrafterKind::Student500Mb);
    assert_eq!(engine.speculative.draft_window_size, 5);
    assert_eq!(engine.reflex_model_path.as_deref(), Some(model_path));

    // 2. Test Canonical Crash Deduplication
    let frame1 = NormalizedFrame {
        function_name: "parse_header".to_string(),
        module_name: "libtarget.so".to_string(),
        relative_offset: 0x12a0,
    };
    let frame2 = NormalizedFrame {
        function_name: "process_packet".to_string(),
        module_name: "libtarget.so".to_string(),
        relative_offset: 0x3400,
    };

    let payload_large = vec![0x41; 1024];
    let (is_unique1, hash1) = engine.evaluate_finding(
        FaultClass::HeapBufferOverflow,
        &[frame1.clone(), frame2.clone()],
        &payload_large,
        "Heap OOB read in parse_header",
    );
    assert!(is_unique1, "First finding should be unique");

    // Second occurrence with smaller payload -> Should be recognized as duplicate and update minimal payload
    let payload_small = vec![0x41; 64];
    let (is_unique2, hash2) = engine.evaluate_finding(
        FaultClass::HeapBufferOverflow,
        &[frame1.clone(), frame2.clone()],
        &payload_small,
        "Heap OOB read in parse_header duplicate",
    );
    assert!(!is_unique2, "Identical frames must be recognized as duplicate");
    assert_eq!(hash1, hash2, "Duplicate must share canonical signature hash");

    let record = engine.deduplicator.get_finding(hash1).unwrap();
    assert_eq!(record.occurrence_count, 2);
    assert_eq!(record.minimal_payload.len(), 64);
    assert_eq!(engine.telemetry().unique_vulnerabilities_tracked, 1);
}

#[test]
fn test_tartarus_differential_validator_invariants() {
    // Invariant 1: Unpatched crashes, Patched exits cleanly (0) -> Confirmed
    let res1 = DifferentialValidator::evaluate_invariant(
        &FaultClass::HeapBufferOverflow,
        &FaultClass::CleanExitWithCode(0),
    );
    assert_eq!(res1, DifferentialStatus::ConfirmedVulnerability);

    // Invariant 2: Unpatched did not crash (clean) -> False positive
    let res2 = DifferentialValidator::evaluate_invariant(
        &FaultClass::CleanExitWithCode(0),
        &FaultClass::CleanExitWithCode(0),
    );
    assert_eq!(res2, DifferentialStatus::FalsePositiveBaselineClean);

    // Invariant 3: Target still crashes post-patch -> Ineffective patch
    let res3 = DifferentialValidator::evaluate_invariant(
        &FaultClass::UseAfterFree,
        &FaultClass::UseAfterFree,
    );
    assert_eq!(res3, DifferentialStatus::IneffectivePatchStillCrashes);
}

#[test]
fn test_tartarus_delta_debugging_minimizer() {
    // Test payload with target crash sequence "CRASH" embedded at offset 50
    let mut large_input = vec![0x90; 256];
    large_input[50..55].copy_from_slice(b"CRASH");

    // Oracle returns true iff the sequence contains b"CRASH"
    let oracle = |slice: &[u8]| -> bool {
        slice.windows(5).any(|w| w == b"CRASH")
    };

    let minimized = DeltaDebuggingMinimizer::minimize(&large_input, oracle);
    assert!(minimized.len() < large_input.len());
    assert!(oracle(&minimized));
    assert_eq!(minimized, b"CRASH", "Delta debugging must reduce to minimal trigger token");
}

#[test]
fn test_tartarus_harness_and_dispatcher_synthesis() {
    let c_driver = HarnessGenerator::generate_c_driver("codec.h", "decode_frame");
    assert!(c_driver.contains("#include \"codec.h\""));
    assert!(c_driver.contains("decode_frame(buf, len);"));

    let rust_driver = HarnessGenerator::generate_rust_driver("target_crate", "parse_data");
    assert!(rust_driver.contains("target_crate::parse_data(&payload);"));

    let ida_script = DynamicAnalysisDispatcher::format_ida_xref_script("crypto_key_setup");
    assert!(ida_script.contains("crypto_key_setup"));
    assert!(ida_script.contains("idautils.XrefsTo"));

    let frida_hook = DynamicAnalysisDispatcher::format_frida_hook("libnative.so", "check_license");
    assert!(frida_hook.contains("libnative.so"));
    assert!(frida_hook.contains("check_license"));
}

// =========================================================================
// 9. PageBreak Deterministic Validation & CyberPal SecKnowledge Advisory Tests
// =========================================================================

#[test]
fn test_tartarus_pagebreak_deterministic_verification_and_advisory() {
    // 1. Construct PageBreak Deterministic Web Invariant Proof
    let web_proof = PageBreakProofType::DeterministicWebInvariant {
        canary_token: "PAGEBREAK_CANARY_9918".to_string(),
        reflection_context: "DOM innerHTML container #user-profile".to_string(),
        dom_breach: true,
    };

    let artifact = DeterministicProofArtifact::new_verified(
        "http://localhost:8080/settings?view=profile",
        web_proof.clone(),
        "[PAGEBREAK INVARIANT BREACHED] Unescaped canary PAGEBREAK_CANARY_9918 reflected verbatim in DOM!",
        DifferentialStatus::ConfirmedVulnerability,
        "python3 repro_pagebreak.py",
    );
    assert!(artifact.is_empirically_verified);
    assert_eq!(artifact.differential_status, DifferentialStatus::ConfirmedVulnerability);

    // 2. Correlate to authoritative CWE root cause and MITRE ATT&CK TTP
    let cwe = CweTaxonomy::correlate_from_proof(&web_proof);
    assert_eq!(cwe.id, 79);
    assert_eq!(cwe.code, "CWE-79");
    assert!(cwe.name.contains("Cross-site Scripting"));

    let attck = MitreAttckMapping::correlate_from_cwe(cwe.id);
    assert_eq!(attck.technique_id, "T1189");
    assert_eq!(attck.tactic, "Initial Access");

    // 3. Create SecOps Advisory enforcing Human-in-the-Loop review lock
    let mut advisory = SecOpsAdvisory::new(
        "DOM XSS in User Settings View Routing",
        artifact,
        "- container.innerHTML = routeView;\n+ container.textContent = routeView;",
    );

    let cvss = CvssReassessment::new(
        "CVE-2026-CANARY",
        "CVSS:3.1/AV:N/AC:L/PR:N/UI:R/S:C/C:L/I:L/A:N",
        "CVSS:3.1/AV:N/AC:L/PR:N/UI:R/S:C/C:L/I:L/A:N",
        6.1,
    );
    advisory = advisory.with_cvss(cvss);

    // Invariant Lock: Outputs are advisory, human approval starts false
    assert!(advisory.requires_human_review);
    assert!(!advisory.human_approved);

    let md_pending = advisory.format_markdown_advisory();
    assert!(md_pending.contains("[PENDING HUMAN OPERATOR APPROVAL]"));
    assert!(md_pending.contains("CWE-79"));
    assert!(md_pending.contains("T1189"));
    assert!(md_pending.contains("Outputs are advisory. Human review is required"));

    // Operator human sign-off
    advisory.approve_by_human();
    assert!(advisory.human_approved);
    let md_approved = advisory.format_markdown_advisory();
    assert!(md_approved.contains("[APPROVED BY HUMAN REVIEWER]"));

    // 4. Test PageBreak Harness Generators
    let canary_script = PageBreakHarnessGenerator::generate_web_canary_repro(
        "http://localhost:3000/api",
        "redirect_url",
        "CANARY_TOKEN_77",
    );
    assert!(canary_script.contains("CANARY_TOKEN_77"));
    assert!(canary_script.contains("PageBreak-Validator/2026"));
    assert!(canary_script.contains("sys.exit(42)"));

    let diff_runner = PageBreakHarnessGenerator::generate_differential_runner(
        "./test_baseline.sh",
        "./test_patched.sh",
    );
    assert!(diff_runner.contains("Step 1: Testing baseline (must trigger fault)"));
    assert!(diff_runner.contains("Step 2: Testing candidate patch (must exit 0 cleanly)"));
    assert!(diff_runner.contains("Vulnerability quenched!"));
}

#[test]
fn test_tartarus_cwe_and_attck_fault_correlation_matrix() {
    // 1. HeapBufferOverflow -> CWE-122 -> T1190
    let cwe_heap = CweTaxonomy::correlate_from_fault(&FaultClass::HeapBufferOverflow);
    assert_eq!(cwe_heap.id, 122);
    let attck_heap = MitreAttckMapping::correlate_from_cwe(cwe_heap.id);
    assert_eq!(attck_heap.technique_id, "T1190");

    // 2. UseAfterFree -> CWE-416 -> T1190
    let cwe_uaf = CweTaxonomy::correlate_from_fault(&FaultClass::UseAfterFree);
    assert_eq!(cwe_uaf.id, 416);
    let attck_uaf = MitreAttckMapping::correlate_from_cwe(cwe_uaf.id);
    assert_eq!(attck_uaf.technique_id, "T1190");

    // 3. Cryptographic Signature Bypass -> CWE-347 -> T1553.002
    let sig_proof = PageBreakProofType::CryptographicSignatureBypass {
        endpoint: "/admin/sign_uri".to_string(),
        unauthorized_target: "javascript:evil()".to_string(),
    };
    let cwe_sig = CweTaxonomy::correlate_from_proof(&sig_proof);
    assert_eq!(cwe_sig.id, 347);
    let attck_sig = MitreAttckMapping::correlate_from_cwe(cwe_sig.id);
    assert_eq!(attck_sig.technique_id, "T1553.002");
}

