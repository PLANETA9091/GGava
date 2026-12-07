// GGava bytecode decoder: bytecode bytes -> typed instructions, resolved once.
use classfile::{CPEntry, CodeAttr};
use crate::vm::Vm;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Arith {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Neg,
    Shl,
    Shr,
    UShr,
    And,
    Or,
    Xor,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConvOp {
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
}

#[derive(Debug, Clone)]
pub enum Const {
    Int(i32),
    Str(u32),    // heap ref to a java String
    Class(u32),  // class id (mirror created at exec)
    MH { kind: u8, class: u32, name: u32, desc: u32 },
    MT(String),
    Dyn { bsm: u16, name: String, desc: String },
}

#[derive(Debug, Clone)]
pub enum Insn {
    Nop,
    AConstNull,
    ConstI(i32),
    ConstL(i64),
    ConstF(f32),
    ConstD(f64),
    Push(i32),
    Load(u8, u16),
    Store(u8, u16),
    XLoad(char),
    XStore(char),
    ArrLen,
    Pop,
    Pop2,
    Dup,
    DupX1,
    DupX2,
    Dup2,
    Dup2X1,
    Dup2X2,
    Swap,
    Arith(Arith, char),
    Conv(ConvOp),
    LCmp,
    FCmp(bool),
    DCmp(bool),
    If(u8, i32),     // cond 0..=5; branch offset relative to insn bc
    IfCmp(u8, i32),
    IfACmp(u8, i32),
    IfNull(i32, bool), // bool: true = nonnull
    Goto(i32),
    TableSwitch { def: i32, low: i32, targets: Vec<i32> },
    LookupSwitch { def: i32, pairs: Vec<(i32, i32)> },
    Return(char), // 'V' for void
    GetStatic(u32, u16, char),
    PutStatic(u32, u16, char),
    GetField(u16, char),
    PutField(u16, char),
    InvokeV(u32, u32, u32),
    InvokeS(u32, u32, u32),
    InvokeSt(u32, u32, u32),
    InvokeI(u32, u32, u32),
    InvokeDyn(u16, u16),
    New(u32),
    NewArr(char),
    ANewArr(u32),
    MultiNewArr { prim: Option<char>, elem: Option<u32>, dims: u8 },
    AThrow,
    CheckCast(u32),
    InstanceOf(u32),
    MonitorEnter,
    MonitorExit,
    Ldc(Const),
    Ldc2(Const),
}

pub struct ExRange {
    pub start: u16,
    pub end: u16, // exclusive insn index
    pub handler: u16,
    pub catch_class: Option<u32>, // interned internal name
}

pub struct Decoded {
    pub insns: Vec<Insn>,
    pub max_locals: u16,
    pub ex_ranges: Vec<ExRange>,
}

struct Dec<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Dec<'a> {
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
    fn s2(&mut self) -> i32 {
        self.u2() as i16 as i32
    }
    fn s4(&mut self) -> i32 {
        self.u4() as i32
    }
}

