//! Classfile structure and top-level parser (JVMS chapter 4).

use crate::const_pool::ConstantPool;
use crate::error::{ClassFileError, Result};
use crate::reader::Reader;

pub const MAGIC: u32 = 0xCAFEBABE;
/// Java 25 = major version 69 (javac 25 output). We refuse newer classfiles.
pub const MAX_MAJOR: u16 = 69;
/// Java 8 = major 52; older classfiles are not a target.
/// Java 1.1-era bytecode (major 46, e.g. JOML) is accepted too.
pub const MIN_MAJOR: u16 = 45;

/// Access flag constants (JVMS tables 4.1, 4.5, 4.6).
pub mod acc {
    pub const PUBLIC: u16 = 0x0001;
    pub const PRIVATE: u16 = 0x0002;
    pub const PROTECTED: u16 = 0x0004;
    pub const STATIC: u16 = 0x0008;
    pub const FINAL: u16 = 0x0010;
    pub const SUPER: u16 = 0x0020;
    pub const SYNCHRONIZED: u16 = 0x0020; // method sense
    pub const VOLATILE: u16 = 0x0040;
    pub const BRIDGE: u16 = 0x0040; // method sense
    pub const TRANSIENT: u16 = 0x0080;
    pub const VARARGS: u16 = 0x0080; // method sense
    pub const NATIVE: u16 = 0x0100;
    pub const INTERFACE: u16 = 0x0200;
    pub const ABSTRACT: u16 = 0x0400;
    pub const STRICT: u16 = 0x0800;
    pub const SYNTHETIC: u16 = 0x1000;
    pub const ANNOTATION: u16 = 0x2000;
    pub const ENUM: u16 = 0x4000;
}

/// A parsed Code attribute.
#[derive(Debug, Clone)]
pub struct Code {
    pub max_stack: u16,
    pub max_locals: u16,
    pub bytecode: Vec<u8>,
    pub exception_table: Vec<ExceptionHandler>,
    /// (start_pc, line) pairs from LineNumberTable, in classfile order.
    pub line_numbers: Vec<(u16, u16)>,
}

/// One row of a method's exception table.
#[derive(Debug, Clone)]
pub struct ExceptionHandler {
    pub start_pc: u16,
    pub end_pc: u16,
    pub handler_pc: u16,
    /// `None` means catch-all (finally block).
    pub catch_type: Option<u16>,
}

