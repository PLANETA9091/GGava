//! javap-style disassembly: text rendering of a parsed [`ClassFile`].
//! Powers the `ggava-javap` tool; mirrors `javap -c -p` output closely
//! enough for diffing against OpenJDK's javap in tests.

use crate::class::{acc, ClassFile, Code, ConstValue, Field, Method};
use crate::const_pool::{CpEntry, RefKind};
use crate::error::Result;
use std::fmt::Write as _;

/// Opcode mnemonics indexed by opcode value (0..=201).
pub fn mnemonic(op: u8) -> &'static str {
    const TABLE: [&str; 202] = [
        "nop", "aconst_null", "iconst_m1", "iconst_0", "iconst_1", "iconst_2", "iconst_3",
        "iconst_4", "iconst_5", "lconst_0", "lconst_1", "fconst_0", "fconst_1", "fconst_2",
        "dconst_0", "dconst_1", "bipush", "sipush", "ldc", "ldc_w", "ldc2_w", "iload", "lload",
        "fload", "dload", "aload", "iload_0", "iload_1", "iload_2", "iload_3", "lload_0",
        "lload_1", "lload_2", "lload_3", "fload_0", "fload_1", "fload_2", "fload_3", "dload_0",
        "dload_1", "dload_2", "dload_3", "aload_0", "aload_1", "aload_2", "aload_3", "iaload",
        "laload", "faload", "daload", "aaload", "baload", "caload", "saload", "istore", "lstore",
        "fstore", "dstore", "astore", "istore_0", "istore_1", "istore_2", "istore_3", "lstore_0",
        "lstore_1", "lstore_2", "lstore_3", "fstore_0", "fstore_1", "fstore_2", "fstore_3",
        "dstore_0", "dstore_1", "dstore_2", "dstore_3", "astore_0", "astore_1", "astore_2",
        "astore_3", "iastore", "lastore", "fastore", "dastore", "aastore", "bastore", "castore",
        "sastore", "pop", "pop2", "dup", "dup_x1", "dup_x2", "dup2", "dup2_x1", "dup2_x2",
        "swap", "iadd", "ladd", "fadd", "dadd", "isub", "lsub", "fsub", "dsub", "imul", "lmul",
        "fmul", "dmul", "idiv", "ldiv", "fdiv", "ddiv", "irem", "lrem", "frem", "drem", "ineg",
        "lneg", "fneg", "dneg", "ishl", "lshl", "ishr", "lshr", "iushr", "lushr", "iand", "land",
        "ior", "lor", "ixor", "lxor", "iinc", "i2l", "i2f", "i2d", "l2i", "l2f", "l2d", "f2i",
        "f2l", "f2d", "d2i", "d2l", "d2f", "i2b", "i2c", "i2s", "lcmp", "fcmpl", "fcmpg",
        "dcmpl", "dcmpg", "ifeq", "ifne", "iflt", "ifge", "ifgt", "ifle", "if_icmpeq",
        "if_icmpne", "if_icmplt", "if_icmpge", "if_icmpgt", "if_icmple", "if_acmpeq",
        "if_acmpne", "goto", "jsr", "ret", "tableswitch", "lookupswitch", "ireturn", "lreturn",
        "freturn", "dreturn", "areturn", "return", "getstatic", "putstatic", "getfield",
        "putfield", "invokevirtual", "invokespecial", "invokestatic", "invokeinterface",
        "invokedynamic", "new", "newarray", "anewarray", "arraylength", "athrow", "checkcast",
        "instanceof", "monitorenter", "monitorexit", "wide", "multianewarray", "ifnull",
        "ifnonnull", "goto_w", "jsr_w",
    ];
    TABLE.get(op as usize).copied().unwrap_or("<invalid>")
}

pub fn field_type(desc: &str) -> String {
    // "Ljava/lang/String;" -> "java.lang.String", "I" -> "int", "[I" -> "int[]"
    let (base, dims) = split_array(desc);
    let name: String = match base {
        "B" => "byte".to_string(),
        "C" => "char".to_string(),
        "D" => "double".to_string(),
        "F" => "float".to_string(),
        "I" => "int".to_string(),
        "J" => "long".to_string(),
        "S" => "short".to_string(),
        "Z" => "boolean".to_string(),
        "V" => "void".to_string(),
        _ => base.trim_start_matches('L').trim_end_matches(';').replace('/', "."),
    };
    let mut s = name.to_string();
    for _ in 0..dims {
        s.push_str("[]");
    }
    s
}

fn split_array(desc: &str) -> (&str, usize) {
    let dims = desc.len() - desc.trim_start_matches('[').len();
    (desc.trim_start_matches('['), dims)
}