pub fn decode_method(vm: &mut Vm, cid: u32, m_idx: u32) -> Result<Rc<Decoded>, String> {
    let cf = vm.classes[cid as usize].file.clone().ok_or_else(|| "no classfile".to_string())?;
    let minfo = &cf.methods[m_idx as usize];
    let code: CodeAttr = minfo.code.clone().ok_or_else(|| "no code".to_string())?;
    let cp = &cf.cp;

    let mut bc_to_insn: Vec<u16> = vec![u16::MAX; code.bytecode.len()];
    let mut insns: Vec<Insn> = Vec::new();
    let mut d = Dec { b: &code.bytecode, p: 0 };

    macro_rules! load_cid {
        ($idx:expr) => {{
            let cn = classfile::cp_class_name(cp, $idx).to_string();
            vm.load_class(&cn).map_err(|e| format!("decode: {}", e))?
        }};
    }

    while d.p < d.b.len() {
        let bc = d.p;
        bc_to_insn[bc] = insns.len() as u16;
        let op = d.u1();
        let mut push_multi: Option<Vec<Insn>> = None;
        let insn = match op {
            0x00 => Insn::Nop,
            0x01 => Insn::AConstNull,
            0x02 => Insn::ConstI(-1),
            0x03..=0x08 => Insn::ConstI((op - 0x03) as i32),
            0x09 | 0x0a => Insn::ConstL((op - 0x09) as i64),
            0x0b..=0x0d => Insn::ConstF((op - 0x0b) as f32),
            0x0e | 0x0f => Insn::ConstD((op - 0x0e) as f64),
            0x10 => Insn::Push(d.u1() as i8 as i32),
            0x11 => Insn::Push(d.u2() as i16 as i32),
            0x12 => {
                let idx = d.u1() as u16;
                Insn::Ldc(ldc_const(vm, cp, idx)?)
            }
            0x13 => {
                let idx = d.u2();
                Insn::Ldc(ldc_const(vm, cp, idx)?)
            }
            0x14 => {
                let idx = d.u2();
                Insn::Ldc2(ldc2_const(cp, idx))
            }
            0x15..=0x19 => {
                let kind = (op - 0x15) as u8;
                Insn::Load(kind, d.u1() as u16)
            }
            0x1a..=0x1d => Insn::Load(0, (op - 0x1a) as u16),
            0x1e..=0x21 => Insn::Load(1, (op - 0x1e) as u16),
            0x22..=0x25 => Insn::Load(2, (op - 0x22) as u16),
            0x26..=0x29 => Insn::Load(3, (op - 0x26) as u16),
            0x2a => Insn::Load(4, 0),
            0x2b..=0x2d => Insn::Load(4, (op - 0x2b + 1) as u16),
            0x2e => Insn::XLoad('I'),
            0x2f => Insn::XLoad('L'),
            0x30 => Insn::XLoad('F'),
            0x31 => Insn::XLoad('D'),
            0x32 => Insn::XLoad('A'),
            0x33 => Insn::XLoad('B'),
            0x34 => Insn::XLoad('C'),
            0x35 => Insn::XLoad('S'),
            0x36..=0x3a => {
                let kind = (op - 0x36) as u8;
                Insn::Store(kind, d.u1() as u16)
            }
            0x3b..=0x3e => Insn::Store(0, (op - 0x3b) as u16),
            0x3f..=0x42 => Insn::Store(1, (op - 0x3f) as u16),
            0x43..=0x46 => Insn::Store(2, (op - 0x43) as u16),
            0x47..=0x4a => Insn::Store(3, (op - 0x47) as u16),
            0x4b..=0x4e => Insn::Store(4, (op - 0x4b) as u16),
            0x4f => Insn::XStore('I'),
            0x50 => Insn::XStore('L'),
            0x51 => Insn::XStore('F'),
            0x52 => Insn::XStore('D'),
            0x53 => Insn::XStore('A'),
            0x54 => Insn::XStore('B'),
            0x55 => Insn::XStore('C'),
            0x56 => Insn::XStore('S'),
            0x57 => Insn::Pop,
            0x58 => Insn::Pop2,
            0x59 => Insn::Dup,
            0x5a => Insn::DupX1,
            0x5b => Insn::DupX2,
            0x5c => Insn::Dup2,
            0x5d => Insn::Dup2X1,
            0x5e => Insn::Dup2X2,
            0x5f => Insn::Swap,
            0x60 => Insn::Arith(Arith::Add, 'I'),
            0x61 => Insn::Arith(Arith::Add, 'L'),
            0x62 => Insn::Arith(Arith::Add, 'F'),
            0x63 => Insn::Arith(Arith::Add, 'D'),
            0x64 => Insn::Arith(Arith::Sub, 'I'),
            0x65 => Insn::Arith(Arith::Sub, 'L'),
            0x66 => Insn::Arith(Arith::Sub, 'F'),
            0x67 => Insn::Arith(Arith::Sub, 'D'),
            0x68 => Insn::Arith(Arith::Mul, 'I'),
            0x69 => Insn::Arith(Arith::Mul, 'L'),
            0x6a => Insn::Arith(Arith::Mul, 'F'),
            0x6b => Insn::Arith(Arith::Mul, 'D'),
            0x6c => Insn::Arith(Arith::Div, 'I'),
            0x6d => Insn::Arith(Arith::Div, 'L'),
            0x6e => Insn::Arith(Arith::Div, 'F'),
            0x6f => Insn::Arith(Arith::Div, 'D'),
            0x70 => Insn::Arith(Arith::Rem, 'I'),
            0x71 => Insn::Arith(Arith::Rem, 'L'),
            0x72 => Insn::Arith(Arith::Rem, 'F'),
            0x73 => Insn::Arith(Arith::Rem, 'D'),
            0x74 => Insn::Arith(Arith::Neg, 'I'),
            0x75 => Insn::Arith(Arith::Neg, 'L'),
            0x76 => Insn::Arith(Arith::Neg, 'F'),
            0x77 => Insn::Arith(Arith::Neg, 'D'),
            0x78 => Insn::Arith(Arith::Shl, 'I'),
            0x79 => Insn::Arith(Arith::Shl, 'L'),
            0x7a => Insn::Arith(Arith::Shr, 'I'),
            0x7b => Insn::Arith(Arith::Shr, 'L'),
            0x7c => Insn::Arith(Arith::UShr, 'I'),
            0x7d => Insn::Arith(Arith::UShr, 'L'),
            0x7e => Insn::Arith(Arith::And, 'I'),
            0x7f => Insn::Arith(Arith::And, 'L'),
            0x80 => Insn::Arith(Arith::Or, 'I'),
            0x81 => Insn::Arith(Arith::Or, 'L'),
            0x82 => Insn::Arith(Arith::Xor, 'I'),
            0x83 => Insn::Arith(Arith::Xor, 'L'),
            0x84 => {
                let slot = d.u1() as u16;
                let c = d.u1() as i8 as i32;
                push_multi = Some(vec![
                    Insn::Load(0, slot),
                    Insn::ConstI(c),
                    Insn::Arith(Arith::Add, 'I'),
                    Insn::Store(0, slot),
                ]);
                if let Some(v) = &push_multi {
                    bc_to_insn[bc] = (insns.len()) as u16;
                    insns.extend(v.clone());
                }
                continue;
            }
            0x85 => Insn::Conv(ConvOp::I2L),
            0x86 => Insn::Conv(ConvOp::I2F),
            0x87 => Insn::Conv(ConvOp::I2D),
            0x88 => Insn::Conv(ConvOp::L2I),
            0x89 => Insn::Conv(ConvOp::L2F),
            0x8a => Insn::Conv(ConvOp::L2D),
            0x8b => Insn::Conv(ConvOp::F2I),
            0x8c => Insn::Conv(ConvOp::F2L),
            0x8d => Insn::Conv(ConvOp::F2D),
            0x8e => Insn::Conv(ConvOp::D2I),
            0x8f => Insn::Conv(ConvOp::D2L),
            0x90 => Insn::Conv(ConvOp::D2F),
            0x91 => Insn::Conv(ConvOp::I2B),
            0x92 => Insn::Conv(ConvOp::I2C),
            0x93 => Insn::Conv(ConvOp::I2S),
            0x94 => Insn::LCmp,
            0x95 => Insn::FCmp(false),
            0x96 => Insn::FCmp(true),
            0x97 => Insn::DCmp(false),
            0x98 => Insn::DCmp(true),
            0x99..=0x9e => Insn::If(op - 0x99, d.s2()),
            0x9f..=0xa4 => Insn::IfCmp(op - 0x9f, d.s2()),
            0xa5 => Insn::IfACmp(0, d.s2()),
            0xa6 => Insn::IfACmp(1, d.s2()),
            0xa7 => Insn::Goto(d.s2()),
            0xa8 | 0xa9 => return Err("jsr/ret not supported".into()),
            0xaa => {
                d.p = (d.p + 3) & !3;
                let def = d.s4();
                let low = d.s4();
                let high = d.s4();
                let n = (high - low + 1).max(0) as usize;
                let mut targets = Vec::with_capacity(n);
                for _ in 0..n {
                    targets.push(d.s4());
                }
                Insn::TableSwitch { def, low, targets }
            }
            0xab => {
                d.p = (d.p + 3) & !3;
                let def = d.s4();
                let npairs = d.u4() as usize;
                let mut pairs = Vec::with_capacity(npairs);
                for _ in 0..npairs {
                    let k = d.s4();
                    let t = d.s4();
                    pairs.push((k, t));
                }
                Insn::LookupSwitch { def, pairs }
            }
            0xac => Insn::Return('I'),
            0xad => Insn::Return('L'),
            0xae => Insn::Return('F'),
            0xaf => Insn::Return('D'),
            0xb0 => Insn::Return('A'),
            0xb1 => Insn::Return('V'),
            0xb2 => {
                let idx = d.u2();
                let (c, n, de) = resolve_field(cp, idx);
                let c2 = load_cid!(c);
                let (nid, did) = (vm.intern(&n), vm.intern(&de));
                let (owner, slot) = static_slot_of(vm, c2, nid, did).ok_or_else(|| format!("static field {} not found", n))?;
                Insn::GetStatic(owner, slot, desc_char(&de))
            }
            0xb3 => {
                let idx = d.u2();
                let (c, n, de) = resolve_field(cp, idx);
                let c2 = load_cid!(c);
                let (nid, did) = (vm.intern(&n), vm.intern(&de));
                let (owner, slot) = static_slot_of(vm, c2, nid, did).ok_or_else(|| format!("static field {} not found", n))?;
                Insn::PutStatic(owner, slot, desc_char(&de))
            }
            0xb4 => {
                let idx = d.u2();
                let (c, n, de) = resolve_field(cp, idx);
                let _ = c;
                let c2 = load_cid!(cp_field_class(cp, idx));
                let slot = inst_slot_of_any(vm, c2, &n, &de).ok_or_else(|| format!("field {} not found", n))?;
                Insn::GetField(slot, desc_char(&de))
            }
            0xb5 => {
                let idx = d.u2();
                let (c, n, de) = resolve_field(cp, idx);
                let _ = c;
                let c2 = load_cid!(cp_field_class(cp, idx));
                let slot = inst_slot_of_any(vm, c2, &n, &de).ok_or_else(|| format!("field {} not found", n))?;
                Insn::PutField(slot, desc_char(&de))
            }
            0xb6 => {
                let idx = d.u2();
                let (c, n, de) = resolve_method(cp, idx);
                let c2 = load_cid!(c);
                Insn::InvokeV(c2, vm.intern(&n), vm.intern(&de))
            }
            0xb7 => {
                let idx = d.u2();
                let (c, n, de) = resolve_method(cp, idx);
                let c2 = load_cid!(c);
                Insn::InvokeS(c2, vm.intern(&n), vm.intern(&de))
            }
            0xb8 => {
                let idx = d.u2();
                let (c, n, de) = resolve_method(cp, idx);
                let c2 = load_cid!(c);
                Insn::InvokeSt(c2, vm.intern(&n), vm.intern(&de))
            }
            0xb9 => {
                let idx = d.u2();
                d.u1();
                d.u1();
                let (c, n, de) = resolve_iface_method(cp, idx);
                let c2 = load_cid!(c);
                Insn::InvokeI(c2, vm.intern(&n), vm.intern(&de))
            }
            0xba => {
                let idx = d.u2();
                d.u1();
                d.u1();
                match &cp[idx as usize] {
                    CPEntry::InvokeDynamic { bsm, nat } => Insn::InvokeDyn(*bsm, *nat),
                    _ => return Err("bad indy".into()),
                }
            }
            0xbb => {
                let idx = d.u2();
                let c2 = load_cid!(idx);
                Insn::New(c2)
            }
            0xbc => {
                let at = d.u1();
                let ch = match at {
                    4 => 'Z',
                    5 => 'C',
                    6 => 'F',
                    7 => 'D',
                    8 => 'B',
                    9 => 'S',
                    10 => 'I',
                    11 => 'J',
                    _ => return Err(format!("bad newarray {}", at)),
                };
                Insn::NewArr(ch)
            }
            0xbd => {
                let idx = d.u2();
                let c2 = load_cid!(idx);
                Insn::ANewArr(c2)
            }
            0xbe => Insn::ArrLen,
            0xbf => Insn::AThrow,
            0xc0 => {
                let idx = d.u2();
                let c2 = load_cid!(idx);
                Insn::CheckCast(c2)
            }
            0xc1 => {
                let idx = d.u2();
                let c2 = load_cid!(idx);
                Insn::InstanceOf(c2)
            }
            0xc2 => Insn::MonitorEnter,
            0xc3 => Insn::MonitorExit,
            0xc4 => {
                let wop = d.u1();
                match wop {
                    0x15 => Insn::Load(0, d.u2()),
                    0x16 => Insn::Load(1, d.u2()),
                    0x17 => Insn::Load(2, d.u2()),
                    0x18 => Insn::Load(3, d.u2()),
                    0x19 => Insn::Load(4, d.u2()),
                    0x37 => Insn::Store(0, d.u2()),
                    0x38 => Insn::Store(1, d.u2()),
                    0x39 => Insn::Store(2, d.u2()),
                    0x3a => Insn::Store(3, d.u2()),
                    0x3b => Insn::Store(4, d.u2()),
                    0x84 => {
                        let slot = d.u2();
                        let c = d.s2();
                        let start = insns.len() as u16;
                        bc_to_insn[bc] = start;
                        insns.push(Insn::Load(0, slot));
                        insns.push(Insn::ConstI(c));
                        insns.push(Insn::Arith(Arith::Add, 'I'));
                        insns.push(Insn::Store(0, slot));
                        continue;
                    }
                    _ => return Err(format!("bad wide {}", wop)),
                }
            }
            0xc5 => {
                let idx = d.u2();
                let dims = d.u1();
                let desc = classfile::cp_class_name(cp, idx).to_string();
                let (prim, elem) = parse_array_desc(vm, &desc)?;
                Insn::MultiNewArr { prim, elem, dims }
            }
            0xc6 => Insn::IfNull(d.s2(), false),
            0xc7 => Insn::IfNull(d.s2(), true),
            _ => return Err(format!("bad opcode {:02x}", op)),
        };
        insns.push(insn);
    }

    // resolve branch targets: relative-to-bc offsets -> absolute insn indices
    for i in 0..insns.len() {
        let rel = |off: i32| -> usize {
            // find the bc of this insn: we do not track it; instead recompute
            // via bc_to_insn inverse. Branch offsets were stored relative to
            // the insn's opcode bc; we approximate by searching: instead, we
            // stored ABSOLUTE bc in a side vec during decode? We did not, so
            // resolve via a second pass below.
            let _ = off;
            0
        };
        let _ = rel;
        let _ = i;
    }
    let decoded = resolve_branches(insns, &bc_to_insn)?;

    let ex_ranges = code
        .exception_table
        .iter()
        .map(|h| ExRange {
            start: bc_to_insn[h.start_pc as usize],
            end: if (h.end_pc as usize) >= code.bytecode.len() {
                decoded.insns.len() as u16
            } else {
                bc_to_insn[h.end_pc as usize]
            },
            handler: bc_to_insn[h.handler_pc as usize],
            catch_class: h.catch_type.map(|ct| vm.intern(classfile::cp_class_name(cp, ct))),
        })
        .collect();

    Ok(Rc::new(Decoded { insns: decoded.insns, max_locals: code.max_locals, ex_ranges }))
}

