//! Okapi BM25 over the lines of one file, for searches whose exact pattern found nothing.

use rustc_hash::{FxHashMap, FxHashSet};

use crate::identifier::{file_stem_tokens, is_stopword};
use crate::line_terms::{tokenize_line_ascii, tokenize_line_unicode};
use crate::symbol::{detect_line_symbol, node_kind_boost};

/// A ranked line, by zero-based index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bm25Match {
    pub index: usize,
    pub score: f64,
}

/// Up to five lines, in file order, that best cover two or more query terms within a three-line window.
pub fn find_bm25_lines_in_file(
    lines: &[&str],
    query_terms: &[String],
    file_path: Option<&str>,
) -> Vec<Bm25Match> {
    let mut filtered: Vec<String> = Vec::with_capacity(query_terms.len());
    let mut seen: FxHashSet<String> = FxHashSet::default();
    for term in query_terms {
        let normalized = term.to_lowercase();
        if normalized.encode_utf16().count() >= 2
            && !is_stopword(&normalized)
            && seen.insert(normalized.clone())
        {
            filtered.push(normalized);
        }
    }
    let m = filtered.len();
    if m < 2 {
        return Vec::new();
    }

    let k1: f64 = 1.5;
    let b: f64 = 0.5;
    let avgdl: f64 = 12.0;

    let stem_parts = match file_path {
        Some(fp) if !fp.is_empty() => file_stem_tokens(fp),
        _ => FxHashSet::default(),
    };
    let stem_len = stem_parts.len();

    let mut term_map: FxHashMap<&str, usize> =
        FxHashMap::with_capacity_and_hasher(m, Default::default());
    let mut stem_tf: Vec<u32> = vec![0; m];
    for (idx, term) in filtered.iter().enumerate() {
        term_map.insert(term.as_str(), idx);
        if stem_parts.contains(term.as_str()) {
            stem_tf[idx] = 1;
        }
    }

    let n = lines.len();
    let mut line_tok_counts: Vec<usize> = vec![0; n];
    let mut tf_grid: Vec<u32> = vec![0; n * m];
    let mut df: Vec<u32> = vec![0; m];
    let mut lower_buf: Vec<u8> = Vec::with_capacity(128);
    let mut parts_buf: Vec<String> = Vec::with_capacity(16);

    for (i, line) in lines.iter().enumerate() {
        let row = &mut tf_grid[i * m..(i + 1) * m];
        let count = if line.is_ascii() {
            tokenize_line_ascii(line, &term_map, row, &mut lower_buf)
        } else {
            tokenize_line_unicode(line, &term_map, row, &mut parts_buf)
        };
        line_tok_counts[i] = count;
        if count > 0 {
            for t_idx in 0..m {
                if row[t_idx] > 0 {
                    df[t_idx] += 1;
                }
            }
        }
    }

    let n_docs = n.max(1) as f64;
    let mut idf: Vec<f64> = Vec::with_capacity(m);
    for &doc_freq in &df {
        let dff = doc_freq as f64;
        let val = (1.0 + (n_docs - dff + 0.5) / (dff + 0.5)).ln();
        idf.push(val.max(0.2));
    }

    let min_required = ((m as f64 * 0.5).ceil() as usize).max(2);
    let mut scored: Vec<(usize, f64)> = Vec::new();

    for index in 0..n {
        let cur_count = line_tok_counts[index];
        if cur_count == 0 {
            continue;
        }
        let prev_count = if index > 0 {
            line_tok_counts[index - 1]
        } else {
            0
        };
        let next_count = if index + 1 < n {
            line_tok_counts[index + 1]
        } else {
            0
        };
        let doc_len = (prev_count + cur_count + next_count + stem_len).max(1) as f64;

        let cur_row = &tf_grid[index * m..(index + 1) * m];
        let prev_row = if index > 0 {
            Some(&tf_grid[(index - 1) * m..index * m])
        } else {
            None
        };
        let next_row = if index + 1 < n {
            Some(&tf_grid[(index + 1) * m..(index + 2) * m])
        } else {
            None
        };

        let mut matched_in_window = 0usize;
        let mut matched_on_line = 0usize;
        let mut bm25 = 0.0f64;

        for t_idx in 0..m {
            let cur_tf = cur_row[t_idx];
            let freq = cur_tf
                + prev_row.map_or(0, |r| r[t_idx])
                + next_row.map_or(0, |r| r[t_idx])
                + stem_tf[t_idx];
            if freq > 0 {
                matched_in_window += 1;
                let ff = freq as f64;
                let tf_part = (ff * (k1 + 1.0)) / (ff + k1 * (1.0 - b + b * (doc_len / avgdl)));
                bm25 += idf[t_idx] * tf_part;
            }
            if cur_tf > 0 {
                matched_on_line += 1;
            }
        }

        if matched_in_window < min_required || matched_on_line == 0 {
            continue;
        }

        let coverage = matched_in_window as f64 / m as f64;
        let coverage_boost = 1.0 + coverage.powf(1.5) * 2.0;
        let node_boost = match detect_line_symbol(lines[index]) {
            Some(symbol) => node_kind_boost(symbol.kind) * 1.5,
            None => 1.0,
        };
        scored.push((index, bm25 * coverage_boost * node_boost));
    }

    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut picked: Vec<(usize, f64)> = Vec::with_capacity(5);
    for item in scored {
        if picked
            .iter()
            .any(|existing| existing.0.abs_diff(item.0) <= 2)
        {
            continue;
        }
        picked.push(item);
        if picked.len() >= 5 {
            break;
        }
    }
    picked.sort_by_key(|item| item.0);

    picked
        .into_iter()
        .map(|(index, score)| Bm25Match { index, score })
        .collect()
}