#[derive(Debug, Clone)]
pub struct Field {
    pub access: u16,
    pub name: String,
    pub desc: String,
    /// ConstantValue attribute for static finals.
    pub constant_value: Option<ConstValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConstValue {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
}

#[derive(Debug, Clone)]
pub struct Method {
    pub access: u16,
    pub name: String,
    pub desc: String,
    pub code: Option<Code>,
    /// Exceptions attribute: list of thrown class names (informational).
    pub throws: Vec<String>,
    /// Method-level RuntimeVisibleAnnotations body (verbatim; feeds the
    /// reflection Method mirrors the same way raw_annotations feeds the
    /// class-level parser).
    pub raw_annotations: Vec<u8>,
}

/// A bootstrap method from the BootstrapMethods class attribute —
/// required for `invokedynamic` (string concat, lambdas).
#[derive(Debug, Clone)]
pub struct BootstrapMethod {
    /// MethodHandle constant index pointing at the bootstrap function.
    pub method_handle: u16,
    /// Static arguments (raw constant pool indices).
    pub arguments: Vec<u16>,
}

#[derive(Debug, Clone)]
pub struct ClassFile {
    pub minor: u16,
    pub major: u16,
    pub cp: ConstantPool,
    pub access: u16,
    pub this_class: String,
    pub super_class: Option<String>,
    pub interfaces: Vec<String>,
    pub fields: Vec<Field>,
    pub methods: Vec<Method>,
    pub bootstrap_methods: Vec<BootstrapMethod>,
    /// SourceFile attribute, for stack-trace rendering.
    pub source_file: Option<String>,
    /// Class-level RuntimeVisibleAnnotations body (verbatim; the
    /// ConstantPool-backed annotation parser reads these raw bytes).
    pub raw_annotations: Vec<u8>,
}

/// Parses a full classfile from bytes.
pub fn parse(bytes: &[u8]) -> Result<ClassFile> {
    let mut r = Reader::new(bytes);
    let magic = r.u32()?;
    if magic != MAGIC {
        return Err(ClassFileError::BadMagic(magic));
    }
    let minor = r.u16()?;
    let major = r.u16()?;
    if !(MIN_MAJOR..=MAX_MAJOR).contains(&major) {
        return Err(ClassFileError::UnsupportedVersion { major, minor });
    }
    let cp_count = r.u16()? as usize;
    let cp = ConstantPool::parse(&mut r, cp_count)?;

    let access = r.u16()?;
    let this_idx = r.u16()?;
    let super_idx = r.u16()?;
    let this_class = cp.class_name(this_idx)?.to_string();
    let super_class = if super_idx == 0 {
        // java/lang/Object itself has no superclass.
        None
    } else {
        Some(cp.class_name(super_idx)?.to_string())
    };

    let iface_count = r.u16()? as usize;
    let mut interfaces = Vec::with_capacity(iface_count);
    for _ in 0..iface_count {
        let i = r.u16()?;
        interfaces.push(cp.class_name(i)?.to_string());
    }

    let field_count = r.u16()? as usize;
    let mut fields = Vec::with_capacity(field_count);
    for _ in 0..field_count {
        fields.push(parse_field(&mut r, &cp)?);
    }

    let method_count = r.u16()? as usize;
    let mut methods = Vec::with_capacity(method_count);
    for _ in 0..method_count {
        methods.push(parse_method(&mut r, &cp)?);
    }

    let attr_count = r.u16()? as usize;
    let mut bootstrap_methods = Vec::new();
    let mut source_file = None;
    let mut raw_annotations: Vec<u8> = Vec::new();
    for _ in 0..attr_count {
        let (name, body) = read_attribute(&mut r, &cp)?;
        match name.as_str() {
            "BootstrapMethods" => {
                let mut br = Reader::new(&body);
                let n = br.u16()? as usize;
                for _ in 0..n {
                    let mh = br.u16()?;
                    let argc = br.u16()? as usize;
                    let mut args = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        args.push(br.u16()?);
                    }
                    bootstrap_methods.push(BootstrapMethod { method_handle: mh, arguments: args });
                }
            }
            "SourceFile" => {
                let mut br = Reader::new(&body);
                let idx = br.u16()?;
                source_file = Some(cp.utf8(idx)?.to_string());
            }
            "RuntimeVisibleAnnotations" => {
                raw_annotations = body;
            }
            _ => {} // skipped: verification data, records, etc.
        }
    }

    Ok(ClassFile {
        minor,
        major,
        cp,
        access,
        this_class,
        super_class,
        interfaces,
        fields,
        methods,
        bootstrap_methods,
        source_file,
        raw_annotations,
    })
}

/// Reads one attribute: (name, raw body bytes). Body is parsed by callers
/// that understand it; unknown attributes are skipped intact.
fn read_attribute(r: &mut Reader<'_>, cp: &ConstantPool) -> Result<(String, Vec<u8>)> {
    let name_idx = r.u16()?;
    let name = cp.utf8(name_idx)?.to_string();
    let len = r.u32()? as usize;
    let body = r.body(len)?;
    Ok((name, body))
}