/// Second pass: convert stored relative offsets to insn indices. Branch insns
/// carry (bc, off) encoded as off = signed offset; we need the insn's bc. We
/// reconstruct insn bc by re-scanning bc_to_insn for sequential entries.
fn resolve_branches(insns: Vec<Insn>, bc_to_insn: &[u16]) -> Result<Decoded, String> {
    // build insn_index -> bc map (first bc mapping to each insn index)
    let mut insn_bc: Vec<i32> = vec![-1; insns.len()];
    for (bc, idx) in bc_to_insn.iter().enumerate() {
        if *idx != u16::MAX && insn_bc[*idx as usize] < 0 {
            insn_bc[*idx as usize] = bc as i32;
        }
    }
    let fix = |off: i32, bc: i32| -> Result<usize, String> {
        let t = (bc + off) as usize;
        let idx = bc_to_insn
            .get(t)
            .copied()
            .ok_or_else(|| format!("branch out of range"))?;
        if idx == u16::MAX {
            return Err(format!("branch to mid-instruction at bc {}", t));
        }
        Ok(idx as usize)
    };
    let mut out = insns;
    for i in 0..out.len() {
        let bc = insn_bc[i];
        out[i] = match &out[i] {
            Insn::If(c, off) => Insn::If(*c, fix(*off, bc)? as i32),
            Insn::IfCmp(c, off) => Insn::IfCmp(*c, fix(*off, bc)? as i32),
            Insn::IfACmp(c, off) => Insn::IfACmp(*c, fix(*off, bc)? as i32),
            Insn::IfNull(off, b) => Insn::IfNull(fix(*off, bc)? as i32, *b),
            Insn::Goto(off) => Insn::Goto(fix(*off, bc)? as i32),
            Insn::TableSwitch { def, low, targets } => Insn::TableSwitch {
                def: fix(*def, bc)? as i32,
                low: *low,
                targets: targets
                    .iter()
                    .map(|o| fix(*o, bc).map(|x| x as i32))
                    .collect::<Result<Vec<_>, _>>()?,
            },
            Insn::LookupSwitch { def, pairs } => Insn::LookupSwitch {
                def: fix(*def, bc)? as i32,
                pairs: pairs
                    .iter()
                    .map(|(k, o)| fix(*o, bc).map(|x| (*k, x as i32)))
                    .collect::<Result<Vec<_>, _>>()?,
            },
            other => other.clone(),
        };
    }
    // branch fields now hold insn indices directly
    Ok(Decoded { insns: out, max_locals: 0, ex_ranges: Vec::new() })
}

