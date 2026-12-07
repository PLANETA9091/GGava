// GGava VM state: class table, loader, strings, natives, exceptions.
use classfile::{self, ClassFile, CPEntry};
use crate::heap::{Heap, Obj, Ref, Value};
use crate::interp;
use crate::{Throw};
use std::collections::HashMap;
use std::rc::Rc;

pub type NativeFn = fn(&mut Vm, &[Value]) -> Result<Option<Value>, Throw>;

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum ClassState {
    Loaded,
    Initializing,
    Initialized,
}

#[derive(Clone, Debug)]
pub struct LambdaInfo {
    /// BSM MethodHandle kind: 5=static, 6=virtual, 7=new(constructor), 8=interface, 9=private
    pub kind: u8,
    pub target_class: u32,
    pub target_name: u32,
    pub target_desc: u32,
    /// invokedType desc: (captured...)Liface;
    pub invoked_desc: String,
    pub iface_class: u32,
}

pub struct Method {
    pub name_id: u32,
    pub desc_id: u32,
    pub access: u16,
    pub decoded: Option<Rc<crate::decode::Decoded>>,
}

pub struct Class {
    pub name: String,
    pub name_id: u32,
    pub super_id: Option<u32>,
    pub interfaces: Vec<u32>,
    pub access: u16,
    pub file: Option<Rc<ClassFile>>,
    pub methods: Vec<Method>,
    /// (name_id, desc_id) -> instance field slot, includes inherited
    pub inst_slots: HashMap<(u32, u32), u16>,
    pub inst_slot_count: u16,
    /// (name_id, desc_id) -> static slot
    pub static_slots: HashMap<(u32, u32), u16>,
    pub statics: Vec<Value>,
    /// (name_id, desc_id) -> (class_id, method_idx): dispatch map incl inherited/defaults
    pub vtable: HashMap<(u32, u32), (u32, u32)>,
    pub state: ClassState,
    pub lambda: Option<LambdaInfo>,
}

pub struct Frame {
    pub class: u32,
    pub m_idx: u32,
    pub method: Rc<crate::decode::Decoded>,
    pub locals: Vec<Value>,
    pub stack: Vec<Value>,
    pub pc: usize,
}

thread_local! {
    pub static LAST_DISPATCH: std::cell::RefCell<String> = std::cell::RefCell::new(String::new());
}

pub struct Vm {
    pub classes: Vec<Class>,
    pub class_map: HashMap<String, u32>,
    pub heap: Heap,
    /// interned strings
    pub strings: Vec<String>,
    pub string_map: HashMap<String, u32>,
    /// native overrides keyed by (class_id, name_id, desc_id)
    pub natives: HashMap<(u32, u32, u32), NativeFn>,
    pub frames: Vec<Frame>,
    pub dispatch_count: u64,
    pub prof_windows: bool,
    pub prof_time: bool,
    pub trace: bool,
    pub stdout_ref: Option<Ref>,
    pub stderr_ref: Option<Ref>,
    /// throwable ref -> captured frames (class_id, method name_id)
    pub stacktraces: HashMap<Ref, Vec<(u32, u32)>>,
    /// one cached Class mirror per class: getClass() must be identity-stable
    pub mirrors: HashMap<u32, Ref>,
    pub classpaths: Vec<std::path::PathBuf>,
    pub props: HashMap<String, String>,
    pub exit_code: Option<i32>,
}

const ACC_STATIC: u16 = 0x0008;
const ACC_INTERFACE: u16 = 0x0200;
const ACC_NATIVE: u16 = 0x0100;
const ACC_ABSTRACT: u16 = 0x0400;
const ACC_SYNTHETIC: u16 = 0x1000;

impl Vm {
    pub fn new() -> Vm {
        Vm {
            classes: Vec::new(),
            class_map: HashMap::new(),
            heap: Heap::default(),
            strings: Vec::new(),
            string_map: HashMap::new(),
            natives: HashMap::new(),
            frames: Vec::new(),
            dispatch_count: 0,
            prof_windows: std::env::var("GGAVA_PROF").is_ok(),
            prof_time: std::env::var("GGAVA_PROF_TIME").is_ok(),
            trace: std::env::var("GGAVA_TRACE").is_ok(),
            stdout_ref: None,
            stderr_ref: None,
            stacktraces: HashMap::new(),
            mirrors: HashMap::new(),
            classpaths: Vec::new(),
            props: HashMap::new(),
            exit_code: None,
        }
    }

