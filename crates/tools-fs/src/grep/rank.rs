//! Which blocks come first: definitions, names that fit the query, source before tests.

use std::collections::{HashMap, HashSet};

use fl_text::{
    detect_line_symbol, file_stem_tokens, is_stopword, node_kind_boost, split_identifier,
    tokenize_identifier_terms,
};

use super::block::Block;

/// Below 1 for tests, documentation and other places a search rarely means.
pub(super) fn file_path_penalty(path: &str) -> f64 {
    let normalized = path.replace('\\', "/").to_lowercase();
    let segments: Vec<&str> = normalized.split('/').collect();
    let base = segments.last().copied().unwrap_or_default();
    let has = |names: &[&str]| segments.iter().any(|segment| names.contains(segment));
    let mut penalty = 1.0;
    if has(&["test", "tests", "__tests__", "spec", "testing", "fixtures"])
        || base.contains(".test.")
        || base.contains(".spec.")
        || base.starts_with("test_")
        || base.contains("_test.")
        || base.contains("_spec.")
    {
        penalty *= 0.3;
    }
    if has(&[
        "compat", "_compat", "legacy", "examples", "example", "docs", "doc",
    ]) || base.ends_with(".md")
        || base.ends_with(".txt")
    {
        penalty *= 0.3;
    }
    if matches!(base, "__init__.py" | "package-info.java" | "index.ts") {
        penalty *= 0.7;
    }
    if base.ends_with(".d.ts") {
        penalty *= 0.7;
    }
    penalty
}

fn stem_match_ratio(query: &[&str], stem: &HashSet<String>) -> f64 {
    let keywords: Vec<&str> = query
        .iter()
        .copied()
        .filter(|term| term.len() > 2 && !is_stopword(term))
        .collect();
    if keywords.is_empty() {
        return 0.0;
    }
    let matched = keywords
        .iter()
        .filter(|&&keyword| {
            stem.contains(keyword)
                || stem.iter().any(|part| {
                    let (short, long) = if keyword.len() <= part.len() {
                        (keyword, part.as_str())
                    } else {
                        (part.as_str(), keyword)
                    };
                    short.len() >= 3 && long.starts_with(short)
                })
        })
        .count();
    matched as f64 / keywords.len() as f64
}

fn score(block: &Block, terms: &[String]) -> f64 {
    let mut seen = HashSet::new();
    let mut query: Vec<&str> = terms
        .iter()
        .map(String::as_str)
        .filter(|term| !is_stopword(term) && seen.insert(*term))
        .collect();
    if query.is_empty() {
        query = terms
            .iter()
            .map(String::as_str)
            .filter(|term| seen.insert(*term))
            .collect();
    }
    let wanted: HashSet<&str> = query.iter().copied().collect();
    let mut base = 10.0;
    if block.path.starts_with("src/") {
        base += 5.0;
    }
    let mut found = HashSet::new();
    let mut definition: f64 = 1.0;
    let stem: HashSet<String> = file_stem_tokens(&block.path).into_iter().collect();
    for line in &block.lines {
        for token in tokenize_identifier_terms(&line.text) {
            if wanted.contains(token.as_str()) {
                base += if line.matched { 4.0 } else { 1.0 };
                found.insert(token);
            }
        }
        if !line.matched {
            continue;
        }
        if let Some(symbol) = detect_line_symbol(&line.text) {
            let mut boost = node_kind_boost(symbol.kind);
            let parts = split_identifier(symbol.name);
            if wanted.contains(symbol.name.to_lowercase().as_str())
                || parts.iter().any(|part| wanted.contains(part.as_str()))
            {
                let in_stem = parts.iter().any(|part| stem.contains(part));
                boost *= if in_stem { 4.5 } else { 3.0 };
            }
            definition = definition.max(boost);
        }
    }
    let coverage = if query.is_empty() {
        0.0
    } else {
        (found.len() as f64 / query.len() as f64).min(1.0)
    };
    let ratio = stem_match_ratio(&query, &stem);
    let stem_boost = if ratio >= 0.1 { 1.0 + ratio } else { 1.0 };
    base * definition
        * (1.0 + coverage.powf(1.5) * 2.0)
        * stem_boost
        * file_path_penalty(&block.path)
}

/// Best first; later blocks of a file count for less, so one file does not fill the top.
pub(super) fn rank(blocks: Vec<Block>, pattern: &str) -> Vec<Block> {
    if blocks.len() <= 1 {
        return blocks;
    }
    let terms = tokenize_identifier_terms(pattern);
    let mut scores: Vec<f64> = blocks.iter().map(|block| score(block, &terms)).collect();
    let mut max_score: f64 = 0.0;
    // Per file: the sum of its scores and its best block.
    let mut files: HashMap<&str, (f64, usize)> = HashMap::new();
    for (index, block) in blocks.iter().enumerate() {
        let value = scores[index];
        max_score = max_score.max(value);
        let entry = files.entry(&block.path).or_insert((0.0, index));
        entry.0 += value;
        if value > scores[entry.1] {
            entry.1 = index;
        }
    }
    let max_sum = files.values().map(|file| file.0).fold(0.0, f64::max);
    if max_score > 0.0 && max_sum > 0.0 {
        for &(sum, best) in files.values() {
            scores[best] += max_score * 0.2 * sum / max_sum;
        }
    }
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    let mut selected: HashMap<&str, i32> = HashMap::new();
    for &index in &order {
        let seen = selected.entry(&blocks[index].path).or_insert(0);
        scores[index] *= 0.5f64.powi(*seen);
        *seen += 1;
    }
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    let mut blocks: Vec<Option<Block>> = blocks.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|index| blocks[index].take())
        .collect()
}
