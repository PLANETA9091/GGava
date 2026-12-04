//! GGava classfile parser: JVMS chapter 4 structures with bounds-checked,
//! allocation-conscious parsing. Used by the runtime loader and by
//! `ggava-javap`.

mod class;
mod const_pool;
mod error;
mod reader;
pub mod javap;

pub use class::{acc, parse, BootstrapMethod, ClassFile, Code, ConstValue, ExceptionHandler, Field, Method, MAGIC, MAX_MAJOR};
pub use const_pool::{CpEntry, ConstantPool, RefKind, TAG_CLASS, TAG_INVOKE_DYNAMIC, TAG_METHOD_HANDLE};
pub use error::{ClassFileError, Result};
pub use reader::{decode_modified_utf8, Reader};
