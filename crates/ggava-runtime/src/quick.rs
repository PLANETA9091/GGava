//! Quickened IR: bytecode is decoded once per method into a typed
//! instruction stream (`Vec<Insn>`), so the interpreter never re-parses
//! operand bytes, re-aligns switch tables, or re-derives branch targets at
//! run time. Lazy per-site caches (`Cache`) back constant-pool references
//! and provide monomorphic inline caches for calls and field access.

use crate::class::{MSlot, MethodKind, Sid};
use crate::value::{Ref, Value};
use ggava_classfile::{Code, RefKind};
use std::cell::RefCell;
use std::rc::Rc;

/// One decoded instruction: typed payload in `op`, cp index in `b` (for
/// lazy resolution + diagnostics), original bytecode pc in `bc_pc`.
#[derive(Clone, Copy, Debug)]
pub struct Insn {
    pub op: Op,
    pub b: u32,
    pub bc_pc: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Nop,
    AConstNull,
    ConstInt(i32),
    LConstSel(u32),
    FConstSel(u32),
    DConstSel(u32),
    ConstLong(u32),
    ConstDouble(u32),
    ConstFloat(u32),
    ConstString(u32),
    ConstClass(u32),
    ConstCondy(u32),
    LoadInt(u16),
    LoadLong(u16),
    LoadFloat(u16),
    LoadDouble(u16),
    LoadRef(u16),
    StoreInt(u16),
    StoreLong(u16),
    StoreFloat(u16),
    StoreDouble(u16),
    StoreRef(u16),
    LoadArrInt,
    LoadArrLong,
    LoadArrFloat,
    LoadArrDouble,
    LoadArrRef,
    LoadArrByte,
    LoadArrChar,
    LoadArrShort,
    StoreArrInt,
    StoreArrLong,
    StoreArrFloat,
    StoreArrDouble,
    StoreArrRef,
    StoreArrByte,
    StoreArrChar,
    StoreArrShort,
    Pop,
    Pop2,
    Dup,
    DupX1,
    DupX2,
    Dup2,
    Dup2X1,
    Dup2X2,
    Swap,
    IAdd,
    LAdd,
    FAdd,
    DAdd,
    ISub,
    LSub,
    FSub,
    DSub,
    IMul,
    LMul,
    FMul,
    DMul,
    IDiv,
    LDiv,
    FDiv,
    DDiv,
    IRem,
    LRem,
    FRem,
    DRem,
    INeg,
    LNeg,
    FNeg,
    DNeg,
    IShl,
    LShl,
    IShr,
    LShr,
    IUShr,
    LUShr,
    IAnd,
    LAnd,
    IOr,
    LOr,
    IXor,
    LXor,
    LCmp,
    FCmpL,
    FCmpG,
    DCmpL,
    DCmpG,
    I2L,
    I2F,
    I2D,
    L2I,
    L2F,
    L2D,
    F2I,
    F2L,
    F2D,
    D2I,
    D2L,
    D2F,
    I2B,
    I2C,
    I2S,
    IInc { local: u16, c: i32 },
    Branch(u32),
    IfEq(u32),
    IfNe(u32),
    IfLt(u32),
    IfGe(u32),
    IfGt(u32),
    IfLe(u32),
    IfICmpEq(u32),
    IfICmpNe(u32),
    IfICmpLt(u32),
    IfICmpGe(u32),
    IfICmpGt(u32),
    IfICmpLe(u32),
    IfAcmpeq(u32),
    IfAcmpne(u32),
    IfNull(u32),
    IfNonNull(u32),
    TableSwitch(u32),
    LookupSwitch(u32),
    IReturn,
    LReturn,
    FReturn,
    DReturn,
    AReturn,
    Return,
    GetStatic(u32),
    PutStatic(u32),
    GetField(u32),
    PutField(u32),
    InvokeVirtual(u32),
    InvokeSpecial(u32),
    InvokeStatic(u32),
    InvokeInterface(u32),
    InvokeDynamic(u32),
    New(u32),
    NewArrPrim(u8),
    NewArrRef(u32),
    MultiNewArr { cache: u32, dims: u8 },
    ArrayLen,
    AThrow,
    CheckCast(u32),
    InstanceOf(u32),
    MonitorEnter,
    MonitorExit,
    Jsr(u32),
    Ret(u16),
}