fn flags_string(access: u16, is_method: bool) -> String {
    let mut out = Vec::new();
    if access & acc::PUBLIC != 0 { out.push("public"); }
    if access & acc::PRIVATE != 0 { out.push("private"); }
    if access & acc::PROTECTED != 0 { out.push("protected"); }
    if access & acc::STATIC != 0 { out.push("static"); }
    if access & acc::FINAL != 0 { out.push("final"); }
    if access & acc::SYNCHRONIZED != 0 { out.push("synchronized"); }
    if access & acc::VOLATILE != 0 && !is_method { out.push("volatile"); }
    if access & acc::TRANSIENT != 0 && !is_method { out.push("transient"); }
    if access & acc::ABSTRACT != 0 { out.push("abstract"); }
    if access & acc::NATIVE != 0 { out.push("native"); }
    if access & acc::ENUM != 0 { out.push("enum"); }
    out.join(" ")
}

/// Renders a whole class like `javap -c -p`.
pub fn format_class(cf: &ClassFile) -> String {
    let mut out = String::new();
    let class_dot = cf.this_class.replace('/', ".");
    let _ = writeln!(out, "Compiled from \"{}\"", cf.source_file.as_deref().unwrap_or("(unknown)"));
    let kind = if cf.access & acc::INTERFACE != 0 {
        if cf.access & acc::ANNOTATION != 0 { "@interface" } else { "interface" }
    } else if cf.access & acc::ENUM != 0 {
        "enum"
    } else if cf.access & acc::ABSTRACT != 0 {
        "abstract class"
    } else {
        "class"
    };
    let mods = flags_string(cf.access & !(acc::INTERFACE | acc::ABSTRACT | acc::ANNOTATION | acc::ENUM), false);
    let _ = write!(out, "{} {} {}", mods, kind, class_dot);
    if let Some(sup) = &cf.super_class {
        if sup != "java/lang/Object" {
            let _ = write!(out, "\n  extends {}", sup.replace('/', "."));
        }
    }
    if !cf.interfaces.is_empty() {
        let ifaces: Vec<String> = cf.interfaces.iter().map(|i| i.replace('/', ".")).collect();
        let _ = write!(out, "\n  implements {}", ifaces.join(", "));
    }
    out.push_str(" {\n");

    for f in &cf.fields {
        let _ = writeln!(out, "  {}", format_field(f));
    }
    if !cf.fields.is_empty() {
        out.push('\n');
    }
    for m in &cf.methods {
        let _ = writeln!(out, "  {};", format_method_sig(m));
        if let Some(code) = &m.code {
            let _ = writeln!(out, "{}", format_code(code, &cf.cp, "    "));
        }
    }
    out.push_str("}\n");
    out
}

pub fn format_field(f: &Field) -> String {
    let mut s = String::new();
    let _ = write!(s, "{} {} {}", flags_string(f.access, false), field_type(&f.desc), f.name);
    if let Some(cv) = &f.constant_value {
        let v = match cv {
            ConstValue::Int(i) => i.to_string(),
            ConstValue::Long(l) => format!("{l}L"),
            ConstValue::Float(v) => format!("{v}f"),
            ConstValue::Double(d) => format!("{d}"),
            ConstValue::String(s2) => format!("\"{}\"", s2.replace('\\', "\\\\").replace('"', "\\\"")),
        };
        let _ = write!(s, " = {v}");
    }
    s
}

/// Signature without the Code body (declaration line).
pub fn format_method_sig(m: &Method) -> String {
    let mut s = String::new();
    let _ = write!(s, "{}", flags_string(m.access, true));
    let (ret, params, name) = split_desc(&m.desc);
    let is_ctor = m.name == "<init>";
    let is_clinit = m.name == "<clinit>";
    if is_clinit {
        s.push_str(" static {}");
        return s;
    }
    let _ = if is_ctor {
        write!(s, " {}(", m.name)
    } else {
        write!(s, " {} {}(", field_type(ret), m.name)
    };
    let pl: Vec<String> = params.iter().map(|p| field_type(p)).collect();
    let _ = write!(s, "{})", pl.join(", "));
    if !m.throws.is_empty() {
        let t: Vec<String> = m.throws.iter().map(|c| c.replace('/', ".")).collect();
        let _ = write!(s, " throws {}", t.join(", "));
    }
    s
}

/// Splits a method descriptor into (return type, param types, void-return flag).
fn split_desc(desc: &str) -> (&str, Vec<&str>, ()) {
    let mut params = Vec::new();
    let bytes = desc.as_bytes();
    let mut i = 1; // skip '('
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
        params.push(&desc[start..i]);
    }
    (&desc[i + 1..], params, ())
}