    pub fn intern(&mut self, s: &str) -> u32 {
        if let Some(id) = self.string_map.get(s) {
            return *id;
        }
        let id = self.strings.len() as u32;
        self.strings.push(s.to_string());
        self.string_map.insert(s.to_string(), id);
        id
    }

    pub fn register_native(&mut self, cls: &str, name: &str, desc: &str, f: NativeFn) {
        let cid = match self.load_class(cls) {
            Ok(c) => c,
            Err(_) => return,
        };
        let nid = self.intern(name);
        let did = self.intern(desc);
        self.natives.insert((cid, nid, did), f);
    }

    pub fn id_str(&self, id: u32) -> &str {
        &self.strings[id as usize]
    }

    // ---------- class loading ----------

    pub fn find_class_bytes(&self, name: &str) -> Option<Vec<u8>> {
        for dir in &self.classpaths {
            let p = dir.join(format!("{}.class", name));
            if p.is_file() {
                if let Ok(b) = std::fs::read(&p) {
                    return Some(b);
                }
            }
            // jimage layout: <dir>/<module>/<name>.class
            if let Ok(rd) = std::fs::read_dir(dir) {
                for e in rd.flatten() {
                    let p2 = e.path().join(format!("{}.class", name));
                    if p2.is_file() {
                        if let Ok(b) = std::fs::read(&p2) {
                            return Some(b);
                        }
                    }
                }
            }
        }
        None
    }