fn parse_field(r: &mut Reader<'_>, cp: &ConstantPool) -> Result<Field> {
    let access = r.u16()?;
    let name_idx = r.u16()?;
    let desc_idx = r.u16()?;
    let name = cp.utf8(name_idx)?.to_string();
    let desc = cp.utf8(desc_idx)?.to_string();
    let attr_count = r.u16()? as usize;
    let mut constant_value = None;
    for _ in 0..attr_count {
        let (aname, body) = read_attribute(r, cp)?;
        if aname == "ConstantValue" {
            let mut br = Reader::new(&body);
            let idx = br.u16()?;
            constant_value = Some(match cp.slots_get(idx)? {
                crate::const_pool::CpEntry::Integer(v) => ConstValue::Int(*v),
                crate::const_pool::CpEntry::Long(v) => ConstValue::Long(*v),
                crate::const_pool::CpEntry::Float(v) => ConstValue::Float(*v),
                crate::const_pool::CpEntry::Double(v) => ConstValue::Double(*v),
                crate::const_pool::CpEntry::String(i) => ConstValue::String(cp.utf8(*i)?.to_string()),
                _ => {
                    return Err(ClassFileError::Malformed(format!(
                        "ConstantValue index {idx} is not a loadable constant"
                    )))
                }
            });
        }
    }
    Ok(Field { access, name, desc, constant_value })
}

fn parse_method(r: &mut Reader<'_>, cp: &ConstantPool) -> Result<Method> {
    let access = r.u16()?;
    let name_idx = r.u16()?;
    let desc_idx = r.u16()?;
    let name = cp.utf8(name_idx)?.to_string();
    let desc = cp.utf8(desc_idx)?.to_string();
    let attr_count = r.u16()? as usize;
    let mut code = None;
    let mut throws = Vec::new();
    let mut raw_annotations = Vec::new();
    for _ in 0..attr_count {
        let (aname, body) = read_attribute(r, cp)?;
        match aname.as_str() {
            "Code" => code = Some(parse_code(&body, cp)?),
            "Exceptions" => {
                let mut br = Reader::new(&body);
                let n = br.u16()? as usize;
                for _ in 0..n {
                    let idx = br.u16()?;
                    throws.push(cp.class_name(idx)?.to_string());
                }
            }
            "RuntimeVisibleAnnotations" => raw_annotations = body,
            _ => {}
        }
    }
    Ok(Method { access, name, desc, code, throws, raw_annotations })
}

fn parse_code(body: &[u8], cp: &ConstantPool) -> Result<Code> {
    let mut br = Reader::new(body);
    let max_stack = br.u16()?;
    let max_locals = br.u16()?;
    // JVMS 4.7.3: code_length is u4.
    let code_len = br.u32()? as usize;
    let bytecode = br.body(code_len)?;
    let ex_count = br.u16()? as usize;
    let mut exception_table = Vec::with_capacity(ex_count);
    for _ in 0..ex_count {
        let start_pc = br.u16()?;
        let end_pc = br.u16()?;
        let handler_pc = br.u16()?;
        let catch_idx = br.u16()?;
        let catch_type = if catch_idx == 0 { None } else { Some(catch_idx) };
        exception_table.push(ExceptionHandler { start_pc, end_pc, handler_pc, catch_type });
    }
    let attr_count = br.u16()? as usize;
    let mut line_numbers = Vec::new();
    for _ in 0..attr_count {
        let (aname, abody) = read_attribute(&mut br, cp)?;
        if aname == "LineNumberTable" {
            let mut lr = Reader::new(&abody);
            let n = lr.u16()? as usize;
            for _ in 0..n {
                let start_pc = lr.u16()?;
                let line = lr.u16()?;
                line_numbers.push((start_pc, line));
            }
        }
        // StackMapTable and others intentionally skipped: GGava trusts
        // javac-produced bytecode and performs its own structural checks.
    }
    Ok(Code { max_stack, max_locals, bytecode, exception_table, line_numbers })
}

impl ConstantPool {
    fn slots_get(&self, index: u16) -> Result<&crate::const_pool::CpEntry> {
        self.slots
            .get(index as usize)
            .and_then(|s| s.as_ref())
            .ok_or(ClassFileError::BadConstantIndex { index: index as usize, expected: "loadable constant" })
    }
}

impl ClassFile {
    /// Finds a method by name+descriptor. `<init>`/`<clinit>` included.
    pub fn find_method(&self, name: &str, desc: &str) -> Option<usize> {
        self.methods.iter().position(|m| m.name == name && m.desc == desc)
    }

