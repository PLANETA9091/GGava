//! Non-Java VM errors (classpath, malformed classes, misuse). Java-level
//! exceptions are `Throw`s carrying heap refs instead.

use std::fmt;

#[derive(Debug, Clone)]
pub enum VmError {
    Classpath(String),
    ClassFormat(String),
    NoClassDefFound(String),
    Unsupported(String),
    Io(String),
}

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VmError::Classpath(m) => write!(f, "classpath error: {m}"),
            VmError::ClassFormat(m) => write!(f, "class format error: {m}"),
            VmError::NoClassDefFound(n) => write!(f, "NoClassDefFoundError: {n}"),
            VmError::Unsupported(m) => write!(f, "unsupported: {m}"),
            VmError::Io(m) => write!(f, "io error: {m}"),
        }
    }
}

impl std::error::Error for VmError {}

impl From<ggava_classfile::ClassFileError> for VmError {
    fn from(e: ggava_classfile::ClassFileError) -> VmError {
        VmError::ClassFormat(e.to_string())
    }
}

impl From<std::io::Error> for VmError {
    fn from(e: std::io::Error) -> VmError {
        VmError::Io(e.to_string())
    }
}
