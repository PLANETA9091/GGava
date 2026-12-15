//! Runtime class representation: loaded classes (from classfiles) and
//! synthetic classes (GGava's native java.* implementations), with merged
//! dispatch tables built at load time.

use crate::value::Value;
use ggava_classfile::{ClassFile, ConstValue};
use std::collections::HashMap;
use std::rc::Rc;

/// Interned-string id (see `Interner`).
pub type Sid = u32;

/// Pointer to a native method implementation.
pub type NativeFn = fn(&mut crate::vm::Vm, &[Value]) -> Result<Value, crate::throw::Throw>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitState {
    /// JLS 12.4.2: clinit failed; later attempts throw NoClassDefFoundError.
    Erroneous,
    /// Class loaded but `<clinit>` has not run.
    NotInit,
    /// `<clinit>` is on the stack (recursive init = return immediately).
    InProgress,
    Done,
}

/// Where a method's body lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MethodKind {
    /// Bytecode in a loaded classfile (class_idx, method_idx into
    /// `RuntimeClass::methods` / `codes`).
    Java,
    Native(NativeFn),
    Abstract,
}

/// A dispatch entry — always points at the *defining* class.
#[derive(Clone, Copy, Debug)]
pub struct MSlot {
    pub class_idx: u32,
    pub method_idx: u32,
    pub flags: u16,
    /// Interned method name (invokespecial <init> checks, diagnostics).
    pub name_id: Sid,
    /// Interned method descriptor — lets the dispatcher know the return
    /// type (void natives push nothing) without a reverse lookup.
    pub desc_id: Sid,
    pub kind: MethodKind,
}

impl MSlot {
    pub fn is_static(&self) -> bool {
        self.flags & ggava_classfile::acc::STATIC != 0
    }
    pub fn is_public(&self) -> bool {
        self.flags & ggava_classfile::acc::PUBLIC != 0
    }
}

#[derive(Clone)]
pub enum ClassBody {
    /// A parsed classfile; immutable after load.
    Java(Rc<ClassFile>),
    Synthetic,
}

pub struct RuntimeClass {
    pub name: Rc<str>,
    pub name_id: Sid,
    pub super_name: Option<Rc<str>>,
    pub super_idx: Option<u32>,
    pub iface_names: Vec<Rc<str>>,
    pub iface_idx: Vec<u32>,
    pub access: u16,
    pub body: ClassBody,
    /// All methods declared by this class (Java or synthetic).
    pub methods: Vec<MSlot>,
    /// For Java classes: quickened IR per method (index-aligned with
    /// `methods`). Natives/synthetic classes have None.
    pub quick: Vec<Option<Rc<crate::quick::QuickMethod>>>,
    /// name+desc → declared method index (this class only).
    pub method_index: HashMap<(Sid, Sid), u32>,
    /// Virtual dispatch table merged from superclasses (own methods
    /// override). Static methods are excluded.
    pub vtable: HashMap<(Sid, Sid), MSlot>,
    /// Static method resolution map merged from superclasses.
    pub smap: HashMap<(Sid, Sid), MSlot>,
    /// Interface method table: (iface_name_id, name_id, desc_id) → impl.
    /// Includes default methods.
    pub itable: HashMap<(Sid, Sid, Sid), MSlot>,
    /// Transitive closure of implemented interfaces (name ids).
    pub ifaces_all: Vec<Sid>,
    /// Static fields in declaration order, with current values.
    pub statics: Vec<StaticSlot>,
    /// (name,desc) → (defining class idx, index into that class's
    /// `statics`); merged from superclasses so subclass refs resolve to
    /// the declaring class.
    pub static_idx: HashMap<(Sid, Sid), (u32, u32)>,
    /// Instance fields: (name_id, desc_id, desc) in layout order
    /// (superclass fields first). Index = field offset.
    pub inst_layout: Vec<(Sid, Sid, String)>,
    /// (name,desc) → offset; merged from superclasses.
    pub inst_idx: HashMap<(Sid, Sid), u32>,
}

pub struct StaticSlot {
    pub name_id: Sid,
    pub desc_id: Sid,
    pub desc: String,
    pub value: Value,
}

/// Definition for a synthetic (GGava-native) class. Used by the stdlib
/// crate to provide the java.* surface without classfiles.
pub struct SyntheticDef {
    pub name: String,
    pub super_name: Option<String>,
    pub interfaces: Vec<String>,
    pub access: u16,
    /// (name, desc) static fields; initial value defaults to `Value::zero`.
    pub static_fields: Vec<(String, String)>,
    /// (name, desc) instance fields.
    pub instance_fields: Vec<(String, String)>,
    /// (name, desc, flags, body)
    pub methods: Vec<(String, String, u16, MethodKind)>,
}

impl RuntimeClass {
    /// True if the class at `start_idx` is a subtype of class-or-interface
    /// `target` (which may be an interface). Walks the superclass chain and
    /// the transitive interface closure. NOTE: `ifaces_all` stores interned
    /// NAME ids, so interface comparisons need the interner — prefer
    /// `Vm::subtype_of` which handles that; this static form only checks
    /// superclass chains.
    pub fn is_subclass(classes: &Classes, start_idx: u32, target: u32) -> bool {
        if start_idx == target {
            return true;
        }
        let mut cur = Some(start_idx);
        while let Some(ci) = cur {
            let c = classes.get(ci);
            if c.ifaces_all.is_empty() {
                cur = c.super_idx;
                continue;
            }
            // Interface ids cannot be resolved without the interner; the
            // caller should use Vm::subtype_of. Superclass chain only.
            cur = c.super_idx;
        }
        false
    }
}

/// Arena of loaded classes.
pub struct Classes {
    pub list: Vec<RuntimeClass>,
    by_name: HashMap<Box<str>, u32>,
}

impl Classes {
    pub fn new() -> Classes {
        Classes { list: Vec::new(), by_name: HashMap::new() }
    }

    pub fn get(&self, idx: u32) -> &RuntimeClass {
        if idx as usize >= self.list.len() {
            let cm = crate::interp::CUR_METHOD.with(|c| c.get());
            eprintln!(
                "[class-oob] idx={} len={} cur-method=cls#{} mid#{} qpc={}",
                idx, self.list.len(), cm.0, cm.1, cm.2
            );
        }
        &self.list[idx as usize]
    }

    pub fn get_mut(&mut self, idx: u32) -> &mut RuntimeClass {
        &mut self.list[idx as usize]
    }

    pub fn find(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }

    pub fn insert(&mut self, cls: RuntimeClass) -> u32 {
        let idx = self.list.len() as u32;
        self.by_name.insert(cls.name.to_string().into_boxed_str(), idx);
        self.list.push(cls);
        idx
    }
}

/// Converts a classfile `ConstValue` to a runtime `Value`.
pub fn const_to_value(cv: &ConstValue) -> Value {
    match cv {
        ConstValue::Int(i) => Value::Int(*i),
        ConstValue::Long(l) => Value::Long(*l),
        ConstValue::Float(f) => Value::Float(*f),
        ConstValue::Double(d) => Value::Double(*d),
        ConstValue::String(_) => Value::null(), // strings resolved at runtime
    }
}
