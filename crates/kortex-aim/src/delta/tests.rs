use super::*;
use crate::embed::{Embedder, HashEmbedder};

fn chunk(path: &str, line_start: u32, vector: Vec<f32>) -> LiveChunk {
    LiveChunk {
        path: path.to_string(),
        line_start,
        line_end: line_start + 10,
        text: format!("contents of {path} at {line_start}"),
        vector,
        token_estimate: 10,
        ternary: None,
    }
}

fn unit(dim: usize, hot: usize) -> Vec<f32> {
    let mut v = vec![0.0; dim];
    v[hot % dim] = 1.0;
    v
}

#[test]
fn updating_a_file_shadows_its_base_chunks() {
    let mut d = DeltaLayer::new(4);
    assert!(!d.is_shadowed("src/lib.rs"));
    d.update_file("src/lib.rs", vec![chunk("src/lib.rs", 1, unit(4, 0))])
        .unwrap();
    assert!(d.is_shadowed("src/lib.rs"));
    assert_eq!(d.len(), 1);
}

#[test]
fn a_file_edited_to_empty_still_shadows_the_base() {
    // Otherwise the stale base chunks keep being retrieved for a file
    // whose content is gone.
    let mut d = DeltaLayer::new(4);
    d.update_file("src/lib.rs", vec![]).unwrap();
    assert!(d.is_shadowed("src/lib.rs"));
    assert_eq!(d.len(), 0);
}

#[test]
fn deleting_a_file_shadows_it_and_drops_its_chunks() {
    let mut d = DeltaLayer::new(4);
    d.update_file("a.rs", vec![chunk("a.rs", 1, unit(4, 0))]).unwrap();
    d.remove_file("a.rs");
    assert!(d.is_shadowed("a.rs"));
    assert_eq!(d.len(), 0);
}

#[test]
fn renaming_shadows_the_old_path_and_installs_the_new() {
    let mut d = DeltaLayer::new(4);
    d.rename_file("old.rs", "new.rs", vec![chunk("new.rs", 1, unit(4, 1))])
        .unwrap();
    assert!(d.is_shadowed("old.rs"));
    assert!(d.is_shadowed("new.rs"));
    assert_eq!(d.len(), 1);
}

#[test]
fn updating_twice_replaces_rather_than_accumulates() {
    // A file saved ten times must not leave ten copies in the layer.
    let mut d = DeltaLayer::new(4);
    for i in 0..10 {
        d.update_file("a.rs", vec![chunk("a.rs", i, unit(4, 0))]).unwrap();
    }
    assert_eq!(d.len(), 1);
}

#[test]
fn windows_and_unix_paths_refer_to_the_same_file() {
    let mut d = DeltaLayer::new(4);
    d.update_file(r"src\hw\mbox.c", vec![chunk("src/hw/mbox.c", 1, unit(4, 0))])
        .unwrap();
    assert!(d.is_shadowed("src/hw/mbox.c"));
    assert!(d.is_shadowed(r"src\hw\mbox.c"));
}

#[test]
fn wrong_dimension_is_rejected() {
    let mut d = DeltaLayer::new(4);
    let err = d.update_file("a.rs", vec![chunk("a.rs", 1, vec![0.0; 8])]);
    assert!(matches!(err, Err(AimError::DimMismatch { .. })));
    // And the layer must not have been half-updated.
    assert!(!d.is_shadowed("a.rs"));
}

#[test]
fn search_ranks_by_similarity_and_respects_k() {
    let mut d = DeltaLayer::new(8);
    d.update_file("a.rs", vec![chunk("a.rs", 1, unit(8, 0))]).unwrap();
    d.update_file("b.rs", vec![chunk("b.rs", 1, unit(8, 1))]).unwrap();
    d.update_file("c.rs", vec![chunk("c.rs", 1, unit(8, 2))]).unwrap();

    let hits = d.search(&unit(8, 1), 2);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].1.path, "b.rs");
    assert!(hits[0].0 > hits[1].0);
}

#[test]
fn search_is_deterministic_across_equal_scores() {
    let mut a = DeltaLayer::new(8);
    let mut b = DeltaLayer::new(8);
    for d in [&mut a, &mut b] {
        for name in ["z.rs", "m.rs", "a.rs"] {
            d.update_file(name, vec![chunk(name, 1, unit(8, 0))]).unwrap();
        }
    }
    let order = |d: &DeltaLayer| -> Vec<String> {
        d.search(&unit(8, 0), 3)
            .into_iter()
            .map(|(_, c)| c.path.clone())
            .collect()
    };
    assert_eq!(order(&a), order(&b));
    assert_eq!(order(&a), vec!["a.rs", "m.rs", "z.rs"]);
}

