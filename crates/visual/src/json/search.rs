use super::tree::{NodeId, Tree};

pub const MAX_HITS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub id: NodeId,
    pub in_key: bool,
}

/// Case-insensitive substring search over keys and primitive values, in
/// document order. Returns at most [`MAX_HITS`]; the bool says more existed.
pub fn search(tree: &Tree, query: &str) -> (Vec<Hit>, bool) {
    let q = query.to_lowercase();
    let mut hits = Vec::new();
    if q.is_empty() {
        return (hits, false);
    }
    for id in 0..tree.len() as NodeId {
        let key_hit = tree.key(id).is_some_and(|k| contains_ci(k, &q));
        let val_hit = !tree.kind(id).is_container() && contains_ci(tree.value_text(id), &q);
        if key_hit || val_hit {
            if hits.len() >= MAX_HITS {
                return (hits, true);
            }
            hits.push(Hit {
                id,
                in_key: key_hit,
            });
        }
    }
    (hits, false)
}

fn contains_ci(hay: &str, needle_lower: &str) -> bool {
    hay.len() >= needle_lower.len() && hay.to_lowercase().contains(needle_lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_keys_and_values_case_insensitively() {
        let t = Tree::parse(r#"{"Name":"Alice","tags":["name-tag","x"],"n":5}"#).unwrap();
        let (hits, more) = search(&t, "NAME");
        assert!(!more);
        assert_eq!(hits.len(), 2);
        assert!(hits[0].in_key && !hits[1].in_key);
        assert_eq!(t.path(hits[1].id), "$.tags[0]");
        assert!(search(&t, "").0.is_empty());
        assert!(search(&t, "zzz").0.is_empty());
    }

    #[test]
    fn results_are_capped() {
        let src = format!("[{}]", vec!["\"hit\""; MAX_HITS * 3].join(","));
        let t = Tree::parse(&src).unwrap();
        let (hits, more) = search(&t, "hit");
        assert_eq!(hits.len(), MAX_HITS);
        assert!(more);
    }
}