/// Per-instruction-site lazily resolved data.
#[derive(Clone, Debug)]
pub enum Cache {
    Empty,
    Str(Ref),
    /// Resolved class (new / anewarray / checkcast / instanceof / multianewarray).
    Class(u32),
    /// java.lang.Class mirror (ldc of a class constant).
    ClassObj { class: u32, obj: Ref },
    InstField { offset: usize },
    StaticField { class_idx: u32, sidx: usize },
    /// Monomorphic inline cache. `recv_class == u32::MAX` means the site is
    /// receiver-independent (invokestatic / invokespecial).
    Call { recv_class: u32, slot: MSlot, n_values: u8 },
    Concat { recipe: Box<str>, desc: Box<str>, constants: Box<[Value]> },
    IndyUnsupported(Box<str>),
    /// Resolved CONSTANT_Dynamic value.
    Condy(Value),
    /// LambdaMetafactory site: everything needed to build/dispatch the
    /// lambda object.
    LambdaSite {
        ifname: Box<str>,
        sam: (crate::class::Sid, crate::class::Sid),
        impl_slot: crate::class::MSlot,
        captured: Box<[Value]>,
        bound_this: bool,
        /// Method reference to a constructor: allocate, init, return.
        ctor: bool,
        n_sam: u8,
        /// indy call-site args: popped fresh on EVERY execution (they are
        /// per-invocation captures, not constants).
        n_stack: u8,
        /// Capture-free lambdas produce identical objects every execution;
        /// cache one per site instead of leaking an arena object per call.
        /// 0 = not cached (capturing lambdas always allocate).
        cached_obj: u32,
        /// impl handle is REF_invokeVirtual/REF_invokeInterface: run the impl
        /// virtually on the first SAM argument at dispatch time.
        virtual_impl: bool,
    },
    /// ObjectMethods (record) site: 0=equals, 1=hashCode, 2=toString.
    RecordMH { class_idx: u32, kind: u8, comps: Box<[(crate::class::Sid, crate::class::Sid)]> },
    /// SwitchBootstraps.typeSwitch: candidate classes for pattern switches.
    TypeSwitch { classes: Box<[u32]> },
}

#[derive(Clone, Debug)]
pub struct SwitchTable {
    pub default: usize,
    pub keys: Vec<i32>,
    pub targets: Vec<usize>,
}

/// Exception handler range in original bytecode pcs.
#[derive(Clone, Copy, Debug)]
pub struct ExRange {
    pub start: u16,
    pub end: u16,
    pub handler_bc: u16,
    pub catch_cp: Option<u16>,
}

pub struct QuickMethod {
    pub insns: Vec<Insn>,
    /// Long/Double/Float constants (indexed by op payload).
    pub consts: Vec<Value>,
    pub switches: Vec<SwitchTable>,
    pub caches: RefCell<Vec<Cache>>,
    /// Exception handler ranges (bytecode pcs).
    pub exception_ranges: Vec<ExRange>,
    /// max_locals from the Code attribute (frame locals sizing).
    pub locals_hint: usize,
    /// bc_pc → insn index (exception handler targets).
    pub bc_to_insn: Vec<usize>,
    /// (bc_pc, line) from LineNumberTable.
    pub line_numbers: Vec<(u16, u16)>,
    pub source_file: Option<Rc<str>>,
    pub max_stack: usize,
    /// Slot widths of the call args (this first when instance) — cached so
    /// frame setup needs no descriptor parse.
    pub arg_widths: Box<[usize]>,
    /// Sum of arg_widths.
    pub total_args: usize,
    /// Descriptor ends with ")V".
    pub is_void: bool,
}

pub enum DecodeOutcome {
    Ok(Rc<QuickMethod>),
    Err(String),
}

