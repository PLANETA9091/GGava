//! Java exception propagation: a `Throw` carries the heap ref of a
//! Throwable instance up the Rust call stack until an interpreter frame
//! with a matching handler (or the VM boundary) catches it.

use crate::value::Ref;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Throw {
    pub exc: Ref,
}

impl Throw {
    pub fn new(exc: Ref) -> Throw {
        Throw { exc }
    }
}
