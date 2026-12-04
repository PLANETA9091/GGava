//! Errors produced while parsing JVM classfiles.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum ClassFileError {
    /// Input ended before the structure said it should.
    UnexpectedEof { need: usize, have: usize, pos: usize },
    /// Magic number is not 0xCAFEBABE.
    BadMagic(u32),
    /// Unsupported classfile major version.
    UnsupportedVersion { major: u16, minor: u16 },
    /// A constant-pool tag byte is not a valid JVMS tag.
    BadConstantTag { tag: u8, index: usize },
    /// A referenced constant-pool index is out of range or of the wrong type.
    BadConstantIndex { index: usize, expected: &'static str },
    /// Malformed modified UTF-8 constant.
    BadUtf8 { index: usize },
    /// Anything else structural.
    Malformed(String),
}

impl fmt::Display for ClassFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClassFileError::UnexpectedEof { need, have, pos } => {
                write!(f, "unexpected end of input at offset {pos}: needed {need} bytes, have {have}")
            }
            ClassFileError::BadMagic(m) => {
                write!(f, "bad magic number: {m:#010x} (expected 0xCAFEBABE)")
            }
            ClassFileError::UnsupportedVersion { major, minor } => {
                write!(f, "unsupported classfile version {major}.{minor} (supported: 45.0-69.0)")
            }
            ClassFileError::BadConstantTag { tag, index } => {
                write!(f, "invalid constant pool tag {tag:#04x} at index {index}")
            }
            ClassFileError::BadConstantIndex { index, expected } => {
                write!(f, "constant pool index {index} is not {expected}")
            }
            ClassFileError::BadUtf8 { index } => {
                write!(f, "malformed modified UTF-8 in constant {index}")
            }
            ClassFileError::Malformed(msg) => write!(f, "malformed classfile: {msg}"),
        }
    }
}

impl std::error::Error for ClassFileError {}

pub type Result<T> = std::result::Result<T, ClassFileError>;
