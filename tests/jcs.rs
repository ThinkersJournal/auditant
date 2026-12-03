//! RFC 8785 (JSON Canonicalization Scheme) test data against the canonicaliser the chain hashes with
//! (ROADMAP row 4). Data copied from <https://www.rfc-editor.org/rfc/rfc8785.txt>, sections 3.2.2 to
//! 3.2.4 and Appendix B (A. Rundgren, B. Jordan, S. Erdtman, June 2020; Copyright (c) 2020 IETF
//! Trust and the persons identified as the document authors).
use auditant::*;
use serde_json::{Value, json};
use serde_json_canonicalizer::{to_string, to_vec};

#[test]
fn sections_3_2_2_to_3_2_4_sample() {
    let input = r#"     {
       "numbers": [333333333.33333329, 1E30, 4.50,
                   2e-3, 0.000000000000000000000000001],
       "string": "\u20ac$\u000F\u000aA'\u0042\u0022\u005c\\\"\/",
       "literals": [null, true, false]
     }"#;
    let hex = "7b 22 6c 69 74 65 72 61 6c 73 22 3a 5b 6e 75 6c 6c 2c 74 72
        75 65 2c 66 61 6c 73 65 5d 2c 22 6e 75 6d 62 65 72 73 22 3a
        5b 33 33 33 33 33 33 33 33 33 2e 33 33 33 33 33 33 33 2c 31
        65 2b 33 30 2c 34 2e 35 2c 30 2e 30 30 32 2c 31 65 2d 32 37
        5d 2c 22 73 74 72 69 6e 67 22 3a 22 e2 82 ac 24 5c 75 30 30
        30 66 5c 6e 41 27 42 5c 22 5c 5c 5c 5c 5c 22 2f 22 7d";
    let want: Vec<u8> = hex
        .split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect();
    let v: Value = serde_json::from_str(input).unwrap();
    assert_eq!(to_vec(&v).unwrap(), want);
}

#[test]
fn section_3_2_3_sorts_by_utf16_code_units() {
    let input = r#"     {
       "\u20ac": "Euro Sign",
       "\r": "Carriage Return",
       "\ufb33": "Hebrew Letter Dalet With Dagesh",
       "1": "One",
       "\ud83d\ude00": "Emoji: Grinning Face",
       "\u0080": "Control",
       "\u00f6": "Latin Small Letter O With Diaeresis"
     }"#;
    let out = to_string(&serde_json::from_str::<Value>(input).unwrap()).unwrap();
    let order = [
        "Carriage Return",
        "One",
        "Control",
        "Latin Small Letter O With Diaeresis",
        "Euro Sign",
        "Emoji: Grinning Face",
        "Hebrew Letter Dalet With Dagesh",
    ];
    let at: Vec<usize> = order.iter().map(|s| out.find(s).unwrap()).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{out}");
}

/// Appendix B, Table 1: IEEE 754 bits and JSON representation (NaN and Infinity are below).
const NUMBERS: &[(u64, &str)] = &[
    (0x0000000000000000, "0"),
    (0x8000000000000000, "0"),
    (0x0000000000000001, "5e-324"),
    (0x8000000000000001, "-5e-324"),
    (0x7fefffffffffffff, "1.7976931348623157e+308"),
    (0xffefffffffffffff, "-1.7976931348623157e+308"),
    (0x4340000000000000, "9007199254740992"),
    (0xc340000000000000, "-9007199254740992"),
    (0x4430000000000000, "295147905179352830000"),
    (0x44b52d02c7e14af5, "9.999999999999997e+22"),
    (0x44b52d02c7e14af6, "1e+23"),
    (0x44b52d02c7e14af7, "1.0000000000000001e+23"),
    (0x444b1ae4d6e2ef4e, "999999999999999700000"),
    (0x444b1ae4d6e2ef4f, "999999999999999900000"),
    (0x444b1ae4d6e2ef50, "1e+21"),
    (0x3eb0c6f7a0b5ed8c, "9.999999999999997e-7"),
    (0x3eb0c6f7a0b5ed8d, "0.000001"),
    (0x41b3de4355555553, "333333333.3333332"),
    (0x41b3de4355555554, "333333333.33333325"),
    (0x41b3de4355555555, "333333333.3333333"),
    (0x41b3de4355555556, "333333333.3333334"),
    (0x41b3de4355555557, "333333333.33333343"),
    (0xbecbf647612f3696, "-0.0000033333333333333333"),
    (0x43143ff3c1cb0959, "1424953923781206.2"),
];

#[test]
fn appendix_b_numbers() {
    for &(bits, want) in NUMBERS {
        assert_eq!(
            to_string(&f64::from_bits(bits)).unwrap(),
            want,
            "{bits:016x}"
        );
    }
    assert!(
        to_string(&f64::NAN).is_err(),
        "NaN: {:?}",
        to_string(&f64::NAN)
    );
    assert!(
        to_string(&f64::INFINITY).is_err(),
        "Inf: {:?}",
        to_string(&f64::INFINITY)
    );
}

/// A stored record is re-read and re-hashed: text to value and back must not move a number.
#[test]
fn numbers_survive_a_round_trip_through_stored_json() {
    let mut bad = Vec::new();
    for &(bits, _) in NUMBERS {
        let v = serde_json::to_value(f64::from_bits(bits)).unwrap();
        let back: Value = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        if to_string(&v).unwrap() != to_string(&back).unwrap() {
            bad.push(format!("{bits:016x}"));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

fn event(n: Value) -> Event {
    Event {
        time: "2026-12-03T00:00:00Z".into(),
        schema: "t/1".into(),
        key_id: None,
        body: json!({"a": [{"n": n}]}),
    }
}

/// The canonicaliser rounds integers past 2^53, so the chain must refuse them.
#[test]
fn integers_the_canonical_form_cannot_hold_are_refused() {
    assert_eq!(
        to_string(&json!(9007199254740992u64)).unwrap(),
        to_string(&json!(9007199254740993u64)).unwrap(),
        "the reason for the refusal"
    );
    for n in [
        json!(9007199254740992u64),
        json!(9007199254740993u64),
        json!(-9007199254740992i64),
        json!(u64::MAX),
        json!(i64::MIN),
    ] {
        let got = MemTrail::default().emit(event(n.clone())).cloned();
        assert_eq!(got, Err(Error::UnsafeInteger { seq: 0 }), "{n}");
    }
}

/// Control: the largest exact integers are accepted, and an edit past them is not silent.
#[test]
fn an_edit_past_the_exact_range_fails_verify() {
    for (stored, edited) in [
        (json!(9007199254740991u64), json!(9007199254740993u64)),
        (json!(-9007199254740991i64), json!(-9007199254740993i64)),
    ] {
        let mut t = MemTrail::default();
        t.emit(event(stored)).unwrap();
        verify(&t.records).unwrap();
        t.records[0].body["a"][0]["n"] = edited;
        assert_eq!(verify(&t.records), Err(Error::UnsafeInteger { seq: 0 }));
    }
}

/// A double stored where the writer put one is not an integer and keeps working.
#[test]
fn large_floats_are_still_accepted() {
    let mut t = MemTrail::default();
    t.emit(event(json!(1e30))).unwrap();
    verify(&t.records).unwrap();
}