/// ldc of Integer/Float resolves at decode time (cp is available); String
/// and Class become lazily-resolved cache sites.
#[allow(clippy::too_many_arguments)]
fn decode_ldc(
    consts: &mut Vec<Value>,
    caches: &mut Vec<Cache>,
    insns: &mut Vec<Insn>,
    bc_to_insn: &mut [usize],
    op_pc: usize,
    cp: &ggava_classfile::ConstantPool,
    idx: usize,
) {
    use ggava_classfile::CpEntry;
    let entry = cp
        .slots_iter()
        .find(|(i, _)| *i == idx)
        .map(|(_, e)| e.clone());
    bc_to_insn[op_pc] = insns.len();
    let insn = match entry {
        Some(CpEntry::Integer(v)) => Insn { op: Op::ConstInt(v), b: idx as u32, bc_pc: op_pc as u16 },
        Some(CpEntry::Float(v)) => {
            consts.push(Value::Float(v));
            Insn { op: Op::ConstFloat((consts.len() - 1) as u32), b: idx as u32, bc_pc: op_pc as u16 }
        }
        Some(CpEntry::String(_)) => {
            caches.push(Cache::Empty);
            Insn { op: Op::ConstString((caches.len() - 1) as u32), b: idx as u32, bc_pc: op_pc as u16 }
        }
        Some(CpEntry::Class(_)) => {
            caches.push(Cache::Empty);
            Insn { op: Op::ConstClass((caches.len() - 1) as u32), b: idx as u32, bc_pc: op_pc as u16 }
        }
        Some(CpEntry::Dynamic { .. }) => {
            caches.push(Cache::Empty);
            Insn { op: Op::ConstCondy((caches.len() - 1) as u32), b: idx as u32, bc_pc: op_pc as u16 }
        }
        other => {
            // Unsupported ldc target — decoded as an error marker op.
            let _ = other;
            caches.push(Cache::IndyUnsupported(Box::from("ldc constant")));
            Insn { op: Op::ConstString((caches.len() - 1) as u32), b: idx as u32, bc_pc: op_pc as u16 }
        }
    };
    insns.push(insn);
}