/// Disassembles a Code attribute. `indent` prefixes each instruction line.
pub fn format_code(code: &Code, cp: &crate::const_pool::ConstantPool, indent: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{indent}Code:");
    let b = &code.bytecode;
    let mut pc = 0;
    while pc < b.len() {
        let op = b[pc];
        let line_start = pc;
        pc += 1;
        let wide = false;
        let text = decode_operand(op, b, &mut pc, cp, wide, indent).unwrap_or_default();
        let _ = write!(out, "{indent}  {line_start:>4}: {text}");
        // Line number comment
        if let Some(line) = line_for(code, line_start as u16) {
            let _ = write!(out, " // line {line}");
        }
        out.push('\n');
    }
    if !code.exception_table.is_empty() {
        let _ = writeln!(out, "{indent}  Exception table:");
        for e in &code.exception_table {
            let ctype = match e.catch_type {
                Some(idx) => match cp.class_name(idx) {
                    Ok(n) => format!("class {}", n.replace('/', ".")),
                    Err(_) => "?".to_string(),
                },
                None => "any".to_string(),
            };
            let _ = writeln!(
                out,
                "{indent}     {:>4}  to {:>4}  {:>4}  {ctype}",
                e.start_pc, e.end_pc, e.handler_pc
            );
        }
    }
    out
}

fn line_for(code: &Code, pc: u16) -> Option<u16> {
    let mut best = None;
    for (start, line) in &code.line_numbers {
        if *start <= pc {
            best = Some(*line);
        }
    }
    best
}

/// Formats one instruction with its operands. Returns the display text.
fn decode_operand(op: u8, b: &[u8], pc: &mut usize, cp: &crate::const_pool::ConstantPool, wide: bool, indent: &str) -> Option<String> {
    let base = mnemonic(op);
    let rd_u8 = |pc: &mut usize| -> u8 { let v = b[*pc]; *pc += 1; v };
    let rd_u16 = |pc: &mut usize| -> u16 {
        let v = u16::from_be_bytes([b[*pc], b[*pc + 1]]);
        *pc += 2;
        v
    };
    let rd_i8 = |pc: &mut usize| -> i8 { rd_u8(pc) as i8 };
    let rd_i16 = |pc: &mut usize| -> i16 { rd_u16(pc) as i16 };
    let rd_i32 = |pc: &mut usize| -> i32 {
        let v = i32::from_be_bytes([b[*pc], b[*pc + 1], b[*pc + 2], b[*pc + 3]]);
        *pc += 4;
        v
    };

    match op {
        // No operand
        0x00..=0x14 | 0x2A..=0x53 | 0x57..=0x98 | 0x9A..=0xB1 => Some(base.to_string()),
        0x10 => Some(format!("{base} {}", rd_i8(pc))),                          // bipush
        0x11 => Some(format!("{base} {}", rd_i16(pc))),                         // sipush
        0x12 => {
            let idx = rd_u8(pc) as usize;
            Some(format!("{base} {} {}", idx, cp_short(idx, cp)))
        }
        0x13 | 0x14 => {
            let idx = rd_u16(pc) as usize;
            Some(format!("{base} {} {}", idx, cp_short(idx, cp)))
        }
        0x15..=0x19 | 0x36..=0x39 | 0x4E..=0x52 => {                            // xload/xstore idx
            let idx = rd_u8(pc);
            Some(format!("{base} {idx}"))
        }
        0x84 => {                                                               // iinc
            if wide {
                let idx = rd_u16(pc);
                let c = rd_i16(pc);
                Some(format!("iinc {idx} {c}"))
            } else {
                let idx = rd_u8(pc);
                let c = rd_i8(pc);
                Some(format!("iinc {idx} {c}"))
            }
        }
        0x99..=0xA8 => {                                                        // if*/goto
            let off = rd_i16(pc) as isize;
            let target = (*pc as isize - 2 + off) as usize;
            Some(format!("{base} {target}"))
        }
        0xC4 => {                                                               // wide
            let wop = rd_u8(pc);
            match wop {
                0x84 => {
                    let idx = rd_u16(pc);
                    let c = rd_i16(pc);
                    Some(format!("iinc {idx} {c}"))
                }
                0x15..=0x19 | 0x36..=0x39 | 0x4E..=0x52 => {
                    let idx = rd_u16(pc);
                    Some(format!("{} {idx}", mnemonic(wop)))
                }
                _ => Some(mnemonic(wop).to_string()),
            }
        }
        0xC5 => {                                                               // multianewarray
            let idx = rd_u16(pc) as usize;
            let dims = rd_u8(pc);
            Some(format!("multianewarray {} {}", cp_short(idx, cp), dims))
        }
        0xC6 | 0xC7 => {                                                        // ifnull/ifnonnull
            let off = rd_i16(pc) as isize;
            let target = (*pc as isize - 2 + off) as usize;
            Some(format!("{base} {target}"))
        }
        0xC8 => {                                                               // goto_w
            let off = rd_i32(pc) as isize;
            let target = (*pc as isize - 4 + off) as usize;
            Some(format!("goto_w {target}"))
        }
        0xC9 => {
            let off = rd_i32(pc) as isize;
            let target = (*pc as isize - 4 + off) as usize;
            Some(format!("jsr_w {target}"))
        }
        0xAB | 0xAA => {                                                        // tableswitch/lookupswitch
            // padding
            let pad = (4 - (*pc % 4)) % 4;
            *pc += pad;
            let default = i32::from_be_bytes([b[*pc], b[*pc + 1], b[*pc + 2], b[*pc + 3]]);
            *pc += 4;
            let mut s = String::new();
            if op == 0xAB {
                let lo = rd_i32(pc);
                let hi = rd_i32(pc);
                let _ = write!(s, "tableswitch   {{ // {lo} to {hi}");
                for v in lo..=hi {
                    let off = rd_i32(pc) as isize;
                    let target = (*pc as isize - 4 + off) as usize;
                    let _ = write!(s, "\n{indent}         {v}: {target}");
                }
            } else {
                let n = rd_i32(pc);
                let _ = write!(s, "lookupswitch  {{");
                for _ in 0..n {
                    let k = rd_i32(pc);
                    let off = rd_i32(pc) as isize;
                    let target = (*pc as isize - 4 + off) as usize;
                    let _ = write!(s, "\n{indent}         {k}: {target}");
                }
            }
            let dt = (*pc as isize - 4 + default as isize) as usize;
            let _ = writeln!(s, "\n{indent}     default: {dt}\n{indent}   }}");
            return Some(s.trim_start().to_string());
        }
        0xB2..=0xBA => {                                                        // field/method ops
            let idx = rd_u16(pc) as usize;
            Some(format!("{base} {} {}", idx, cp_member(idx, op, cp)))
        }
        0xBB | 0xBD | 0xC0 | 0xC1 => {
            let idx = rd_u16(pc) as usize;
            Some(format!("{base} {} {}", idx, cp_class(idx, cp)))
        }
        0xBC => {                                                               // newarray
            let at = rd_u8(pc);
            let t = match at {
                4 => "boolean", 5 => "char", 6 => "float", 7 => "double",
                8 => "byte", 9 => "short", 10 => "int", 11 => "long", _ => "?",
            };
            Some(format!("newarray {t}"))
        }
        0xBE => Some("arraylength".to_string()),
        0xBF => Some("athrow".to_string()),
        0xBA => {
            let idx = rd_u16(pc) as usize;
            let _ = rd_u16(pc); // count, always 0
            Some(format!("invokedynamic {} {}", idx, cp_member(idx, op, cp)))
        }
        0xC3 => Some("monitorexit".to_string()),
        _ => Some(format!("{base}")),
    }
}

