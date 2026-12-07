//! Embedded English verb lexicon derived from WordNet 3.0 via `spacy-lookups-data`.
//!
//! Lookups binary-search the sorted, newline-delimited static byte slices
//! directly in `.rodata` with zero heap allocations and zero startup scan.

use std::cmp::Ordering;

const VERBS_RAW: &[u8] = include_bytes!("../data/verbs.txt");
const VERB_EXCEPTIONS_RAW: &[u8] = include_bytes!("../data/verb_exceptions.tsv");

/// Software-engineering imperative verbs absent from WordNet's base verb index.
/// Must remain sorted in ASCII ascending order for binary search.
pub const DEV_VERBS: &[&str] = &[
    "autodetect",
    "autofix",
    "autoformat",
    "backport",
    "benchmark",
    "cherry-pick",
    "cross-compile",
    "debounce",
    "dedup",
    "deduplicate",
    "deflake",
    "deinit",
    "delint",
    "deprecate",
    "dereference",
    "deserialize",
    "destructure",
    "desugar",
    "dockerize",
    "dogfood",
    "fuzz",
    "hardcode",
    "hydrate",
    "init",
    "inline",
    "lint",
    "memoize",
    "monomorphize",
    "parameterize",
    "polyfill",
    "postprocess",
    "precompile",
    "prefetch",
    "preload",
    "preprocess",
    "rate-limit",
    "re-add",
    "re-enable",
    "re-export",
    "re-index",
    "re-order",
    "re-render",
    "re-run",
    "re-use",
    "rebalance",
    "rebase",
    "reconnect",
    "reexport",
    "refactor",
    "reformat",
    "rehydrate",
    "reimplement",
    "reindex",
    "relabel",
    "repack",
    "repackage",
    "reparse",
    "rerender",
    "reroute",
    "resync",
    "retag",
    "rollback",
    "symlink",
    "transpile",
    "typecheck",
    "unapprove",
    "unbreak",
    "unbundle",
    "uncomment",
    "unexport",
    "unhide",
    "unignore",
    "unlink",
    "unmount",
    "unpin",
    "unpublish",
    "unquote",
    "unregister",
    "unset",
    "unskip",
    "unstage",
    "unsubscribe",
    "untrack",
    "unvendor",
    "upsert",
    "vendor",
    "version",
    "virtualize",
];

/// Words present in WordNet's verb index (obscure verb senses or irregular
/// past-tense collisions) that indicate a non-imperative commit subject in practice.
/// Must remain sorted in ASCII ascending order for binary search.
pub const NON_IMPERATIVE: &[&str] = &[
    "bug", "feature", "fell", "felt", "found", "initial", "saw", "wip", "wound",
];

/// Return `true` if `word` (expected lowercase) is in the WordNet base verb index.
#[inline]
pub fn is_wordnet_verb(word: &str) -> bool {
    binary_search_line(VERBS_RAW, word.as_bytes(), |line| line).is_some()
}

/// Return `true` if `word` (expected lowercase) is in the built-in software verb list.
#[inline]
pub fn is_dev_verb(word: &str) -> bool {
    DEV_VERBS.binary_search(&word).is_ok()
}

/// Return `true` if `word` (expected lowercase) is in the built-in non-imperative denylist.
#[inline]
pub fn is_default_non_imperative(word: &str) -> bool {
    NON_IMPERATIVE.binary_search(&word).is_ok()
}

/// Look up an irregular verb inflection (e.g. `"wrote"` -> `Some("write")`).
#[inline]
pub fn irregular_verb_lemma(word: &str) -> Option<&'static str> {
    let line = binary_search_line(VERB_EXCEPTIONS_RAW, word.as_bytes(), |line| {
        match line.iter().position(|&b| b == b'\t') {
            Some(tab) => &line[..tab],
            None => line,
        }
    })?;
    let tab = line.iter().position(|&b| b == b'\t')?;
    std::str::from_utf8(&line[tab + 1..]).ok()
}