fn ldc_const(vm: &mut Vm, cp: &[CPEntry], idx: u16) -> Result<Const, String> {
    match &cp[idx as usize] {
        CPEntry::Integer(_) => Ok(Const::Int(match &cp[idx as usize] {
            CPEntry::Integer(i) => *i,
            _ => 0,
        })),
        CPEntry::Float(f) => Ok(Const::MT(format!("F:{}", f.to_bits()))),
        CPEntry::String(si) => {
            let s = classfile::cp_utf8(cp, *si).to_string();
            let r = vm.new_java_string(&s);
            Ok(Const::Str(r))
        }
        CPEntry::Class(_) => {
            let cn = classfile::cp_class_name(cp, idx).to_string();
            let cid = vm.load_class(&cn)?;
            Ok(Const::Class(cid))
        }
        CPEntry::MethodHandle { kind, idx } => {
            let (c, n, de) = match &cp[*idx as usize] {
                CPEntry::MethodRef { class, nat } => {
                    let (n, de) = nat_of(cp, *nat);
                    (*class, n, de)
                }
                CPEntry::IfaceMethodRef { class, nat } => {
                    let (n, de) = nat_of(cp, *nat);
                    (*class, n, de)
                }
                _ => return Err("bad MH".into()),
            };
            let cid = vm.load_class(&classfile::cp_class_name(cp, c).to_string())?;
            Ok(Const::MH { kind: *kind, class: cid, name: vm.intern(&n), desc: vm.intern(&de) })
        }
        CPEntry::MethodType(di) => Ok(Const::MT(classfile::cp_utf8(cp, *di).to_string())),
        CPEntry::Dynamic { bsm, nat } => {
            let (n, de) = nat_of(cp, *nat);
            Ok(Const::Dyn { bsm: *bsm, name: n, desc: de })
        }
        _ => Err("unsupported ldc kind".into()),
    }
}

