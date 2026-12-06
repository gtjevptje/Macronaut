// SPDX-License-Identifier: GPL-3.0-or-later
//! Variables: `{name}` substitution, comparisons, and the Set-variable maths.

use crate::value::{Value, parse_num};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// The variables of a run, in the order they were declared.
pub type Vars = IndexMap<String, Value>;

/// Replace every `{name}` in `text` with that variable's value, in the order
/// the variables were declared.
pub fn substitute(text: &str, vars: &Vars) -> String {
    if !text.contains('{') {
        return text.to_string();
    }
    let mut out = text.to_string();
    for (k, v) in vars {
        let token = format!("{{{k}}}");
        if out.contains(&token) {
            out = out.replace(&token, &v.to_string());
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
/// How a variable condition compares.
pub enum CmpOp {
    #[default]
    #[serde(rename = "==")]
    /// Equal: as numbers when both sides read as numbers, else as text.
    Eq,
    #[serde(rename = "!=")]
    /// Not equal.
    Ne,
    #[serde(rename = "<")]
    /// Less than; false unless both sides are numbers.
    Lt,
    #[serde(rename = ">")]
    /// Greater than.
    Gt,
    #[serde(rename = "<=")]
    /// Less than or equal.
    Le,
    #[serde(rename = ">=")]
    /// Greater than or equal.
    Ge,
    #[serde(rename = "contains")]
    /// The variable's text contains the value.
    Contains,
}

impl CmpOp {
    /// The operator as written in a summary.
    pub fn symbol(self) -> &'static str {
        match self {
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Gt => ">",
            CmpOp::Le => "<=",
            CmpOp::Ge => ">=",
            CmpOp::Contains => "contains",
        }
    }
    /// Read an operator; one it does not know reads as "not equal", as Macronaut 2.x read it.
    pub fn parse(s: &str) -> CmpOp {
        match s.trim() {
            "==" => CmpOp::Eq,
            "<" => CmpOp::Lt,
            ">" => CmpOp::Gt,
            "<=" => CmpOp::Le,
            ">=" => CmpOp::Ge,
            "contains" => CmpOp::Contains,
            // 2.x treated every operator it did not know as "not equal".
            _ => CmpOp::Ne,
        }
    }
}

/// Compare variable `name` against `value` (which may hold `{tokens}`).
/// An ordering against something that is not a number is false; equality
/// compares as numbers when both sides read as numbers, else as text.
pub fn compare(name: &str, op: CmpOp, value: &str, vars: &Vars) -> bool {
    let raw = substitute(value, vars);
    let cur = vars.get(name).cloned().unwrap_or_default();
    let cn = cur.as_num();
    let rn = parse_num(&raw);
    match op {
        CmpOp::Lt | CmpOp::Gt | CmpOp::Le | CmpOp::Ge => match (cn, rn) {
            (Some(c), Some(r)) => match op {
                CmpOp::Lt => c < r,
                CmpOp::Gt => c > r,
                CmpOp::Le => c <= r,
                _ => c >= r,
            },
            _ => false,
        },
        CmpOp::Contains => cur.to_string().contains(&raw),
        CmpOp::Eq | CmpOp::Ne => {
            let eq = match (cn, rn) {
                (Some(c), Some(r)) => c == r,
                _ => cur.to_string() == raw,
            };
            if op == CmpOp::Eq { eq } else { !eq }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
/// What a Set-variable step does to its variable.
pub enum SetOp {
    #[default]
    /// Replace the value.
    Set,
    /// Add a number.
    Add,
    /// Subtract a number.
    Sub,
    /// Multiply by a number.
    Mul,
    /// Divide by a number; by zero leaves the value.
    Div,
}

impl SetOp {
    /// The operator as written in a summary.
    pub fn symbol(self) -> &'static str {
        match self {
            SetOp::Set => "=",
            SetOp::Add => "+=",
            SetOp::Sub => "-=",
            SetOp::Mul => "*=",
            SetOp::Div => "/=",
        }
    }
    /// Read an operation name; anything unknown is a plain set.
    pub fn parse(s: &str) -> SetOp {
        match s.trim() {
            "add" => SetOp::Add,
            "sub" => SetOp::Sub,
            "mul" => SetOp::Mul,
            "div" => SetOp::Div,
            _ => SetOp::Set,
        }
    }
}

/// Apply a Set-variable step. An empty name does nothing; maths with text
/// that is not a number does nothing; dividing by zero leaves the value.
pub fn apply_set(name: &str, op: SetOp, value: &str, vars: &mut Vars) {
    if name.is_empty() {
        return;
    }
    let val = substitute(value, vars);
    if op == SetOp::Set {
        let v = match parse_num(&val) {
            Some(n) => Value::tidy(n),
            None => Value::Text(val),
        };
        vars.insert(name.to_string(), v);
        return;
    }
    let cur = vars.get(name).and_then(Value::as_num).unwrap_or(0.0);
    let cur = if cur.is_nan() { 0.0 } else { cur };
    let Some(other) = parse_num(&val) else { return };
    let res = match op {
        SetOp::Add => cur + other,
        SetOp::Sub => cur - other,
        SetOp::Mul => cur * other,
        SetOp::Div => {
            if other != 0.0 {
                cur / other
            } else {
                cur
            }
        }
        SetOp::Set => unreachable!(),
    };
    vars.insert(name.to_string(), Value::tidy(res));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, Value)]) -> Vars {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn substitute_replaces_tokens_and_leaves_unknown_ones() {
        let v = vars(&[("n", Value::Int(3)), ("who", "me".into())]);
        assert_eq!(substitute("hi {who} x{n} {nope}", &v), "hi me x3 {nope}");
        assert_eq!(substitute("plain", &v), "plain");
    }

    #[test]
    fn set_keeps_whole_numbers_tidy() {
        let mut v = Vars::new();
        apply_set("a", SetOp::Set, "5", &mut v);
        assert_eq!(v["a"], Value::Int(5));
        apply_set("a", SetOp::Set, "2.5", &mut v);
        assert_eq!(v["a"], Value::Num(2.5));
        apply_set("a", SetOp::Set, "hello", &mut v);
        assert_eq!(v["a"], Value::Text("hello".into()));
        apply_set("", SetOp::Set, "1", &mut v);
        assert_eq!(v.len(), 1);
    }

    #[test]
    fn maths_ops() {
        let mut v = vars(&[("c", Value::Int(10))]);
        apply_set("c", SetOp::Add, "5", &mut v);
        assert_eq!(v["c"], Value::Int(15));
        apply_set("c", SetOp::Sub, "0.5", &mut v);
        assert_eq!(v["c"], Value::Num(14.5));
        apply_set("c", SetOp::Mul, "2", &mut v);
        assert_eq!(v["c"], Value::Int(29));
        apply_set("c", SetOp::Div, "0", &mut v);
        assert_eq!(v["c"], Value::Int(29));
        apply_set("c", SetOp::Add, "x", &mut v);
        assert_eq!(v["c"], Value::Int(29));
        apply_set("new", SetOp::Add, "1", &mut v);
        assert_eq!(v["new"], Value::Int(1));
    }

    #[test]
    fn set_can_use_another_variable() {
        let mut v = vars(&[("a", Value::Int(4))]);
        apply_set("b", SetOp::Set, "{a}", &mut v);
        assert_eq!(v["b"], Value::Int(4));
    }

    #[test]
    fn compare_numbers_and_text() {
        let v = vars(&[
            ("n", Value::Int(5)),
            ("s", "abc".into()),
            ("t", "5.0".into()),
        ]);
        assert!(compare("n", CmpOp::Eq, "5", &v));
        assert!(compare("n", CmpOp::Eq, "5.0", &v));
        assert!(compare("t", CmpOp::Eq, "5", &v));
        assert!(compare("n", CmpOp::Ne, "6", &v));
        assert!(compare("n", CmpOp::Lt, "6", &v));
        assert!(compare("n", CmpOp::Ge, "5", &v));
        assert!(!compare("s", CmpOp::Lt, "6", &v));
        assert!(compare("s", CmpOp::Contains, "bc", &v));
        assert!(compare("s", CmpOp::Eq, "abc", &v));
        assert!(compare("missing", CmpOp::Eq, "", &v));
        assert!(compare("n", CmpOp::Eq, "{n}", &v));
    }
}
