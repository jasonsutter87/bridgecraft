//! With the real model, which is too large to keep here. BRIDGECRAFT_MODEL is a folder with its three files:
//!   BRIDGECRAFT_MODEL=~/model cargo test -p bridgecraft-sight --test real_model -- --ignored --nocapture
//! `sight/model.py` makes them. `reference.json` has what the model's own tokenizer gives, and what the model says
//! about the sample photos at full size, before its numbers were rounded, in Microsoft's ONNX Runtime.
use bridgecraft_sight::{likeness, Eyes, Reader, SIZE};
use serde_json::Value;
use std::path::PathBuf;
use std::time::Instant;

fn folder() -> PathBuf { std::env::var_os("BRIDGECRAFT_MODEL").expect("BRIDGECRAFT_MODEL is the model's folder").into() }
fn here() -> PathBuf { env!("CARGO_MANIFEST_DIR").into() }
fn list(v: &Value) -> &Vec<Value> { v.as_array().unwrap() }

/// They run one after the other, because they measure time and need a lot of memory.
#[test]
#[ignore = "needs the model"]
fn it_sees_and_reads_as_the_reference_does() {
    let reference: Value = serde_json::from_slice(&std::fs::read(here().join("tests/reference.json")).unwrap()).unwrap();

    let start = Instant::now();
    let reader = Reader::open(&folder()).unwrap();
    println!("the text half opened in {:?}", start.elapsed());
    for t in list(&reference["numbers"]) {
        let text = t["text"].as_str().unwrap();
        let mut want: Vec<i32> = list(&t["numbers"]).iter().map(|n| n.as_i64().unwrap() as i32).collect();
        want.resize(64, 0);
        assert_eq!(reader.numbers(text), want, "{text:?}");
    }
    let searches = list(&reference["searches"]);
    let start = Instant::now();
    let texts: Vec<Vec<f32>> = searches.iter().map(|s| reader.read(s["text"].as_str().unwrap()).unwrap()).collect();
    println!("{:?} for a text", start.elapsed() / searches.len() as u32);
    drop(reader);

    let start = Instant::now();
    let eyes = Eyes::open(&folder()).unwrap();
    println!("the photo half opened in {:?}", start.elapsed());
    let names: Vec<&str> = list(&reference["photos"]).iter().map(|p| p.as_str().unwrap()).collect();
    let pictures: Vec<_> = names.iter().map(|n| image::open(here().join("../web/samples").join(n)).unwrap().to_rgba8()).collect();
    let start = Instant::now();
    let photos: Vec<Vec<f32>> = pictures.iter().map(|p| eyes.look(p).unwrap()).collect();
    println!("{:?} for a photo", start.elapsed() / pictures.len() as u32);
    assert!(photos.iter().chain(&texts).all(|v| v.len() == SIZE && (likeness(v, v) - 1.).abs() < 1e-4));
    assert_eq!(eyes.look(&pictures[0]).unwrap(), photos[0], "the same photo gives the same numbers");

    // What rounding may cost. Where photos are closer than that, their order says nothing.
    const ROUNDING: f32 = 0.025;
    let (mut furthest, mut squares, mut clear): (f32, f32, usize) = (0., 0., 0);
    for (s, text) in searches.iter().zip(&texts) {
        let ours: Vec<f32> = photos.iter().map(|p| likeness(text, p)).collect();
        let theirs: Vec<f32> = list(&s["scores"]).iter().map(|n| n.as_f64().unwrap() as f32).collect();
        squares += ours.iter().zip(&theirs).map(|(a, b)| (a - b).powi(2)).sum::<f32>();
        furthest = ours.iter().zip(&theirs).fold(furthest, |f, (a, b)| f.max((a - b).abs()));
        let wanted = |i: usize| list(&s["first"]).iter().any(|f| names[i].ends_with(&format!("/{}.webp", f.as_str().unwrap())));
        // How far the worst of those that fit is above the best of the others.
        let lead = |scores: &[f32]| {
            let of = |fits: bool| scores.iter().enumerate().filter(move |(i, _)| wanted(*i) == fits).map(|(_, s)| *s);
            of(true).fold(f32::MAX, f32::min) - of(false).fold(f32::MIN, f32::max)
        };
        if lead(&theirs) > ROUNDING { clear += 1; assert!(lead(&ours) > 0., "{}", s["text"]) }
    }
    let usual = (squares / (searches.len() * photos.len()) as f32).sqrt();
    println!("usually {usual:.4} and at most {furthest:.4} from the reference, and {clear} of {} searches with a clear answer", searches.len());
    // 0.0057 to 0.0063 on Macs with Apple and Intel processors, Windows and Linux. One that is far off is mostly chance.
    assert!(usual < 0.008 && furthest < 0.035, "{usual} {furthest}");
    assert!(clear >= 8, "only {clear} searches have a clear answer");
}
