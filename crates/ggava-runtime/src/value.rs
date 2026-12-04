//! Runtime values: everything that lives on the operand stack, in locals,
//! in fields, and in statics. `Ref` is an index into the heap slab
//! (`0` is Java `null`).

use std::fmt;

/// Heap reference. 0 encodes Java `null`.
pub type Ref = u32;

/// Java value on the stack / in a local slot / in a field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Ref(Ref),
    /// Filler for the second slot of a category-2 (long/double) local.
    /// The JVM spec reserves slot n+1 after a long/double at n; we keep
    /// the slot occupied so that descriptor-computed local indices stay
    /// valid, but its content is never read.
    Vacant,
}

impl Value {
    pub fn null() -> Value {
        Value::Ref(0)
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Ref(0))
    }

    pub fn as_int(&self) -> i32 {
        match self {
            Value::Int(v) => *v,
            // JVM zero-local semantics: an unwritten slot reads as 0.
            Value::Vacant => 0,
            _ => {
                if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
                    eprintln!("[asint-panic] {:?}\n{}", self, std::backtrace::Backtrace::force_capture());
                }
                unreachable!("expected Int, got {:?}", self)
            }
        }
    }

    pub fn as_long(&self) -> i64 {
        match self {
            Value::Long(v) => *v,
            Value::Vacant => 0,
            _ => {
                if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1") {
                    eprintln!("[aslong-panic] {:?}\n{}", self, std::backtrace::Backtrace::force_capture());
                }
                unreachable!("expected Long, got {:?}", self)
            }
        }
    }

    pub fn as_float(&self) -> f32 {
        match self {
            Value::Float(v) => *v,
            Value::Vacant => 0.0,
            _ => unreachable!("expected Float, got {:?}", self),
        }
    }

    pub fn as_double(&self) -> f64 {
        match self {
            Value::Double(v) => *v,
            Value::Vacant => 0.0,
            _ => unreachable!("expected Double, got {:?}", self),
        }
    }

    pub fn as_ref(&self) -> Ref {
        match self {
            Value::Ref(r) => *r,
            // JVM zero-local semantics: an unwritten reference slot reads
            // as null (HotSpot zero-initializes frame locals). Vacant is
            // only produced for slots no argument/store ever filled.
            Value::Vacant => {
                if std::env::var("GGAVA_VAC_SOFT").ok().as_deref() == Some("1") {
                    eprintln!("[vac] as_ref(Vacant) -> null\n{}", std::backtrace::Backtrace::force_capture());
                }
                crate::NULL
            }
            _ => {
                if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
                    eprintln!("[asref-panic] {:?}\n{}", self, std::backtrace::Backtrace::force_capture());
                }
                unreachable!("expected Ref, got {:?}", self)
            }
        }
    }

    /// Default value for a field/local of descriptor type `d`.
    pub fn zero(desc: &str) -> Value {
        match desc.as_bytes().first() {
            Some(b'B') | Some(b'C') | Some(b'I') | Some(b'S') | Some(b'Z') => Value::Int(0),
            Some(b'J') => Value::Long(0),
            Some(b'F') => Value::Float(0.0),
            Some(b'D') => Value::Double(0.0),
            _ => Value::null(),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(v) => write!(f, "int {v}"),
            Value::Long(v) => write!(f, "long {v}"),
            Value::Float(v) => write!(f, "float {v}"),
            Value::Double(v) => write!(f, "double {v}"),
            Value::Ref(r) => write!(f, "ref {r}"),
            Value::Vacant => write!(f, "<vacant>"),
        }
    }
}

/// A JVM method descriptor split into parameter types and return type.
/// Types are raw descriptor type strings, e.g. `[Ljava/lang/String;`, `I`.
#[derive(Debug, Clone)]
pub struct Descriptor {
    pub params: Vec<String>,
    pub ret: String,
}

impl Descriptor {
    /// Parses `(II)Ljava/lang/String;` etc.
    pub fn parse(desc: &str) -> Descriptor {
        let bytes = desc.as_bytes();
        debug_assert!(bytes[0] == b'(', "bad descriptor {desc}");
        let mut params = Vec::new();
        let mut i = 1;
        while bytes[i] != b')' {
            let start = i;
            while bytes[i] == b'[' {
                i += 1;
            }
            if bytes[i] == b'L' {
                while bytes[i] != b';' {
                    i += 1;
                }
            }
            i += 1;
            params.push(desc[start..i].to_string());
        }
        let ret = desc[i + 1..].to_string();
        Descriptor { params, ret }
    }

    /// Number of local slots needed for the parameters (long/double = 2),
    /// excluding `this` for instance methods.
    pub fn param_slots(&self) -> usize {
        self.params.iter().map(|p| slot_width(p)).sum()
    }
}

/// 2 for J/D descriptors, 1 otherwise.
pub fn slot_width(desc: &str) -> usize {
    matches!(desc, "J" | "D") as usize + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_simple() {
        let d = Descriptor::parse("(II)I");
        assert_eq!(d.params, vec!["I", "I"]);
        assert_eq!(d.ret, "I");
        assert_eq!(d.param_slots(), 2);
    }

    #[test]
    fn parse_objects_and_arrays() {
        let d = Descriptor::parse("([Ljava/lang/String;J[D)V");
        assert_eq!(d.params, vec!["[Ljava/lang/String;", "J", "[D"]);
        assert_eq!(d.ret, "V");
        assert_eq!(d.param_slots(), 1 + 2 + 1);
    }

    #[test]
    fn parse_ctor() {
        let d = Descriptor::parse("(Ljava/lang/String;)V");
        assert_eq!(d.params, vec!["Ljava/lang/String;"]);
        assert_eq!(d.ret, "V");
    }

    #[test]
    fn zero_values() {
        assert_eq!(Value::zero("I"), Value::Int(0));
        assert_eq!(Value::zero("J"), Value::Long(0));
        assert_eq!(Value::zero("D"), Value::Double(0.0));
        assert_eq!(Value::zero("F"), Value::Float(0.0));
        assert_eq!(Value::zero("Ljava/lang/Object;"), Value::null());
        assert_eq!(Value::zero("[I"), Value::null());
    }
}
