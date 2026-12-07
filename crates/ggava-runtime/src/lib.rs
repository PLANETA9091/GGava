// GGava — a Rust JVM interpreter over real JDK 25 classfiles.
#![allow(dead_code)]

pub mod heap;
pub mod vm;
pub mod decode;
pub mod interp;

pub use heap::{Heap, Obj, Ref, Value};
pub use vm::{ClassState, LambdaInfo, NativeFn, Vm};

/// A Java-level exception in flight: the heap ref of the Throwable instance.
#[derive(Clone, Copy, Debug)]
pub struct Throw {
    pub exc: Ref,
}

impl Throw {
    pub fn new(exc: Ref) -> Self {
        Throw { exc }
    }
}