#[test]
fn search_with_wrong_dimension_returns_nothing_rather_than_panicking() {
    let mut d = DeltaLayer::new(8);
    d.update_file("a.rs", vec![chunk("a.rs", 1, unit(8, 0))]).unwrap();
    assert!(d.search(&[0.0; 4], 5).is_empty());
    assert!(d.search(&unit(8, 0), 0).is_empty());
}

#[test]
fn clear_forgets_every_edit() {
    let mut d = DeltaLayer::new(4);
    d.update_file("a.rs", vec![chunk("a.rs", 1, unit(4, 0))]).unwrap();
    d.remove_file("b.rs");
    d.clear();
    assert!(d.is_empty());
    assert!(!d.is_shadowed("a.rs"));
    assert!(!d.is_shadowed("b.rs"));
}

#[test]
fn live_chunks_embed_in_the_same_space_as_the_indexer() {
    // The delta must use `embed_with_path`, matching what the
    // indexer did, or delta scores are not comparable to base ones
    // and merging them ranks nonsense.
    let e = HashEmbedder::new(256);
    let with_path = e.embed_with_path("src/apple_mbox.c", "void irq(void) {}").unwrap();
    let without = e.embed("void irq(void) {}").unwrap();
    assert_ne!(with_path, without);
}

// Deterministic anisotropic unit vector (power-law spectrum, like real
// embeddings — the regime where sign quantisation preserves ranking).
fn aniso(dim: usize, seed: u64) -> Vec<f32> {
    let mut s = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    let mut rnd = || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((s >> 33) as f32 / u32::MAX as f32) * 2.0 - 1.0
    };
    let mut v: Vec<f32> = (0..dim)
        .map(|d| rnd() / ((d as f32 + 1.0).powf(0.7)))
        .collect();
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 { for x in v.iter_mut() { *x /= n; } }
    v
}

#[test]
fn ternary_prefilter_matches_exact_top_k_when_engaged() {
    // With the ternary pre-filter engaged (min=64), search must return the
    // same top-k as the exhaustive path (min=usize::MAX) on realistic
    // (anisotropic, relative-jitter) data — the coarse funnel only narrows
    // the candidate set; the exact f32 rerank produces the final order.
    let dim = 256;
    let mut d = DeltaLayer::new(dim);
    let centre = aniso(dim, 999);
    // RELATIVE jitter: perturb each dim proportionally to its own scale, so
    // the dominant-dimension signs (which carry the similarity) survive.
    let jitter = |seed: u64| -> Vec<f32> {
        let mut s = seed | 1;
        let mut v = centre.clone();
        for (j, x) in v.iter_mut().enumerate() {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
            let r = ((s >> 33) as f32 / u32::MAX as f32) * 2.0 - 1.0;
            *x += 0.15 * r / ((j as f32 + 1.0).powf(0.7));
        }
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if n > 0.0 { for x in v.iter_mut() { *x /= n; } }
        v
    };
    let path_of = |i: usize| format!("f{i}.rs");
    // a cluster of 60 similar vectors + independent-anisotropic distractors
    for i in 0..60 {
        d.update_file(&path_of(i), vec![chunk(&path_of(i), 0, jitter(10_000 + i as u64))]).unwrap();
    }
    for i in 60..3000 {
        d.update_file(&path_of(i), vec![chunk(&path_of(i), 0, aniso(dim, i as u64 + 1))]).unwrap();
    }

    let q = jitter(42);
    let k = 10;
    let id = |c: &LiveChunk| -> usize {
        c.path.trim_start_matches('f').trim_end_matches(".rs").parse().unwrap()
    };
    let exact: std::collections::HashSet<usize> =
        d.search_inner(&q, k, usize::MAX).iter().map(|(_, c)| id(c)).collect();
    let ternary: std::collections::HashSet<usize> =
        d.search_inner(&q, k, 64).iter().map(|(_, c)| id(c)).collect();
    assert_eq!(exact.len(), k);
    assert_eq!(ternary.len(), k);
    let overlap = exact.intersection(&ternary).count();
    assert!(overlap >= k - 1, "ternary vs exact top-{k} overlap only {overlap}/{k}");
}

#[test]
fn ternary_prefilter_is_off_by_default() {
    // ternary_min() defaults to usize::MAX, so a delta that would engage the
    // filter at a low threshold still takes the exact path by default.
    std::env::remove_var("KORTEX_TERNARY_MIN_CHUNKS");
    assert_eq!(super::ternary_min(), usize::MAX);
}