fn ldc2_const(cp: &[CPEntry], idx: u16) -> Const {
    match &cp[idx as usize] {
        CPEntry::Long(l) => Const::MT(format!("L:{}", l)),
        CPEntry::Double(dd) => Const::MT(format!("D:{}", dd.to_bits())),
        _ => Const::MT(String::new()),
    }
}

fn resolve_field(cp: &[CPEntry], idx: u16) -> (u16, String, String) {
    match &cp[idx as usize] {
        CPEntry::FieldRef { class, nat } => {
            let (n, de) = nat_of(cp, *nat);
            (*class, n, de)
        }
        _ => (0, String::new(), String::new()),
    }
}

fn cp_field_class(cp: &[CPEntry], idx: u16) -> u16 {
    match &cp[idx as usize] {
        CPEntry::FieldRef { class, .. } => *class,
        _ => 0,
    }
}

fn resolve_method(cp: &[CPEntry], idx: u16) -> (u16, String, String) {
    match &cp[idx as usize] {
        CPEntry::MethodRef { class, nat } | CPEntry::IfaceMethodRef { class, nat } => {
            let (n, de) = nat_of(cp, *nat);
            (*class, n, de)
        }
        _ => (0, String::new(), String::new()),
    }
}

fn resolve_iface_method(cp: &[CPEntry], idx: u16) -> (u16, String, String) {
    match &cp[idx as usize] {
        CPEntry::IfaceMethodRef { class, nat } => {
            let (n, de) = nat_of(cp, *nat);
            (*class, n, de)
        }
        _ => (0, String::new(), String::new()),
    }
}

