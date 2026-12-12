//! Constant pool (JVMS 4.4): parsing and typed accessors.

use crate::error::{ClassFileError, Result};
use crate::reader::Reader;

/// A single constant-pool entry, fully resolved at parse time.
#[derive(Debug, Clone, PartialEq)]
pub enum CpEntry {
    Utf8(String),
    Integer(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    /// Index of the Utf8 name.
    Class(u16),
    /// Index of the Utf8 bytes.
    String(u16),
    Ref {
        class_index: u16,
        nat_index: u16,
        kind: RefKind,
    },
    NameAndType { name_index: u16, desc_index: u16 },
    MethodHandle { kind: u8, ref_index: u16 },
    MethodType(u16),
    /// Constant_Dynamic: bootstrap_method_attr_index + name_and_type.
    Dynamic { bsm: u16, nat: u16 },
    InvokeDynamic { bsm: u16, nat: u16 },
    Module(u16),
    Package(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Field,
    Method,
    InterfaceMethod,
}

impl RefKind {
    pub fn from_tag(tag: u8) -> Option<RefKind> {
        match tag {
            9 => Some(RefKind::Field),
            10 => Some(RefKind::Method),
            11 => Some(RefKind::InterfaceMethod),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConstantPool {
    /// Slot i holds `Some(entry)` for a valid index; `None` for the unused
    /// second slot of Long/Double entries and for index 0.
    pub(crate) slots: Vec<Option<CpEntry>>,
}

pub const TAG_UTF8: u8 = 1;
pub const TAG_INTEGER: u8 = 3;
pub const TAG_FLOAT: u8 = 4;
pub const TAG_LONG: u8 = 5;
pub const TAG_DOUBLE: u8 = 6;
pub const TAG_CLASS: u8 = 7;
pub const TAG_STRING: u8 = 8;
pub const TAG_FIELDREF: u8 = 9;
pub const TAG_METHODREF: u8 = 10;
pub const TAG_IFACE_METHODREF: u8 = 11;
pub const TAG_NAME_AND_TYPE: u8 = 12;
pub const TAG_METHOD_HANDLE: u8 = 15;
pub const TAG_METHOD_TYPE: u8 = 16;
pub const TAG_DYNAMIC: u8 = 17;
pub const TAG_INVOKE_DYNAMIC: u8 = 18;
pub const TAG_MODULE: u8 = 20;
pub const TAG_PACKAGE: u8 = 21;

impl ConstantPool {
    pub fn empty() -> Self {
        ConstantPool { slots: vec![None] }
    }

    /// Deep heap content of the parsed pool: the boxed Utf8 strings plus
    /// the slot vector itself. The MC corpus's giant classes (Blocks
    /// clinit et al) carry tens of thousands of Utf8 entries per class —
    /// this is the metaspace analogue and dominated the unattributed RSS.
    pub fn deep_bytes(&self) -> usize {
        let mut b = self.slots.capacity() * std::mem::size_of::<Option<CpEntry>>();
        for slot in self.slots.iter().flatten() {
            if let CpEntry::Utf8(s) = slot {
                b += s.capacity() + std::mem::size_of::<String>();
            }
        }
        b
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.len() <= 1
    }

    /// Parses `count` pool entries (count is the classfile's `cp_count`,
    /// i.e. real entries + 1).
    pub fn parse(r: &mut Reader<'_>, count: usize) -> Result<ConstantPool> {
        let mut slots: Vec<Option<CpEntry>> = Vec::with_capacity(count);
        slots.push(None); // index 0 unused
        let mut i = 1;
        while i < count {
            let tag = r.u8()?;
            let entry = match tag {
                TAG_UTF8 => CpEntry::Utf8(r.utf8_body(i)?),
                TAG_INTEGER => CpEntry::Integer(r.u32()? as i32),
                TAG_FLOAT => CpEntry::Float(f32::from_bits(r.u32()?)),
                TAG_LONG => CpEntry::Long(r.u64()? as i64),
                TAG_DOUBLE => CpEntry::Double(f64::from_bits(r.u64()?)),
                TAG_CLASS | TAG_STRING | TAG_METHOD_TYPE | TAG_MODULE | TAG_PACKAGE => {
                    let idx = r.u16()?;
                    match tag {
                        TAG_CLASS => CpEntry::Class(idx),
                        TAG_STRING => CpEntry::String(idx),
                        TAG_METHOD_TYPE => CpEntry::MethodType(idx),
                        TAG_MODULE => CpEntry::Module(idx),
                        _ => CpEntry::Package(idx),
                    }
                }
                TAG_FIELDREF | TAG_METHODREF | TAG_IFACE_METHODREF => {
                    let class_index = r.u16()?;
                    let nat_index = r.u16()?;
                    let kind = RefKind::from_tag(tag).unwrap();
                    CpEntry::Ref { class_index, nat_index, kind }
                }
                TAG_NAME_AND_TYPE => {
                    let name_index = r.u16()?;
                    let desc_index = r.u16()?;
                    CpEntry::NameAndType { name_index, desc_index }
                }
                TAG_METHOD_HANDLE => {
                    let kind = r.u8()?;
                    if !(1..=9).contains(&kind) {
                        return Err(ClassFileError::BadConstantTag { tag: kind, index: i });
                    }
                    let ref_index = r.u16()?;
                    CpEntry::MethodHandle { kind, ref_index }
                }
                TAG_DYNAMIC | TAG_INVOKE_DYNAMIC => {
                    let bsm = r.u16()?;
                    let nat = r.u16()?;
                    if tag == TAG_DYNAMIC {
                        CpEntry::Dynamic { bsm, nat }
                    } else {
                        CpEntry::InvokeDynamic { bsm, nat }
                    }
                }
                _ => return Err(ClassFileError::BadConstantTag { tag, index: i }),
            };
            slots.push(Some(entry));
            // Long and Double occupy two pool slots (JVMS 4.4.5).
            if tag == TAG_LONG || tag == TAG_DOUBLE {
                slots.push(None);
                i += 1;
            }
            i += 1;
        }
        Ok(ConstantPool { slots })
    }

    pub fn get(&self, index: u16) -> Result<&CpEntry> {
        let idx = index as usize;
        let e = self
            .slots
            .get(idx)
            .and_then(|s| s.as_ref())
            .ok_or(ClassFileError::BadConstantIndex { index: idx, expected: "a valid constant" })?;
        Ok(e)
    }

    pub fn utf8(&self, index: u16) -> Result<&str> {
        match self.get(index)? {
            CpEntry::Utf8(s) => Ok(s),
            _ => Err(ClassFileError::BadConstantIndex { index: index as usize, expected: "CONSTANT_Utf8" }),
        }
    }

    pub fn class_name(&self, index: u16) -> Result<&str> {
        match self.get(index)? {
            CpEntry::Class(i) => self.utf8(*i),
            _ => Err(ClassFileError::BadConstantIndex { index: index as usize, expected: "CONSTANT_Class" }),
        }
    }

    pub fn string_val(&self, index: u16) -> Result<&str> {
        match self.get(index)? {
            CpEntry::String(i) => self.utf8(*i),
            _ => Err(ClassFileError::BadConstantIndex { index: index as usize, expected: "CONSTANT_String" }),
        }
    }

    pub fn integer(&self, index: u16) -> Result<i32> {
        match self.get(index)? {
            CpEntry::Integer(v) => Ok(*v),
            _ => Err(ClassFileError::BadConstantIndex { index: index as usize, expected: "CONSTANT_Integer" }),
        }
    }

    pub fn float(&self, index: u16) -> Result<f32> {
        match self.get(index)? {
            CpEntry::Float(v) => Ok(*v),
            _ => Err(ClassFileError::BadConstantIndex { index: index as usize, expected: "CONSTANT_Float" }),
        }
    }

    pub fn long(&self, index: u16) -> Result<i64> {
        match self.get(index)? {
            CpEntry::Long(v) => Ok(*v),
            _ => Err(ClassFileError::BadConstantIndex { index: index as usize, expected: "CONSTANT_Long" }),
        }
    }

    pub fn double(&self, index: u16) -> Result<f64> {
        match self.get(index)? {
            CpEntry::Double(v) => Ok(*v),
            _ => Err(ClassFileError::BadConstantIndex { index: index as usize, expected: "CONSTANT_Double" }),
        }
    }

    pub fn name_and_type(&self, index: u16) -> Result<(String, String)> {
        match self.get(index)? {
            CpEntry::NameAndType { name_index, desc_index } => {
                Ok((self.utf8(*name_index)?.to_string(), self.utf8(*desc_index)?.to_string()))
            }
            _ => Err(ClassFileError::BadConstantIndex {
                index: index as usize,
                expected: "CONSTANT_NameAndType",
            }),
        }
    }

    /// Resolves a Fieldref/Methodref/InterfaceMethodref to
    /// (class name, member name, descriptor).
    pub fn member_ref(&self, index: u16, expected: RefKind) -> Result<(String, String, String)> {
        match self.get(index)? {
            CpEntry::Ref { class_index, nat_index, kind } => {
                // JVMS: invokestatic/invokevirtual may target
                // InterfaceMethodref and vice versa — accept either member
                // ref kind when resolving method references.
                let compatible = *kind == expected
                    || (matches!(expected, RefKind::Method | RefKind::InterfaceMethod)
                        && matches!(*kind, RefKind::Method | RefKind::InterfaceMethod));
                if !compatible {
                    return Err(ClassFileError::BadConstantIndex {
                        index: index as usize,
                        expected: match expected {
                            RefKind::Field => "CONSTANT_Fieldref",
                            RefKind::Method => "CONSTANT_Methodref",
                            RefKind::InterfaceMethod => "CONSTANT_InterfaceMethodref",
                        },
                    });
                }
                let class = self.class_name(*class_index)?.to_string();
                let (name, desc) = self.name_and_type(*nat_index)?;
                Ok((class, name, desc))
            }
            _ => Err(ClassFileError::BadConstantIndex {
                index: index as usize,
                expected: "a member ref constant",
            }),
        }
    }

    pub fn invoke_dynamic(&self, index: u16) -> Result<(u16, String, String)> {
        match self.get(index)? {
            CpEntry::InvokeDynamic { bsm, nat } => {
                let (name, desc) = self.name_and_type(*nat)?;
                Ok((*bsm, name, desc))
            }
            _ => Err(ClassFileError::BadConstantIndex {
                index: index as usize,
                expected: "CONSTANT_InvokeDynamic",
            }),
        }
    }

    pub fn method_handle(&self, index: u16) -> Result<(u8, u16)> {
        match self.get(index)? {
            CpEntry::MethodHandle { kind, ref_index } => Ok((*kind, *ref_index)),
            _ => Err(ClassFileError::BadConstantIndex {
                index: index as usize,
                expected: "CONSTANT_MethodHandle",
            }),
        }
    }

    pub fn method_type(&self, index: u16) -> Result<String> {
        match self.get(index)? {
            CpEntry::MethodType(i) => Ok(self.utf8(*i)?.to_string()),
            _ => Err(ClassFileError::BadConstantIndex {
                index: index as usize,
                expected: "CONSTANT_MethodType",
            }),
        }
    }

    /// Iterates over all live entries as (index, entry) pairs.
    pub fn slots_iter(&self) -> impl Iterator<Item = (usize, &CpEntry)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|e| (i, e)))
    }

    /// Iterates over all Utf8 entries — used by the disassembler and tests.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &CpEntry)> {
        self.slots_iter()
    }

    /// Class name without validation of the tag (disassembler convenience).
    pub fn class_name_unchecked(&self, index: u16) -> String {
        match self.slots.get(index as usize).and_then(|s| s.as_ref()) {
            Some(CpEntry::Class(i)) => {
                self.slots.get(*i as usize).and_then(|s| s.as_ref()).map(|e| match e {
                    CpEntry::Utf8(s) => s.clone(),
                    _ => "?".to_string(),
                }).unwrap_or_else(|| "?".to_string())
            }
            _ => "?".to_string(),
        }
    }

    /// Member ref without error typing (disassembler convenience).
    pub fn member_ref_unchecked(&self, index: u16, _kind: RefKind) -> Option<(String, String, String)> {
        if let Some(CpEntry::Ref { class_index, nat_index, .. }) =
            self.slots.get(index as usize).and_then(|s| s.as_ref())
        {
            let class = self.class_name_unchecked(*class_index);
            if let Some(CpEntry::NameAndType { name_index, desc_index }) =
                self.slots.get(*nat_index as usize).and_then(|s| s.as_ref())
            {
                let name = self.utf8(*name_index).ok()?.to_string();
                let desc = self.utf8(*desc_index).ok()?.to_string();
                return Some((class, name, desc));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(bytes: &[u8]) -> ConstantPool {
        let mut r = Reader::new(bytes);
        // First u16 in the buffer is the entry count.
        let count = r.u16().unwrap() as usize;
        ConstantPool::parse(&mut r, count).unwrap()
    }

    #[test]
    fn parse_utf8_and_integer() {
        // cp_count=3: [0]=unused, [1]=Utf8 "Hi", [2]=Integer 7
        let bytes: Vec<u8> = [
            0x00u8, 0x03, 0x01, 0x00, 0x02, b'H', b'i', 0x03, 0, 0, 0, 7,
        ]
        .to_vec();
        let cp = build(&bytes);
        assert_eq!(cp.utf8(1).unwrap(), "Hi");
        assert_eq!(cp.integer(2).unwrap(), 7);
    }

    #[test]
    fn long_takes_two_slots() {
        // cp_count=4: [1]=Long, [2]=skipped, [3]=Utf8
        let bytes: Vec<u8> = [
            0x00u8, 0x04, 0x05, 0, 0, 0, 0, 0, 0, 0, 42, 0x01, 0x00, 0x01, b'x',
        ]
        .to_vec();
        let cp = build(&bytes);
        assert_eq!(cp.long(1).unwrap(), 42);
        assert_eq!(cp.utf8(3).unwrap(), "x");
        assert!(cp.get(2).is_err());
    }

    #[test]
    fn bad_tag_rejected() {
        let bytes: Vec<u8> = [0x00u8, 0x02, 0xFF, 0x00].to_vec();
        let mut r = Reader::new(&bytes);
        let count = r.u16().unwrap() as usize;
        let err = ConstantPool::parse(&mut r, count).unwrap_err();
        assert!(matches!(err, ClassFileError::BadConstantTag { tag: 0xFF, index: 1 }));
    }

    #[test]
    fn member_ref_roundtrip() {
        // [1] Utf8 "Foo", [2] Class->1, [3] Utf8 "bar", [4] Utf8 "()V",
        // [5] NameAndType 3,4, [6] Methodref 2,5
        let bytes: Vec<u8> = [
            0x00u8, 0x07, 0x01, 0x00, 0x03, b'F', b'o', b'o', 0x07, 0x00, 0x01, 0x01, 0x00, 0x03,
            b'b', b'a', b'r', 0x01, 0x00, 0x03, b'(', b')', b'V', 0x0C, 0x00, 0x03, 0x00, 0x04,
            0x0A, 0x00, 0x02, 0x00, 0x05,
        ]
        .to_vec();
        let cp = build(&bytes);
        let (cls, name, desc) = cp.member_ref(6, RefKind::Method).unwrap();
        assert_eq!((cls.as_str(), name.as_str(), desc.as_str()), ("Foo", "bar", "()V"));
    }
}
