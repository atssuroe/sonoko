//! The anime corpus (`fixtures/anime-parser/corpus.json`): titles in the forms anime indexers use, each with the
//! fields the bible's Parse table lists. Only the fields a case names are checked.
//!
//! The bible's gate: 99% of the corpus parses to the expected group, episodes, resolution and source.
//! `SONOKO_PARSER_FAILURES=1` prints every failing case.

use serde_json::Value;
use sonoko_parser::parse_release;

#[test]
fn anime_corpus() {
    let path = format!("{}/../../fixtures/anime-parser/corpus.json", env!("CARGO_MANIFEST_DIR"));
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).expect("corpus")).expect("valid corpus");
    let show = std::env::var_os("SONOKO_PARSER_FAILURES").is_some();
    let (mut passed, mut failed) = (0, Vec::new());
    for case in &cases {
        let title = case["title"].as_str().expect("title");
        let Some(release) = parse_release(title) else {
            failed.push(format!("{title}: not parsed"));
            continue;
        };
        let got = serde_json::to_value(&release).expect("serialises");
        let mut wrong = Vec::new();
        for (key, expected) in case.as_object().expect("object") {
            if key == "title" {
                continue;
            }
            let camel: String = key
                .split('_')
                .enumerate()
                .map(|(i, part)| if i == 0 { part.to_string() } else { part[..1].to_uppercase() + &part[1..] })
                .collect();
            let actual = got.get(&camel).cloned().unwrap_or(Value::Null);
            let same = match (expected, &actual) {
                // A list names tokens that must all be there.
                (Value::Array(want), Value::Array(have)) if key != "episodes" => want.iter().all(|token| have.contains(token)),
                (Value::Number(want), Value::Number(have)) => want.as_f64() == have.as_f64(),
                _ => *expected == actual,
            };
            if !same {
                wrong.push(format!("{key}: got {actual}, expected {expected}"));
            }
        }
        if wrong.is_empty() {
            passed += 1;
        } else {
            failed.push(format!("{title}: {}", wrong.join("; ")));
        }
    }
    if show {
        for line in &failed {
            eprintln!("FAIL {line}");
        }
    }
    let total = cases.len();
    eprintln!("anime corpus: {passed}/{total}");
    assert!(failed.is_empty(), "{} of {total} anime cases fail (SONOKO_PARSER_FAILURES=1 lists them)", failed.len());
}