fn cp_short(idx: usize, cp: &crate::const_pool::ConstantPool) -> String {
    match cp.slots_iter().find(|(i, _)| *i == idx) {
        Some((_, CpEntry::Utf8(s))) => format!("// String {s}"),
        Some((_, CpEntry::Integer(v))) => format!("// int {v}"),
        Some((_, CpEntry::Long(v))) => format!("// long {v}"),
        Some((_, CpEntry::Float(v))) => format!("// float {v}"),
        Some((_, CpEntry::Double(v))) => format!("// double {v}"),
        Some((_, CpEntry::Class(i))) => {
            let name = cp.class_name_unchecked(*i);
            format!("// class {name}")
        }
        _ => String::new(),
    }
}

fn cp_class(idx: usize, cp: &crate::const_pool::ConstantPool) -> String {
    match cp.slots_iter().find(|(i, _)| *i == idx) {
        Some((_, CpEntry::Class(i))) => {
            format!("// class {}", cp.class_name_unchecked(*i))
        }
        _ => String::new(),
    }
}

fn cp_member(idx: usize, op: u8, cp: &crate::const_pool::ConstantPool) -> String {
    let kind = match op {
        0xB2 | 0xB3 | 0xB4 | 0xB5 => RefKind::Field,
        0xB9 | 0xBA => RefKind::InterfaceMethod,
        _ => RefKind::Method,
    };
    match cp.member_ref_unchecked(idx as u16, kind) {
        Some((c, n, d)) => format!("// {} {}.{}:{}", kind_word(op), c.replace('/', "."), n, d),
        None => String::new(),
    }
}

fn kind_word(op: u8) -> &'static str {
    match op {
        0xB2 | 0xB3 | 0xB4 | 0xB5 => "Field",
        0xB9 => "InterfaceMethod",
        0xBA => "InvokeDynamic",
        _ => "Method",
    }
}