/// Binary-search a sorted, `\n`-terminated UTF-8 byte table in place.
///
/// Invariant: `lo` is always on a line boundary (or `== hi`), and `hi` is
/// always on a line boundary (or `data.len()`).
fn binary_search_line<'a>(
    data: &'a [u8],
    key: &[u8],
    extract_key: impl Fn(&'a [u8]) -> &'a [u8],
) -> Option<&'a [u8]> {
    let mut lo = 0usize;
    let mut hi = data.len();

    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let line_start = data[lo..mid]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(lo, |offset| lo + offset + 1);
        let line_end = data[mid..hi]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(hi, |offset| mid + offset);

        let raw_line = &data[line_start..line_end];
        let line = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        match extract_key(line).cmp(key) {
            Ordering::Equal => return Some(line),
            Ordering::Less => lo = (line_end + 1).min(hi),
            Ordering::Greater => hi = line_start,
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use crate::lexicon::{
        DEV_VERBS, NON_IMPERATIVE, VERB_EXCEPTIONS_RAW, VERBS_RAW, binary_search_line,
        irregular_verb_lemma, is_default_non_imperative, is_dev_verb, is_wordnet_verb,
    };

    #[test]
    fn static_tables_are_sorted_and_well_formed() {
        let verbs: Vec<&str> = std::str::from_utf8(VERBS_RAW)
            .expect("valid utf-8")
            .lines()
            .collect();
        assert!(!verbs.is_empty());
        assert!(verbs.windows(2).all(|w| w[0] < w[1]));

        let exceptions: Vec<(&str, &str)> = std::str::from_utf8(VERB_EXCEPTIONS_RAW)
            .expect("valid utf-8")
            .lines()
            .map(|l| l.split_once('\t').expect("tab-delimited row"))
            .collect();
        assert!(!exceptions.is_empty());
        assert!(exceptions.windows(2).all(|w| w[0].0 < w[1].0));

        assert!(DEV_VERBS.windows(2).all(|w| w[0] < w[1]));
        assert!(NON_IMPERATIVE.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn zero_alloc_binary_search_finds_every_verb_and_exception() {
        let verbs = std::str::from_utf8(VERBS_RAW).expect("valid utf-8");
        for verb in verbs.lines() {
            assert!(is_wordnet_verb(verb), "missing verb: {verb}");
        }

        let exceptions = std::str::from_utf8(VERB_EXCEPTIONS_RAW).expect("valid utf-8");
        for line in exceptions.lines() {
            let (inflected, base) = line.split_once('\t').expect("tab-delimited");
            assert_eq!(
                irregular_verb_lemma(inflected),
                Some(base),
                "wrong lemma for {inflected}"
            );
        }
    }

    #[test]
    fn misses_boundary_and_absent_keys() {
        assert!(!is_wordnet_verb(""));
        assert!(!is_wordnet_verb("0000"));
        assert!(!is_wordnet_verb("added"));
        assert!(!is_wordnet_verb("zzzzzz"));
        assert_eq!(irregular_verb_lemma(""), None);
        assert_eq!(irregular_verb_lemma("0000"), None);
        assert_eq!(irregular_verb_lemma("notaword"), None);
        assert_eq!(irregular_verb_lemma("zzzzzz"), None);
        assert!(is_dev_verb("refactor"));
        assert!(is_dev_verb("cherry-pick"));
        assert!(!is_dev_verb("notadevverb"));
        assert!(is_default_non_imperative("found"));
        assert!(is_default_non_imperative("bug"));
        assert!(!is_default_non_imperative("add"));
    }

    #[test]
    fn binary_search_handles_crlf_line_endings() {
        let crlf_verbs = b"add\r\nbound\r\nclarify\r\nwrite\r\n";
        for word in ["add", "bound", "clarify", "write"] {
            assert_eq!(
                binary_search_line(crlf_verbs, word.as_bytes(), |line| line),
                Some(word.as_bytes()),
                "failed to find {word} in CRLF table"
            );
        }
        assert_eq!(
            binary_search_line(crlf_verbs, b"missing", |line| line),
            None
        );

        let crlf_exc = b"did\tdo\r\nfound\tfind\r\nwrote\twrite\r\n";
        let row = binary_search_line(crlf_exc, b"wrote", |line| {
            line.split(|&b| b == b'\t').next().unwrap_or(line)
        })
        .expect("found wrote");
        assert_eq!(row, b"wrote\twrite");
    }
}
