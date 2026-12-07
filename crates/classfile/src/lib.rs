// GGava classfile parser — JVM class file format (up to v69), std-only.
#![allow(dead_code)]

#[derive(Debug, Clone)]
pub enum CPEntry {
    None,
    Utf8(String),
    Integer(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    Class(u16),
    String(u16),
    FieldRef { class: u16, nat: u16 },
    MethodRef { class: u16, nat: u16 },
    IfaceMethodRef { class: u16, nat: u16 },
    NameAndType { name: u16, desc: u16 },
    MethodHandle { kind: u8, idx: u16 },
    MethodType(u16),
    Dynamic { bsm: u16, nat: u16 },
    InvokeDynamic { bsm: u16, nat: u16 },
    Module(u16),
    Package(u16),
}

#[derive(Debug, Clone)]
pub struct FieldInfo {
    pub access: u16,
    pub name: String,
    pub desc: String,
}

#[derive(Debug, Clone)]
pub struct ExcHandler {
    pub start_pc: u16,
    pub end_pc: u16,
    pub handler_pc: u16,
    pub catch_type: Option<u16>, // cp index of Class, None = catch-all
}

#[derive(Debug, Clone)]
pub struct CodeAttr {
    pub max_stack: u16,
    pub max_locals: u16,
    pub bytecode: Vec<u8>,
    pub exception_table: Vec<ExcHandler>,
}

#[derive(Debug, Clone)]
pub struct MethodInfo {
    pub access: u16,
    pub name: String,
    pub desc: String,
    pub code: Option<CodeAttr>,
}

#[derive(Debug, Clone)]
pub struct BootstrapMethod {
    pub handle: u16, // cp index of MethodHandle
    pub args: Vec<u16>,
}

#[derive(Debug, Clone)]
pub struct ClassFile {
    pub major: u16,
    pub minor: u16,
    pub cp: Vec<CPEntry>,
    pub access: u16,
    pub this_class: u16,
    pub super_class: u16, // 0 = Object
    pub interfaces: Vec<u16>,
    pub fields: Vec<FieldInfo>,
    pub methods: Vec<MethodInfo>,
    pub bootstraps: Vec<BootstrapMethod>,
}

pub struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Reader { b, p: 0 }
    }
    fn u1(&mut self) -> u8 {
        let v = self.b[self.p];
        self.p += 1;
        v
    }
    fn u2(&mut self) -> u16 {
        let v = u16::from_be_bytes([self.b[self.p], self.b[self.p + 1]]);
        self.p += 2;
        v
    }
    fn u4(&mut self) -> u32 {
        let v = u32::from_be_bytes([self.b[self.p], self.b[self.p + 1], self.b[self.p + 2], self.b[self.p + 3]]);
        self.p += 4;
        v
    }
    fn bytes(&mut self, n: usize) -> &'a [u8] {
        let s = &self.b[self.p..self.p + n];
        self.p += n;
        s
    }
}

fn decode_modified_utf8(b: &[u8]) -> String {
    // JVM modified UTF-8: 0xC0 0x80 encodes NUL; 6-byte surrogates for astral chars.
    let mut out: Vec<u16> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c & 0x80 == 0 {
            out.push(c as u16);
            i += 1;
        } else if c & 0xE0 == 0xC0 {
            let v = (((c & 0x1F) as u16) << 6) | (b[i + 1] & 0x3F) as u16;
            out.push(v);
            i += 2;
        } else if c & 0xF0 == 0xE0 {
            let v = (((c & 0x0F) as u16) << 12) | (((b[i + 1] & 0x3F) as u16) << 6) | (b[i + 2] & 0x3F) as u16;
            out.push(v);
            i += 3;
        } else {
            // invalid in modified UTF-8; skip
            i += 1;
        }
    }
    String::from_utf16_lossy(&out)
}