    /// Finds a field by name+descriptor.
    pub fn find_field(&self, name: &str, desc: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.name == name && f.desc == desc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a minimal but complete classfile for `pkg/Foo` with one
    /// static method `add(II)I` that does `iload_0; iload_1; iadd; ireturn`,
    /// plus a static final int field. Exercises nearly every parser path.
    fn build_foo_class() -> Vec<u8> {
        let mut b = Vec::new();
        // magic, minor, major
        b.extend_from_slice(&MAGIC.to_be_bytes());
        b.extend_from_slice(&0u16.to_be_bytes());
        b.extend_from_slice(&65u16.to_be_bytes());
        // constant pool (count includes slot 0)
        //  1: Utf8 "pkg/Foo"
        //  2: Class -> 1
        //  3: Utf8 "java/lang/Object"
        //  4: Class -> 3
        //  5: Utf8 "add"
        //  6: Utf8 "(II)I"
        //  7: Utf8 "Code"
        //  8: Utf8 "VALUE"
        //  9: Utf8 "I"
        // 10: Utf8 "ConstantValue"
        // 11: Integer 1234
        // 12: Utf8 "LineNumberTable"
        let nul: &[u8] = b"";
        let mut cp: Vec<u8> = Vec::new();
        let put_u8 = |cp: &mut Vec<u8>, v: u8| cp.push(v);
        let put_u16 = |cp: &mut Vec<u8>, v: u16| cp.extend_from_slice(&v.to_be_bytes());
        let put_u32 = |cp: &mut Vec<u8>, v: u32| cp.extend_from_slice(&v.to_be_bytes());
        let put_utf8 = |cp: &mut Vec<u8>, s: &str| {
            put_u8(cp, 1);
            put_u16(cp, s.len() as u16);
            cp.extend_from_slice(s.as_bytes());
        };
        put_utf8(&mut cp, "pkg/Foo"); // 1
        put_u8(&mut cp, 7); put_u16(&mut cp, 1); // 2
        put_utf8(&mut cp, "java/lang/Object"); // 3
        put_u8(&mut cp, 7); put_u16(&mut cp, 3); // 4
        put_utf8(&mut cp, "add"); // 5
        put_utf8(&mut cp, "(II)I"); // 6
        put_utf8(&mut cp, "Code"); // 7
        put_utf8(&mut cp, "VALUE"); // 8
        put_utf8(&mut cp, "I"); // 9
        put_utf8(&mut cp, "ConstantValue"); // 10
        put_u8(&mut cp, 3); put_u32(&mut cp, 1234); // 11 Integer
        put_utf8(&mut cp, "LineNumberTable"); // 12
        let _ = nul;
        b.extend_from_slice(&13u16.to_be_bytes()); // cp_count = 13
        b.extend_from_slice(&cp);

        b.extend_from_slice(&acc::PUBLIC.to_be_bytes()); // class access
        b.extend_from_slice(&2u16.to_be_bytes()); // this_class
        b.extend_from_slice(&4u16.to_be_bytes()); // super_class
        b.extend_from_slice(&0u16.to_be_bytes()); // interfaces count

        // fields: 1 static final int VALUE = 1234
        b.extend_from_slice(&1u16.to_be_bytes());
        b.extend_from_slice(&(acc::PUBLIC | acc::STATIC | acc::FINAL).to_be_bytes());
        b.extend_from_slice(&8u16.to_be_bytes()); // name VALUE
        b.extend_from_slice(&9u16.to_be_bytes()); // desc I
        b.extend_from_slice(&1u16.to_be_bytes()); // 1 attribute
        b.extend_from_slice(&10u16.to_be_bytes()); // ConstantValue
        b.extend_from_slice(&2u32.to_be_bytes()); // length
        b.extend_from_slice(&11u16.to_be_bytes()); // -> Integer 1234

        // methods: 1 static int add(int,int)
        b.extend_from_slice(&1u16.to_be_bytes());
        b.extend_from_slice(&(acc::PUBLIC | acc::STATIC).to_be_bytes());
        b.extend_from_slice(&5u16.to_be_bytes()); // name add
        b.extend_from_slice(&6u16.to_be_bytes()); // desc (II)I
        b.extend_from_slice(&1u16.to_be_bytes()); // 1 method attribute: Code
        // Code attribute body = max_stack(2)+max_locals(2)+code_len(u4)+code(4)
        //                    + ex_count(2) + attr_count(2)
        //                    + LNT[name(2)+len(4)+count(2)+entry(4)]
        let code_bytes: [u8; 4] = [0x1A, 0x1B, 0x60, 0xAC]; // iload_0 iload_1 iadd ireturn
        let code_attr_len = 28u32;
        b.extend_from_slice(&7u16.to_be_bytes()); // "Code"
        b.extend_from_slice(&code_attr_len.to_be_bytes());
        b.extend_from_slice(&2u16.to_be_bytes()); // max_stack
        b.extend_from_slice(&2u16.to_be_bytes()); // max_locals
        b.extend_from_slice(&(code_bytes.len() as u32).to_be_bytes()); // u4 code_length
        b.extend_from_slice(&code_bytes);
        b.extend_from_slice(&0u16.to_be_bytes()); // exception table count
        b.extend_from_slice(&1u16.to_be_bytes()); // 1 code attribute: LNT
        b.extend_from_slice(&12u16.to_be_bytes()); // "LineNumberTable"
        b.extend_from_slice(&6u32.to_be_bytes()); // length: 2 + 2*2
        b.extend_from_slice(&1u16.to_be_bytes()); // 1 entry
        b.extend_from_slice(&0u16.to_be_bytes()); // start_pc 0
        b.extend_from_slice(&3u16.to_be_bytes()); // line 3
        // class attributes: none
        b.extend_from_slice(&0u16.to_be_bytes());
        b
    }

    #[test]
    fn parse_foo_class() {
        let bytes = build_foo_class();
        let cf = parse(&bytes).unwrap();
        assert_eq!(cf.this_class, "pkg/Foo");
        assert_eq!(cf.super_class.as_deref(), Some("java/lang/Object"));
        assert!(cf.interfaces.is_empty());
        assert_eq!(cf.fields.len(), 1);
        assert_eq!(cf.fields[0].name, "VALUE");
        assert_eq!(cf.fields[0].constant_value, Some(ConstValue::Int(1234)));
        assert_eq!(cf.methods.len(), 1);
        let m = &cf.methods[0];
        assert_eq!((m.name.as_str(), m.desc.as_str()), ("add", "(II)I"));
        let code = m.code.as_ref().unwrap();
        assert_eq!(code.bytecode, vec![0x1A, 0x1B, 0x60, 0xAC]);
        assert_eq!(code.max_stack, 2);
        assert_eq!(code.max_locals, 2);
        assert_eq!(code.line_numbers, vec![(0, 3)]);
        assert_eq!(cf.find_method("add", "(II)I"), Some(0));
        assert_eq!(cf.find_field("VALUE", "I"), Some(0));
    }

    #[test]
    fn rejects_bad_magic() {
        let mut b = vec![0xDE, 0xAD, 0xBE, 0xEF];
        b.extend_from_slice(&[0, 0, 0, 65]);
        let e = parse(&b).unwrap_err();
        assert!(matches!(e, ClassFileError::BadMagic(0xDEADBEEF)));
    }

    #[test]
    fn rejects_future_version() {
        let mut b = MAGIC.to_be_bytes().to_vec();
        b.extend_from_slice(&0u16.to_be_bytes());
        b.extend_from_slice(&70u16.to_be_bytes());
        let e = parse(&b).unwrap_err();
        assert!(matches!(e, ClassFileError::UnsupportedVersion { major: 70, .. }));
    }

    #[test]
    fn rejects_truncated() {
        let b = vec![0xCA, 0xFE];
        assert!(parse(&b).is_err());
    }
}