/// Decodes a method's bytecode into the quickened IR.
pub fn decode(slot: MSlot, code: &Code, cf: &ggava_classfile::ClassFile) -> DecodeOutcome {
    // Cache call-arg slot widths (this first when instance) so frame setup
    // never parses a descriptor string.
    let mdesc = &cf.methods[slot.method_idx as usize].desc;
    let d0 = crate::value::Descriptor::parse(mdesc);
    let mut aw = Vec::with_capacity(d0.params.len() + 1);
    if slot.flags & ggava_classfile::acc::STATIC == 0 {
        aw.push(1usize);
    }
    for p in &d0.params {
        aw.push(crate::value::slot_width(p));
    }
    let total_args: usize = aw.iter().sum();
    let is_void = mdesc.ends_with(")V");
    let arg_widths = aw.into_boxed_slice();
    let b = &code.bytecode;
    let mut insns: Vec<Insn> = Vec::with_capacity(b.len());
    let mut consts: Vec<Value> = Vec::new();
    let mut switches: Vec<SwitchTable> = Vec::new();
    let mut caches: Vec<Cache> = Vec::new();
    let mut bc_to_insn: Vec<usize> = vec![usize::MAX; b.len() + 1];
    let dump_target = std::env::var("GGAVA_DUMP_METHOD").ok();
    let do_dump = dump_target.as_deref() == Some(&format!("{}::<init>", cf.this_class));
    // (insn idx, opcode enum to rebuild with target, target bc_pc)
    let mut br_fixups: Vec<(usize, u8, usize)> = Vec::new(); // insn idx, tag, target bc
    let mut switch_fixups: Vec<(usize, Vec<(i32, usize)>, usize)> = Vec::new(); // insn idx, (key,bc) pairs, default bc

    let mut pc = 0usize;
    while pc < b.len() {
        let op_pc = pc;
        let op = b[pc];
        pc += 1;
        macro_rules! push {
            ($opval:expr) => {{
                bc_to_insn[op_pc] = insns.len();
                insns.push(Insn { op: $opval, b: 0, bc_pc: op_pc as u16 });
            }};
        }
        macro_rules! push_b {
            ($opval:expr, $bv:expr) => {{
                bc_to_insn[op_pc] = insns.len();
                insns.push(Insn { op: $opval, b: $bv as u32, bc_pc: op_pc as u16 });
            }};
        }
        macro_rules! push_br {
            ($tag:expr, $target:expr) => {{
                let idx = insns.len();
                bc_to_insn[op_pc] = idx;
                insns.push(Insn { op: Op::Nop, b: 0, bc_pc: op_pc as u16 });
                br_fixups.push((idx, $tag, $target));
            }};
        }
        macro_rules! r8 {
            () => {{
                let v = b[pc];
                pc += 1;
                v
            }};
        }
        macro_rules! r16 {
            () => {{
                let v = u16::from_be_bytes([b[pc], b[pc + 1]]);
                pc += 2;
                v as usize
            }};
        }
        macro_rules! r32 {
            () => {{
                let v = i32::from_be_bytes([b[pc], b[pc + 1], b[pc + 2], b[pc + 3]]);
                pc += 4;
                v
            }};
        }
        macro_rules! cache_idx {
            () => {{
                caches.push(Cache::Empty);
                (caches.len() - 1) as u32
            }};
        }

        match op {
            0x00 => push!(Op::Nop),
            0x01 => push!(Op::AConstNull),
            0x02..=0x08 => push!(Op::ConstInt(op as i32 - 0x03)),
            0x09 => push!(Op::LConstSel(0)),
            0x0a => push!(Op::LConstSel(1)),
            0x0b..=0x0d => push!(Op::FConstSel((op - 0x0b) as u32)),
            0x0e | 0x0f => push!(Op::DConstSel((op - 0x0e) as u32)),
            0x10 => {
                let v = b[pc] as i8 as i32;
                pc += 1;
                push!(Op::ConstInt(v));
            }
            0x11 => {
                let v = i16::from_be_bytes([b[pc], b[pc + 1]]) as i32;
                pc += 2;
                push!(Op::ConstInt(v));
            }
            0x12 | 0x13 => {
                let idx = if op == 0x12 { r8!() as usize } else { r16!() };
                decode_ldc(&mut consts, &mut caches, &mut insns, &mut bc_to_insn, op_pc, &cf.cp, idx);
            }
            0x14 => {
                // ldc2_w: Long / Double
                let idx = r16!();
                match cf.cp.slots_iter().find(|(i, _)| *i == idx).map(|(_, e)| e.clone()) {
                    Some(ggava_classfile::CpEntry::Long(l)) => {
                        consts.push(Value::Long(l));
                        push!(Op::ConstLong((consts.len() - 1) as u32));
                    }
                    Some(ggava_classfile::CpEntry::Double(d)) => {
                        consts.push(Value::Double(d));
                        push!(Op::ConstDouble((consts.len() - 1) as u32));
                    }
                    other => {
                        return DecodeOutcome::Err(format!(
                            "ldc2_w of non-wide constant {other:?} at {op_pc}"
                        ))
                    }
                }
            }
            0x15 => push!(Op::LoadInt(r8!() as u16)),
            0x16 => push!(Op::LoadLong(r8!() as u16)),
            0x17 => push!(Op::LoadFloat(r8!() as u16)),
            0x18 => push!(Op::LoadDouble(r8!() as u16)),
            0x19 => push!(Op::LoadRef(r8!() as u16)),
            0x1a..=0x1d => push!(Op::LoadInt((op - 0x1a) as u16)),
            0x1e..=0x21 => push!(Op::LoadLong((op - 0x1e) as u16)),
            0x22..=0x25 => push!(Op::LoadFloat((op - 0x22) as u16)),
            0x26..=0x29 => push!(Op::LoadDouble((op - 0x26) as u16)),
            0x2a..=0x2d => push!(Op::LoadRef((op - 0x2a) as u16)),
            0x2e => push!(Op::LoadArrInt),
            0x2f => push!(Op::LoadArrLong),
            0x30 => push!(Op::LoadArrFloat),
            0x31 => push!(Op::LoadArrDouble),
            0x32 => push!(Op::LoadArrRef),
            0x33 => push!(Op::LoadArrByte),
            0x34 => push!(Op::LoadArrChar),
            0x35 => push!(Op::LoadArrShort),
            0x36 => push!(Op::StoreInt(r8!() as u16)),
            0x37 => push!(Op::StoreLong(r8!() as u16)),
            0x38 => push!(Op::StoreFloat(r8!() as u16)),
            0x39 => push!(Op::StoreDouble(r8!() as u16)),
            0x3a => push!(Op::StoreRef(r8!() as u16)),
            0x3b..=0x3e => push!(Op::StoreInt((op - 0x3b) as u16)),
            0x3f..=0x42 => push!(Op::StoreLong((op - 0x3f) as u16)),
            0x43..=0x46 => push!(Op::StoreFloat((op - 0x43) as u16)),
            0x47..=0x4a => push!(Op::StoreDouble((op - 0x47) as u16)),
            0x4b..=0x4e => push!(Op::StoreRef((op - 0x4b) as u16)),
            0x4f => push!(Op::StoreArrInt),
            0x50 => push!(Op::StoreArrLong),
            0x51 => push!(Op::StoreArrFloat),
            0x52 => push!(Op::StoreArrDouble),
            0x53 => push!(Op::StoreArrRef),
            0x54 => push!(Op::StoreArrByte),
            0x55 => push!(Op::StoreArrChar),
            0x56 => push!(Op::StoreArrShort),
            0x57 => push!(Op::Pop),
            0x58 => push!(Op::Pop2),
            0x59 => push!(Op::Dup),
            0x5a => push!(Op::DupX1),
            0x5b => push!(Op::DupX2),
            0x5c => push!(Op::Dup2),
            0x5d => push!(Op::Dup2X1),
            0x5e => push!(Op::Dup2X2),
            0x5f => push!(Op::Swap),
            0x60 => push!(Op::IAdd),
            0x61 => push!(Op::LAdd),
            0x62 => push!(Op::FAdd),
            0x63 => push!(Op::DAdd),
            0x64 => push!(Op::ISub),
            0x65 => push!(Op::LSub),
            0x66 => push!(Op::FSub),
            0x67 => push!(Op::DSub),
            0x68 => push!(Op::IMul),
            0x69 => push!(Op::LMul),
            0x6a => push!(Op::FMul),
            0x6b => push!(Op::DMul),
            0x6c => push!(Op::IDiv),
            0x6d => push!(Op::LDiv),
            0x6e => push!(Op::FDiv),
            0x6f => push!(Op::DDiv),
            0x70 => push!(Op::IRem),
            0x71 => push!(Op::LRem),
            0x72 => push!(Op::FRem),
            0x73 => push!(Op::DRem),
            0x74 => push!(Op::INeg),
            0x75 => push!(Op::LNeg),
            0x76 => push!(Op::FNeg),
            0x77 => push!(Op::DNeg),
            0x78 => push!(Op::IShl),
            0x79 => push!(Op::LShl),
            0x7a => push!(Op::IShr),
            0x7b => push!(Op::LShr),
            0x7c => push!(Op::IUShr),
            0x7d => push!(Op::LUShr),
            0x7e => push!(Op::IAnd),
            0x7f => push!(Op::LAnd),
            0x80 => push!(Op::IOr),
            0x81 => push!(Op::LOr),
            0x82 => push!(Op::IXor),
            0x83 => push!(Op::LXor),
            0x84 => {
                let local = r8!();
                let c = b[pc] as i8 as i32;
                pc += 1;
                push!(Op::IInc { local: local as u16, c });
            }
            0x85 => push!(Op::I2L),
            0x86 => push!(Op::I2F),
            0x87 => push!(Op::I2D),
            0x88 => push!(Op::L2I),
            0x89 => push!(Op::L2F),
            0x8a => push!(Op::L2D),
            0x8b => push!(Op::F2I),
            0x8c => push!(Op::F2L),
            0x8d => push!(Op::F2D),
            0x8e => push!(Op::D2I),
            0x8f => push!(Op::D2L),
            0x90 => push!(Op::D2F),
            0x91 => push!(Op::I2B),
            0x92 => push!(Op::I2C),
            0x93 => push!(Op::I2S),
            0x94 => push!(Op::LCmp),
            0x95 => push!(Op::FCmpL),
            0x96 => push!(Op::FCmpG),
            0x97 => push!(Op::DCmpL),
            0x98 => push!(Op::DCmpG),
            0x99..=0x9e => {
                let off = (((b[pc] as u16) << 8) | b[pc + 1] as u16) as u16 as i16 as i32;
                pc += 2;
                let target = (op_pc as i64 + off as i64) as usize;
                let tag = match op {
                    0x99 => 0, 0x9a => 1, 0x9b => 2, 0x9c => 3, 0x9d => 4, _ => 5,
                };
                push_br!(tag, target);
            }
            0x9f..=0xa4 => {
                let off = (((b[pc] as u16) << 8) | b[pc + 1] as u16) as u16 as i16 as i32;
                pc += 2;
                let target = (op_pc as i64 + off as i64) as usize;
                let tag = 12 + (op - 0x9f); // IfICmpEq..IfICmpLe
                push_br!(tag, target);
            }
            0xa5 | 0xa6 => {
                let off = (((b[pc] as u16) << 8) | b[pc + 1] as u16) as u16 as i16 as i32;
                pc += 2;
                let target = (op_pc as i64 + off as i64) as usize;
                push_br!(if op == 0xa5 { 6 } else { 7 }, target);
            }
            0xa7 => {
                let off = (((b[pc] as u16) << 8) | b[pc + 1] as u16) as u16 as i16 as i32;
                pc += 2;
                let target = (op_pc as i64 + off as i64) as usize;
                push_br!(8, target); // goto
            }
            0xa8 => {
                let off = (((b[pc] as u16) << 8) | b[pc + 1] as u16) as u16 as i16 as i32;
                pc += 2;
                let target = (op_pc as i64 + off as i64) as usize;
                push_br!(9, target); // jsr
            }
            0xa9 => push!(Op::Ret(r8!() as u16)),
            0xaa => {
                // tableswitch
                let mut a = (pc + 3) / 4 * 4;
                let default = i32::from_be_bytes([b[a], b[a + 1], b[a + 2], b[a + 3]]);
                let lo = i32::from_be_bytes([b[a + 4], b[a + 5], b[a + 6], b[a + 7]]);
                let hi = i32::from_be_bytes([b[a + 8], b[a + 9], b[a + 10], b[a + 11]]);
                let mut keys = Vec::new();
                let mut pairs = Vec::new();
                for v in lo..=hi {
                    let off = i32::from_be_bytes([b[a + 12], b[a + 13], b[a + 14], b[a + 15]]);
                    pairs.push((v, (op_pc as i64 + off as i64) as usize));
                    keys.push(v);
                    a += 4;
                }
                let def_target = (op_pc as i64 + default as i64) as usize;
                pc = a + 12; // past default + lo + hi + all case offsets
                let si = switches.len();
                switches.push(SwitchTable { default: usize::MAX, keys, targets: Vec::new() });
                switch_fixups.push((insns.len(), pairs, def_target));
                push!(Op::TableSwitch(si as u32));
            }
            0xab => {
                // lookupswitch
                let a = (pc + 3) / 4 * 4;
                let default = i32::from_be_bytes([b[a], b[a + 1], b[a + 2], b[a + 3]]);
                let n = i32::from_be_bytes([b[a + 4], b[a + 5], b[a + 6], b[a + 7]]) as usize;
                let mut keys = Vec::with_capacity(n);
                let mut pairs = Vec::with_capacity(n);
                let mut p = a + 8;
                for _ in 0..n {
                    let k = i32::from_be_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]);
                    let off = i32::from_be_bytes([b[p + 4], b[p + 5], b[p + 6], b[p + 7]]);
                    keys.push(k);
                    pairs.push((k, (op_pc as i64 + off as i64) as usize));
                    p += 8;
                }
                let def_target = (op_pc as i64 + default as i64) as usize;
                pc = p;
                let si = switches.len();
                switches.push(SwitchTable { default: usize::MAX, keys, targets: Vec::new() });
                switch_fixups.push((insns.len(), pairs, def_target));
                push!(Op::LookupSwitch(si as u32));
            }
            0xac => push!(Op::IReturn),
            0xad => push!(Op::LReturn),
            0xae => push!(Op::FReturn),
            0xaf => push!(Op::DReturn),
            0xb0 => push!(Op::AReturn),
            0xb1 => push!(Op::Return),
            0xb2 => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::GetStatic(ci), idx);
            }
            0xb3 => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::PutStatic(ci), idx);
            }
            0xb4 => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::GetField(ci), idx);
            }
            0xb5 => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::PutField(ci), idx);
            }
            0xb6 => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::InvokeVirtual(ci), idx);
            }
            0xb7 => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::InvokeSpecial(ci), idx);
            }
            0xb8 => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::InvokeStatic(ci), idx);
            }
            0xb9 => {
                let idx = r16!();
                let _count = b[pc];
                pc += 2;
                let ci = cache_idx!();
                push_b!(Op::InvokeInterface(ci), idx);
            }
            0xba => {
                let idx = r16!();
                pc += 2;
                let ci = cache_idx!();
                push_b!(Op::InvokeDynamic(ci), idx);
            }
            0xbb => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::New(ci), idx);
            }
            0xbc => push!(Op::NewArrPrim(r8!())),
            0xbd => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::NewArrRef(ci), idx);
            }
            0xbe => push!(Op::ArrayLen),
            0xbf => push!(Op::AThrow),
            0xc0 => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::CheckCast(ci), idx);
            }
            0xc1 => {
                let idx = r16!();
                let ci = cache_idx!();
                push_b!(Op::InstanceOf(ci), idx);
            }
            0xc2 => push!(Op::MonitorEnter),
            0xc3 => push!(Op::MonitorExit),
            0xc4 => {
                // wide
                let wop = r8!();
                match wop {
                    0x15 => push!(Op::LoadInt(r16!() as u16)),
                    0x16 => push!(Op::LoadLong(r16!() as u16)),
                    0x17 => push!(Op::LoadFloat(r16!() as u16)),
                    0x18 => push!(Op::LoadDouble(r16!() as u16)),
                    0x19 => push!(Op::LoadRef(r16!() as u16)),
                    0x36 => push!(Op::StoreInt(r16!() as u16)),
                    0x37 => push!(Op::StoreLong(r16!() as u16)),
                    0x38 => push!(Op::StoreFloat(r16!() as u16)),
                    0x39 => push!(Op::StoreDouble(r16!() as u16)),
                    0x3a => push!(Op::StoreRef(r16!() as u16)),
                    0x84 => {
                        let local = r16!();
                        let c = (((b[pc] as u16) << 8) | b[pc + 1] as u16) as u16 as i16 as i32;
                        pc += 2;
                        push!(Op::IInc { local: local as u16, c });
                    }
                    0xa9 => push!(Op::Ret(r16!() as u16)),
                    _ => return DecodeOutcome::Err(format!("bad wide op {wop:#04x} at {op_pc}")),
                }
            }
            0xc5 => {
                let idx = r16!();
                let dims = r8!();
                let ci = cache_idx!();
                push!(Op::MultiNewArr { cache: ci, dims });
                // b carries cp idx for errors:
                if let Some(last) = insns.last_mut() {
                    last.b = idx as u32;
                }
            }
            0xc6 | 0xc7 => {
                let off = (((b[pc] as u16) << 8) | b[pc + 1] as u16) as u16 as i16 as i32;
                pc += 2;
                let target = (op_pc as i64 + off as i64) as usize;
                push_br!(if op == 0xc6 { 10 } else { 11 }, target);
            }
            0xc8 => {
                let off = r32!();
                let target = (op_pc as i64 + off as i64) as usize;
                push_br!(8, target); // goto_w
            }
            0xc9 => {
                let off = r32!();
                let target = (op_pc as i64 + off as i64) as usize;
                push_br!(9, target); // jsr_w
            }
            _ => return DecodeOutcome::Err(format!("unknown opcode {op:#04x} at {op_pc}")),
        }
    }

    // Patch branch fixups: rebuild the Op with the resolved insn index.
    for (idx, tag, target) in br_fixups {
        let t_insn = if target < bc_to_insn.len() {
            bc_to_insn[target]
        } else {
            usize::MAX
        };
        if t_insn == usize::MAX {
            return DecodeOutcome::Err(format!(
                "branch target bc pc {target} out of range (fixup at insn {idx}, tag {tag})"
            ));
        }
        let opv = match tag {
            0 => Op::IfEq(t_insn as u32),
            1 => Op::IfNe(t_insn as u32),
            2 => Op::IfLt(t_insn as u32),
            3 => Op::IfGe(t_insn as u32),
            4 => Op::IfGt(t_insn as u32),
            5 => Op::IfLe(t_insn as u32),
            6 => Op::IfAcmpeq(t_insn as u32),
            7 => Op::IfAcmpne(t_insn as u32),
            8 => Op::Branch(t_insn as u32),
            9 => Op::Jsr(t_insn as u32),
            10 => Op::IfNull(t_insn as u32),
            11 => Op::IfNonNull(t_insn as u32),
            12 => Op::IfICmpEq(t_insn as u32),
            13 => Op::IfICmpNe(t_insn as u32),
            14 => Op::IfICmpLt(t_insn as u32),
            15 => Op::IfICmpGe(t_insn as u32),
            16 => Op::IfICmpGt(t_insn as u32),
            _ => Op::IfICmpLe(t_insn as u32),
        };
        insns[idx].op = opv;
    }
    // Patch switch tables: map bc targets to insn indices.
    for (insn_idx, pairs, def) in switch_fixups {
        let mut targets = Vec::with_capacity(pairs.len());
        for (_k, t) in &pairs {
            let ti = bc_to_insn[*t];
            if ti == usize::MAX {
                return DecodeOutcome::Err(format!(
                "switch target bc pc {t} out of range (switch insn {insn_idx})"
            ));
            }
            targets.push(ti);
        }
        let di = bc_to_insn[def];
        if di == usize::MAX {
            return DecodeOutcome::Err(format!("switch default bc pc {def} out of range"));
        }
        let si = match insns[insn_idx].op {
            Op::TableSwitch(s) | Op::LookupSwitch(s) => s as usize,
            _ => unreachable!(),
        };
        switches[si].default = di;
        switches[si].targets = targets;
    }

    if do_dump {
        eprintln!("[dump] {}::<init> {} insns", cf.this_class, insns.len());
        for i in &insns {
            eprintln!("[dump]   bc={:4} {:?}", i.bc_pc, i.op);
        }
        eprintln!("[dump] arg_widths={:?} locals_hint={}", arg_widths, code.max_locals);
    }
    DecodeOutcome::Ok(Rc::new(QuickMethod {
        insns,
        consts,
        switches,
        caches: RefCell::new(caches),
        bc_to_insn,
        line_numbers: code.line_numbers.clone(),
        exception_ranges: code
            .exception_table
            .iter()
            .map(|h| ExRange {
                start: h.start_pc,
                end: h.end_pc,
                handler_bc: h.handler_pc,
                catch_cp: h.catch_type,
            })
            .collect(),
        locals_hint: code.max_locals as usize,
        source_file: cf.source_file.clone().map(|s| Rc::from(s.as_str())),
        max_stack: code.max_stack as usize,
        arg_widths,
        total_args,
        is_void,
    }))
}

use crate::throw::Throw;
// Silence unused import when decoder helpers change.
#[allow(unused)]
fn _kind_check(_rk: RefKind, _mk: MethodKind, _ms: MSlot) {}