fn nat_of(cp: &[CPEntry], idx: u16) -> (String, String) {
    match &cp[idx as usize] {
        CPEntry::NameAndType { name, desc } => (
            classfile::cp_utf8(cp, *name).to_string(),
            classfile::cp_utf8(cp, *desc).to_string(),
        ),
        _ => (String::new(), String::new()),
    }
}

fn desc_char(desc: &str) -> char {
    desc.bytes().next().map(|b| b as char).unwrap_or('I')
}

fn static_slot_of(vm: &Vm, cid: u32, nid: u32, did: u32) -> Option<(u32, u16)> {
    let mut cur = Some(cid);
    while let Some(c) = cur {
        if let Some(s) = vm.classes[c as usize].static_slots.get(&(nid, did)) {
            return Some((c, *s));
        }
        cur = vm.classes[c as usize].super_id;
    }
    None
}

fn inst_slot_of_any(vm: &Vm, cid: u32, name: &str, desc: &str) -> Option<u16> {
    let nid = vm.string_map.get(name).copied()?;
    let did = vm.string_map.get(desc).copied()?;
    let mut cur = Some(cid);
    while let Some(c) = cur {
        if let Some(s) = vm.classes[c as usize].inst_slots.get(&(nid, did)) {
            return Some(*s);
        }
        cur = vm.classes[c as usize].super_id;
    }
    None
}

fn parse_array_desc(vm: &mut Vm, desc: &str) -> Result<(Option<char>, Option<u32>), String> {
    let core = desc.trim_start_matches('[');
    match core.bytes().next() {
        Some(b'L') => {
            let name = core[1..core.len() - 1].to_string();
            let cid = vm.load_class(&name)?;
            Ok((None, Some(cid)))
        }
        Some(c) => Ok((Some(c as char), None)),
        None => Err("bad array desc".into()),
    }
}