    pub fn load_class(&mut self, name: &str) -> Result<u32, String> {
        if let Some(id) = self.class_map.get(name) {
            return Ok(*id);
        }
        if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
            let caller = self.frames.last().map(|f| {
                let m = &self.classes[f.class as usize].methods[f.m_idx as usize];
                format!("{}::{} pc={}", self.classes[f.class as usize].name, self.strings[m.name_id as usize], f.pc)
            });
            eprintln!("[load] {} (depth {}) from {:?}", name, self.frames.len(), caller);
        }
        // primitive "classes" (Class.TYPE mirrors) and array classes: synthetic
        const PRIMS: [&str; 9] = ["int", "boolean", "byte", "char", "short", "long", "float", "double", "void"];
        if PRIMS.contains(&name) {
            let cid = self.synthetic_class(name);
            return Ok(cid);
        }
        if name.starts_with('[') {
            let obj_id = self.load_class("java/lang/Object")?;
            let cln_id = self.load_class("java/lang/Cloneable")?;
            let ser_id = self.load_class("java/io/Serializable")?;
            let nid = self.intern(name);
            let cid = self.classes.len() as u32;
            // inherit Object's vtable so e.g. arrays can clone()
            let mut vtable: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
            for (k, v) in self.classes[obj_id as usize].vtable.iter() {
                vtable.insert(*k, *v);
            }
            self.classes.push(Class {
                name: name.to_string(),
                name_id: nid,
                super_id: Some(obj_id),
                interfaces: vec![cln_id, ser_id],
                access: 0x1000,
                file: None,
                methods: Vec::new(),
                inst_slots: HashMap::new(),
                inst_slot_count: 0,
                static_slots: HashMap::new(),
                statics: Vec::new(),
                vtable,
                state: ClassState::Initialized,
                lambda: None,
            });
            self.class_map.insert(name.to_string(), cid);
            return Ok(cid);
        }
        let bytes = self
            .find_class_bytes(name)
            .ok_or_else(|| format!("ClassNotFoundException: {}", name))?;
        let file = classfile::parse(&bytes).map_err(|e| format!("ClassFormatError {} {}: {}", name, name, e))?;
        let _ = file.major;
        self.register_classfile(name, file)
    }

    fn synthetic_class(&mut self, name: &str) -> u32 {
        let nid = self.intern(name);
        let cid = self.classes.len() as u32;
        self.classes.push(Class {
            name: name.to_string(),
            name_id: nid,
            super_id: None,
            interfaces: Vec::new(),
            access: 0x1000,
            file: None,
            methods: Vec::new(),
            inst_slots: HashMap::new(),
            inst_slot_count: 0,
            static_slots: HashMap::new(),
            statics: Vec::new(),
            vtable: HashMap::new(),
            state: ClassState::Initialized,
            lambda: None,
        });
        self.class_map.insert(name.to_string(), cid);
        cid
    }

    fn register_classfile(&mut self, name: &str, file: ClassFile) -> Result<u32, String> {
        let this_name = classfile::cp_class_name(&file.cp, file.this_class).to_string();
        let this_name = if this_name.is_empty() { name.to_string() } else { this_name };
        // reserve the slot first so cyclic refs (impossible in Java, but be safe)
        let cid = self.classes.len() as u32;
        let nid = self.intern(&this_name);
        self.classes.push(Class {
            name: this_name.clone(),
            name_id: nid,
            super_id: None,
            interfaces: Vec::new(),
            access: file.access,
            file: Some(Rc::new(file)),
            methods: Vec::new(),
            inst_slots: HashMap::new(),
            inst_slot_count: 0,
            static_slots: HashMap::new(),
            statics: Vec::new(),
            vtable: HashMap::new(),
            state: ClassState::Loaded,
            lambda: None,
        });
        self.class_map.insert(this_name.clone(), cid);

        let cf = self.classes[cid as usize].file.clone().unwrap();
        // super
        let sup_name = if cf.super_class != 0 {
            classfile::cp_class_name(&cf.cp, cf.super_class).to_string()
        } else {
            String::new()
        };
        let super_id = if sup_name.is_empty() {
            None
        } else {
            if sup_name == this_name {
                return Err(format!("ClassCircularityError {}", sup_name));
            }
            let sid = self.load_class(&sup_name)?;
            Some(sid)
        };
        self.classes[cid as usize].super_id = super_id;

        // interfaces
        let mut ifaces = Vec::new();
        for i in &cf.interfaces {
            let iname = classfile::cp_class_name(&cf.cp, *i).to_string();
            let iid = self.load_class(&iname)?;
            ifaces.push(iid);
        }
        self.classes[cid as usize].interfaces = ifaces;

        // fields: slots
        let mut inst_slots: HashMap<(u32, u32), u16> = HashMap::new();
        let mut static_slots: HashMap<(u32, u32), u16> = HashMap::new();
        if let Some(sid) = super_id {
            for (k, v) in self.classes[sid as usize].inst_slots.iter() {
                inst_slots.insert(*k, *v);
            }
        }
        let mut next_inst = inst_slots.values().copied().max().map(|v| v + 1).unwrap_or(0);
        let mut statics: Vec<Value> = Vec::new();
        for f in &cf.fields {
            let key = (self.intern(&f.name), self.intern(&f.desc));
            if f.access & ACC_STATIC != 0 {
                let slot = statics.len() as u16;
                static_slots.insert(key, slot);
                statics.push(Value::default_zero(&f.desc));
            } else {
                inst_slots.insert(key, next_inst);
                next_inst += 1;
            }
        }
        let cls = &mut self.classes[cid as usize];
        cls.inst_slots = inst_slots;
        cls.inst_slot_count = next_inst;
        cls.static_slots = static_slots;
        cls.statics = statics;

        // methods
        let mut methods = Vec::new();
        for m in &cf.methods {
            methods.push(Method {
                name_id: self.intern(&m.name),
                desc_id: self.intern(&m.desc),
                access: m.access,
                decoded: None,
            });
        }
        self.classes[cid as usize].methods = methods;

        // vtable: start from super, add interface defaults, then declared
        let mut vtable: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
        if let Some(sid) = super_id {
            for (k, v) in self.classes[sid as usize].vtable.iter() {
                vtable.insert(*k, *v);
            }
        }
        // interface defaults (transitively)
        let mut ifqueue: Vec<u32> = self.classes[cid as usize].interfaces.clone();
        let mut seen: std::collections::HashSet<u32> = ifqueue.iter().copied().collect();
        while let Some(iid) = ifqueue.pop() {
            let entries: Vec<((u32, u32), (u32, u32))> = {
                let ic = &self.classes[iid as usize];
                let mut v = Vec::new();
                for (mi, m) in ic.methods.iter().enumerate() {
                    let abstract_m = m.access & ACC_ABSTRACT != 0;
                    let static_m = m.access & ACC_STATIC != 0;
                    let private_m = m.access & 0x0002 != 0;
                    if !abstract_m && !static_m && !private_m {
                        v.push(((m.name_id, m.desc_id), (iid, mi as u32)));
                    }
                }
                v
            };
            for (k, v) in entries {
                vtable.entry(k).or_insert(v);
            }
            let supers: Vec<u32> = self.classes[iid as usize].interfaces.clone();
            for s in supers {
                if seen.insert(s) {
                    ifqueue.push(s);
                }
            }
        }
        for (mi, m) in self.classes[cid as usize].methods.iter().enumerate() {
            vtable.insert((m.name_id, m.desc_id), (cid, mi as u32));
        }
        self.classes[cid as usize].vtable = vtable;

        Ok(cid)
    }

    /// Create a synthetic lambda class implementing one functional interface.
    pub fn make_lambda_class(&mut self, iface: u32, info: LambdaInfo) -> u32 {
        if self.trace {
            let tcls = self.classes[info.target_class as usize].name.clone();
            eprintln!("[make-lambda] iface={} kind={} target={}.{}", self.classes[iface as usize].name, info.kind, tcls, self.strings[info.target_name as usize]);
        }
        let iface_name = self.classes[iface as usize].name.clone();
        let synthetic_name = format!("GGava$lambda${}/{}", iface_name, self.classes.len());
        let name_id = self.intern(&synthetic_name);
        // vtable: inherit Object's, then add the SAM interface methods (they will
        // dispatch via the lambda info at call time)
        let mut vtable: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
        let obj_id = self.load_class("java/lang/Object").ok();
        if let Some(sid) = obj_id {
            let ot = self.classes[sid as usize].vtable.clone();
            for (k, v) in ot.iter() {
                vtable.insert(*k, *v);
            }
        }
        // create synthetic method entries for the ABSTRACT (SAM) surface only:
        // those dispatch via the lambda info. Default methods keep pointing at
        // the interface's real implementation so andThen/compose etc. work.
        // The SAM may live in a super-interface (e.g. BiFunction.apply), so
        // walk the interface hierarchy transitively.
        let mut synth_methods: Vec<Method> = Vec::new();
        let mut synth_vt: Vec<((u32, u32), (u32, u32))> = Vec::new();
        let mut default_vt: Vec<((u32, u32), (u32, u32))> = Vec::new();
        {
            let mut queue = vec![iface];
            let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
            let mut abstract_seen: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
            while let Some(iid) = queue.pop() {
                if !seen.insert(iid) {
                    continue;
                }
                let ic = &self.classes[iid as usize];
                for (mi, m) in ic.methods.iter().enumerate() {
                    let static_m = m.access & ACC_STATIC != 0;
                    let private_m = m.access & 0x0002 != 0;
                    if static_m || private_m {
                        continue;
                    }
                    let key = (m.name_id, m.desc_id);
                    if m.access & ACC_ABSTRACT != 0 {
                        if abstract_seen.insert(key) {
                            let idx = synth_methods.len() as u32;
                            synth_methods.push(Method { name_id: m.name_id, desc_id: m.desc_id, access: 0x1000, decoded: None });
                            synth_vt.push((key, (self.classes.len() as u32, idx)));
                        }
                    } else {
                        default_vt.push((key, (iid, mi as u32)));
                    }
                }
                let supers: Vec<u32> = self.classes[iid as usize].interfaces.clone();
                for s in supers {
                    queue.push(s);
                }
            }
        }
        for (k, v) in default_vt {
            vtable.insert(k, v);
        }
        for (k, v) in synth_vt {
            vtable.insert(k, v);
        }
        // lambda instances are cast to (iface & Serializable) bridges in javac
        // output; implement Serializable so those checkcasts pass
        let serializable = self.load_class("java/io/Serializable").ok();
        let obj_super = self.class_map.get("java/lang/Object").copied();
        let synth_cid = self.classes.len();
        let cid = self.classes.len() as u32;
        let mut ifaces = vec![iface];
        if let Some(sid) = serializable {
            ifaces.push(sid);
        }
        self.classes.push(Class {
            name: synthetic_name,
            name_id,
            super_id: obj_super,
            interfaces: ifaces,
            access: ACC_SYNTHETIC,
            file: None,
            methods: synth_methods,
            inst_slots: HashMap::new(),
            inst_slot_count: 0,
            static_slots: HashMap::new(),
            statics: Vec::new(),
            vtable,
            state: ClassState::Initialized,
            lambda: Some(info),
        });
        self.class_map.insert(name_id_str(&self.strings, name_id), cid);
        cid
    }

    /// Find a method (name, desc) in a class chain + interface defaults; returns
    /// (class_id, method_idx) or None.
    pub fn lookup_method(&self, class_id: u32, name_id: u32, desc_id: u32) -> Option<(u32, u32)> {
        let cls = &self.classes[class_id as usize];
        cls.vtable.get(&(name_id, desc_id)).copied()
    }

    // ---------- allocation & strings ----------

    /// Cached Class mirror: same class -> same mirror object (JLS identity).
    pub fn mirror_of(&mut self, cid: u32) -> Ref {
        if let Some(r) = self.mirrors.get(&cid) {
            return *r;
        }
        let r = self.heap.alloc(Obj::ClassMirror(cid));
        self.mirrors.insert(cid, r);
        r
    }

    pub fn alloc_instance(&mut self, cid: u32) -> Ref {
        let n = self.classes[cid as usize].inst_slot_count as usize;
        let mut fields = vec![Value::Null; n];
        {
            let cls = &self.classes[cid as usize];
            for ((nid, did), slot) in cls.inst_slots.iter() {
                let desc = self.strings[*did as usize].clone();
                fields[*slot as usize] = Value::default_zero(&desc);
            }
        }
        self.heap.alloc(Obj::Instance { class: cid, fields })
    }

    pub fn new_java_string(&mut self, s: &str) -> Ref {
        let cid = self.load_class("java/lang/String").unwrap();
        let (vid, vdesc, cid_, cdesc) = (self.intern("value"), self.intern("[B"), self.intern("coder"), self.intern("B"));
        let (value_slot, coder_slot) = {
            let cls = &self.classes[cid as usize];
            let vs = cls.inst_slots.get(&(vid, vdesc)).copied();
            let cs = cls.inst_slots.get(&(cid_, cdesc)).copied();
            if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
                if vs.is_none() || cs.is_none() {
                    eprintln!("[str-slot-miss] value={:?} coder={:?} slots={:?}", vs, cs, cls.inst_slots);
                }
            }
            (vs, cs)
        };
        // latin1 if all chars < 0x80, else UTF-16 bytes
        let ascii = s.chars().all(|c| (c as u32) < 0x80);
        let (bytes, coder): (Vec<u8>, i32) = if ascii {
            (s.bytes().collect(), 0)
        } else {
            let mut v = Vec::with_capacity(s.len() * 2);
            for c in s.encode_utf16() {
                v.extend_from_slice(&c.to_le_bytes());
            }
            (v, 1)
        };
        let barr = self.heap.alloc(Obj::ByteArray(bytes.iter().map(|&b| b as i8).collect()));
        let n = self.classes[cid as usize].inst_slot_count as usize;
        let mut fields = vec![Value::Null; n];
        {
            let cls = &self.classes[cid as usize];
            for ((nid, did), slot) in cls.inst_slots.iter() {
                let desc = self.strings[*did as usize].clone();
                fields[*slot as usize] = Value::default_zero(&desc);
            }
        }
        if let Some(vs) = value_slot {
            fields[vs as usize] = Value::Ref(barr);
        }
        if let Some(cs) = coder_slot {
            fields[cs as usize] = Value::Int(coder);
        }
        self.heap.alloc(Obj::Instance { class: cid, fields })
    }

    pub fn string_of(&self, r: Ref) -> Option<String> {
        let obj = self.heap.get(r)?;
        let (class, fields) = match obj {
            Obj::Instance { class, fields } => (*class, fields),
            _ => return None,
        };
        let cls = &self.classes[class as usize];
        if cls.name != "java/lang/String" {
            return None;
        }
        let vid = self.string_map.get("value").copied()?;
        let vdesc = self.string_map.get("[B").copied()?;
        let cid_ = self.string_map.get("coder").copied()?;
        let cdesc = self.string_map.get("B").copied()?;
        let vs = cls.inst_slots.get(&(vid, vdesc)).copied()?;
        let cs = cls.inst_slots.get(&(cid_, cdesc)).copied()?;
        let coder = fields.get(cs as usize)?.as_int();
        let barr = fields.get(vs as usize)?.as_ref()?;
        let bytes: Vec<u8> = match self.heap.get(barr)? {
            Obj::ByteArray(v) => v.iter().map(|&b| b as u8).collect(),
            _ => return None,
        };
        if coder == 0 {
            Some(bytes.iter().map(|&b| b as char).collect())
        } else {
            let units: Vec<u16> = bytes.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            Some(String::from_utf16_lossy(&units))
        }
    }

    pub fn is_string(&self, r: Ref) -> bool {
        match self.heap.get(r) {
            Some(Obj::Instance { class, .. }) => self.classes[*class as usize].name == "java/lang/String",
            _ => false,
        }
    }

    // ---------- class init ----------

    pub fn ensure_init(&mut self, cid: u32) -> Result<(), Throw> {
        let state = self.classes[cid as usize].state;
        if state != ClassState::Loaded {
            return Ok(());
        }
        // superclasses initialize first (JVMS §5.5)
        let sup = self.classes[cid as usize].super_id;
        if let Some(s) = sup {
            self.ensure_init(s)?;
        }
        if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
            eprintln!("[clinit] {}", self.classes[cid as usize].name);
        }
        self.classes[cid as usize].state = ClassState::Initializing;
        let clinit = self.intern("<clinit>");
        let void = self.intern("()V");
        let found = self.classes[cid as usize].methods.iter().position(|m| m.name_id == clinit && m.desc_id == void);
        if let Some(mi) = found {
            interp::call_static_idx(self, cid, mi as u32, vec![])?;
        }
        self.classes[cid as usize].state = ClassState::Initialized;
        Ok(())
    }

    // ---------- exceptions ----------

    pub fn throw_new(&mut self, cls: &str, msg: Option<&str>) -> Throw {
        match self.try_throw_new(cls, msg) {
            Ok(t) => t,
            Err(_) => {
                eprintln!("GGava fatal: cannot build exception {}", cls);
                std::process::exit(3);
            }
        }
    }

    fn try_throw_new(&mut self, cls: &str, msg: Option<&str>) -> Result<Throw, Throw> {
        if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
            let where_am_i = self.frames.last().map(|f| {
                let m = &self.classes[f.class as usize].methods[f.m_idx as usize];
                format!("{}::{}", self.classes[f.class as usize].name, self.strings[m.name_id as usize].clone())
            });
            let locals_dbg = self.frames.last().map(|f| f.locals.iter().take(6).cloned().collect::<Vec<_>>());
            eprintln!("[throw_new] {} at {:?} locals={:?}", cls, where_am_i, locals_dbg);
        }
        let cid = self.load_class(cls).map_err(|_| crate::Throw::new(0))?;
        self.ensure_init(cid)?;
        let n = self.classes[cid as usize].inst_slot_count as usize;
        let mut fields = vec![Value::Null; n];
        {
            let cls_ = &self.classes[cid as usize];
            for ((nid, did), slot) in cls_.inst_slots.iter() {
                let desc = self.strings[*did as usize].clone();
                fields[*slot as usize] = Value::default_zero(&desc);
            }
        }
        let r = self.heap.alloc(Obj::Instance { class: cid, fields });
        // init with message
        let init1 = (self.intern("<init>"), self.intern("(Ljava/lang/String;)V"));
        let init0 = (self.intern("<init>"), self.intern("()V"));
        let has1 = self.classes[cid as usize].vtable.contains_key(&init1);
        let has0 = self.classes[cid as usize].vtable.contains_key(&init0);
        let msg_ref = msg.map(|m| self.new_java_string(m));
        let res = if has1 {
            let mut a = vec![Value::Ref(r)];
            a.push(msg_ref.map(Value::Ref).unwrap_or(Value::Null));
            interp::call_special_by_ids(self, cid, init1.0, init1.1, a)
        } else if has0 {
            interp::call_special_by_ids(self, cid, init0.0, init0.1, vec![Value::Ref(r)])
        } else {
            Ok(Value::Null)
        };
        if let Err(e) = res {
            eprintln!("GGava: exception ctor threw during construction of {}", cls);
            return Err(e);
        }
        // capture stack trace of the current interpreted frames
        let snap: Vec<(u32, u32)> = self
            .frames
            .iter()
            .rev()
            .map(|f| {
                let m = &self.classes[f.class as usize].methods[f.m_idx as usize];
                (f.class, m.name_id)
            })
            .collect();
        self.stacktraces.insert(r, snap);
        Ok(Throw::new(r))
    }

    pub fn throw_npe(&mut self) -> Throw {
        self.throw_new("java/lang/NullPointerException", None)
    }

    pub fn throw_index(&mut self, idx: i32) -> Throw {
        self.throw_new("java/lang/ArrayIndexOutOfBoundsException", Some(&idx.to_string()))
    }

    pub fn throw_index_len(&mut self, idx: i32, len: i32) -> Throw {
        self.throw_new(
            "java/lang/ArrayIndexOutOfBoundsException",
            Some(&format!("Index {} out of bounds for length {}", idx, len)),
        )
    }

    pub fn throw_class_cast(&mut self, from: &str, to: &str) -> Throw {
        self.throw_new(
            "java/lang/ClassCastException",
            Some(&format!("class {} cannot be cast to class {}", from, to)),
        )
    }

    // ---------- field access helpers ----------

    pub fn inst_slot_of(&self, cid: u32, name: &str, desc: &str) -> Option<u16> {
        let nid = self.string_map.get(name).copied()?;
        let did = self.string_map.get(desc).copied()?;
        self.classes[cid as usize].inst_slots.get(&(nid, did)).copied()
    }

    pub fn get_inst_field(&self, r: Ref, cid: u32, name: &str, desc: &str) -> Value {
        let slot = self.inst_slot_of(cid, name, desc).expect("field slot");
        match self.heap.get(r) {
            Some(Obj::Instance { fields, .. }) => fields[slot as usize],
            _ => panic!("not an instance"),
        }
    }

    pub fn set_inst_field(&mut self, r: Ref, cid: u32, name: &str, desc: &str, v: Value) {
        let slot = self.inst_slot_of(cid, name, desc).expect("field slot");
        match self.heap.get_mut(r) {
            Some(Obj::Instance { fields, .. }) => fields[slot as usize] = v,
            _ => panic!("not an instance"),
        }
    }

    pub fn static_slot_of(&self, cid: u32, name: &str, desc: &str) -> Option<u16> {
        let nid = self.string_map.get(name).copied()?;
        let did = self.string_map.get(desc).copied()?;
        self.classes[cid as usize].static_slots.get(&(nid, did)).copied()
    }

    // ---------- dispatch counting ----------

    pub fn note_dispatch(&mut self) {
        self.dispatch_count += 1;
        if let Some(f) = self.frames.last() {
            let m = &self.classes[f.class as usize].methods[f.m_idx as usize];
            let insn_dbg = match m.decoded.as_ref().and_then(|d| d.insns.get(f.pc)) {
                Some(i) => format!(" {:?}", i),
                None => String::new(),
            };
            let label = format!("{}::{} pc={} {}", self.classes[f.class as usize].name, self.strings[m.name_id as usize], f.pc, insn_dbg);
            LAST_DISPATCH.with(|c| *c.borrow_mut() = label);
        }
        if self.prof_windows && self.dispatch_count >> 24 > 0 && self.dispatch_count & ((1 << 24) - 1) == 0 {
            eprintln!("=== GGAVA PROF n={} ===", self.dispatch_count);
        }
        if self.prof_time && self.dispatch_count % (4 << 20) == 0 {
            if let Some(f) = self.frames.last() {
                let c = &self.classes[f.class as usize];
                let m = &c.methods[f.m_idx as usize];
                eprintln!("[prof] {}::{}", c.name, self.strings[m.name_id as usize]);
            }
        }
    }
}

fn name_id_str(strings: &[String], id: u32) -> String {
    strings[id as usize].clone()
}

// helper re-exports for native implementations
pub use crate::heap::Value as V;

pub fn acc_static() -> u16 {
    ACC_STATIC
}
pub fn acc_interface() -> u16 {
    ACC_INTERFACE
}
pub fn acc_native() -> u16 {
    ACC_NATIVE
}
pub fn acc_abstract() -> u16 {
    ACC_ABSTRACT
}