pub fn parse(b: &[u8]) -> Result<ClassFile, String> {
    let mut r = Reader::new(b);
    if r.u4() != 0xCAFEBABE {
        return Err("bad magic".into());
    }
    let minor = r.u2();
    let major = r.u2();
    let cp_count = r.u2() as usize;
    let mut cp = vec![CPEntry::None; cp_count];
    let mut i = 1;
    while i < cp_count {
        let tag = r.u1();
        match tag {
            1 => {
                let n = r.u2() as usize;
                let raw = r.bytes(n);
                cp[i] = CPEntry::Utf8(decode_modified_utf8(raw));
            }
            3 => cp[i] = CPEntry::Integer(r.u4() as i32),
            4 => cp[i] = CPEntry::Float(f32::from_bits(r.u4())),
            5 => {
                let hi = r.u4() as u64;
                let lo = r.u4() as u64;
                cp[i] = CPEntry::Long(((hi << 32) | lo) as i64);
                i += 1; // long takes two slots
            }
            6 => {
                let hi = r.u4() as u64;
                let lo = r.u4() as u64;
                cp[i] = CPEntry::Double(f64::from_bits((hi << 32) | lo));
                i += 1;
            }
            7 => cp[i] = CPEntry::Class(r.u2()),
            8 => cp[i] = CPEntry::String(r.u2()),
            9 => cp[i] = CPEntry::FieldRef { class: r.u2(), nat: r.u2() },
            10 => cp[i] = CPEntry::MethodRef { class: r.u2(), nat: r.u2() },
            11 => cp[i] = CPEntry::IfaceMethodRef { class: r.u2(), nat: r.u2() },
            12 => cp[i] = CPEntry::NameAndType { name: r.u2(), desc: r.u2() },
            15 => cp[i] = CPEntry::MethodHandle { kind: r.u1(), idx: r.u2() },
            16 => cp[i] = CPEntry::MethodType(r.u2()),
            17 => cp[i] = CPEntry::Dynamic { bsm: r.u2(), nat: r.u2() },
            18 => cp[i] = CPEntry::InvokeDynamic { bsm: r.u2(), nat: r.u2() },
            19 => cp[i] = CPEntry::Module(r.u2()),
            20 => cp[i] = CPEntry::Package(r.u2()),
            t => return Err(format!("bad cp tag {} at {}", t, i)),
        }
        i += 1;
    }
    let access = r.u2();
    let this_class = r.u2();
    let super_class = r.u2();
    let n_if = r.u2() as usize;
    let mut interfaces = Vec::with_capacity(n_if);
    for _ in 0..n_if {
        interfaces.push(r.u2());
    }
    let n_fields = r.u2() as usize;
    let mut fields = Vec::with_capacity(n_fields);
    for _ in 0..n_fields {
        let facc = r.u2();
        let fname = cp_utf8(&cp, r.u2()).to_string();
        let fdesc = cp_utf8(&cp, r.u2()).to_string();
        let n_attrs = r.u2() as usize;
        for _ in 0..n_attrs {
            let _an = r.u2();
            let alen = r.u4() as usize;
            r.bytes(alen);
        }
        fields.push(FieldInfo { access: facc, name: fname, desc: fdesc });
    }
    let n_methods = r.u2() as usize;
    let mut methods = Vec::with_capacity(n_methods);
    for _ in 0..n_methods {
        let macc = r.u2();
        let mname = cp_utf8(&cp, r.u2()).to_string();
        let mdesc = cp_utf8(&cp, r.u2()).to_string();
        let n_attrs = r.u2() as usize;
        let mut code = None;
        for _ in 0..n_attrs {
            let an = r.u2();
            let alen = r.u4() as usize;
            let start = r.p;
            if cp_utf8(&cp, an) == "Code" {
                let ms = r.u2();
                let ml = r.u2();
                let blen = r.u4() as usize;
                let bytecode = r.bytes(blen).to_vec();
                let n_ex = r.u2() as usize;
                let mut exs = Vec::with_capacity(n_ex);
                for _ in 0..n_ex {
                    let sp = r.u2();
                    let ep = r.u2();
                    let hp = r.u2();
                    let ct = r.u2();
                    exs.push(ExcHandler {
                        start_pc: sp,
                        end_pc: ep,
                        handler_pc: hp,
                        catch_type: if ct == 0 { None } else { Some(ct) },
                    });
                }
                // skip remaining code attributes
                let n_ca = r.u2() as usize;
                for _ in 0..n_ca {
                    r.u2();
                    let l = r.u4() as usize;
                    r.bytes(l);
                }
                code = Some(CodeAttr { max_stack: ms, max_locals: ml, bytecode, exception_table: exs });
            } else {
                r.bytes(alen);
            }
            debug_assert_eq!(r.p, start + alen);
        }
        methods.push(MethodInfo { access: macc, name: mname, desc: mdesc, code });
    }
    let n_attrs = r.u2() as usize;
    let mut bootstraps = Vec::new();
    for _ in 0..n_attrs {
        let an = r.u2();
        let alen = r.u4() as usize;
        let start = r.p;
        if cp_utf8(&cp, an) == "BootstrapMethods" {
            let n = r.u2() as usize;
            for _ in 0..n {
                let handle = r.u2();
                let na = r.u2() as usize;
                let mut args = Vec::with_capacity(na);
                for _ in 0..na {
                    args.push(r.u2());
                }
                bootstraps.push(BootstrapMethod { handle, args });
            }
        }
        r.p = start + alen;
    }
    Ok(ClassFile { major, minor, cp, access, this_class, super_class, interfaces, fields, methods, bootstraps })
}

pub fn cp_utf8(cp: &[CPEntry], idx: u16) -> &str {
    match &cp[idx as usize] {
        CPEntry::Utf8(s) => s,
        _ => "",
    }
}

pub fn cp_class_name(cp: &[CPEntry], idx: u16) -> &str {
    match &cp[idx as usize] {
        CPEntry::Class(name_idx) => cp_utf8(cp, *name_idx),
        _ => "",
    }
}
