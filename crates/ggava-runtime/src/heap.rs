// GGava heap: plain owned objects, no GC (workloads are bounded).

pub type Ref = u32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Ref(Ref),
    Null,
}

impl Value {
    pub fn as_int(self) -> i32 {
        match self {
            Value::Int(i) => i,
            _ => panic!("expected int, got {:?}", self),
        }
    }
    pub fn as_long(self) -> i64 {
        match self {
            Value::Long(l) => l,
            Value::Int(i) => i as i64,
            _ => panic!("expected long, got {:?}", self),
        }
    }
    pub fn as_float(self) -> f32 {
        match self {
            Value::Float(f) => f,
            Value::Int(i) => i as f32,
            _ => panic!("expected float, got {:?}", self),
        }
    }
    pub fn as_double(self) -> f64 {
        match self {
            Value::Double(d) => d,
            Value::Long(l) => l as f64,
            _ => panic!("expected double, got {:?}", self),
        }
    }
    pub fn as_ref(self) -> Option<Ref> {
        match self {
            Value::Ref(r) => Some(r),
            _ => None,
        }
    }
    pub fn default_zero(desc: &str) -> Value {
        match desc.as_bytes().first() {
            Some(b'J') => Value::Long(0),
            Some(b'F') => Value::Float(0.0),
            Some(b'D') => Value::Double(0.0),
            Some(b'L') | Some(b'[') => Value::Null,
            _ => Value::Int(0),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Obj {
    Instance { class: u32, fields: Vec<Value> },
    ClassMirror(u32),
    ByteArray(Vec<i8>),
    BoolArray(Vec<u8>),
    CharArray(Vec<u16>),
    ShortArray(Vec<i16>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
    FloatArray(Vec<f32>),
    DoubleArray(Vec<f64>),
    RefArray { elems: Vec<Value>, elem_class: Option<u32> },
}

impl Obj {
    pub fn kind_char(&self) -> char {
        match self {
            Obj::ByteArray(_) => 'B',
            Obj::BoolArray(_) => 'Z',
            Obj::CharArray(_) => 'C',
            Obj::ShortArray(_) => 'S',
            Obj::IntArray(_) => 'I',
            Obj::LongArray(_) => 'J',
            Obj::FloatArray(_) => 'F',
            Obj::DoubleArray(_) => 'D',
            Obj::RefArray { .. } => 'L',
            _ => '?',
        }
    }
}

#[derive(Default)]
pub struct Heap {
    pub slots: Vec<Obj>,
}

impl Heap {
    pub fn alloc(&mut self, o: Obj) -> Ref {
        self.slots.push(o);
        let idx = (self.slots.len() - 1) as Ref;
        if std::env::var("GGAVA_HEAP").ok().as_deref() == Some("1") {
            let kind = match self.slots.get(idx as usize) {
                Some(Obj::Instance { class, .. }) => format!("inst(class_slot={})", class),
                Some(Obj::ClassMirror(c)) => format!("mirror({})", c),
                Some(Obj::RefArray { elems, .. }) => format!("refarr[{}]", elems.len()),
                Some(Obj::ByteArray(v)) => format!("byte[{}]", v.len()),
                Some(Obj::IntArray(v)) => format!("int[{}]", v.len()),
                Some(Obj::CharArray(v)) => format!("char[{}]", v.len()),
                _ => "other".to_string(),
            };
            eprintln!("[heap] ref={} {}", idx, kind);
        }
        idx
    }
    pub fn get(&self, r: Ref) -> Option<&Obj> {
        self.slots.get(r as usize)
    }
    pub fn get_mut(&mut self, r: Ref) -> Option<&mut Obj> {
        self.slots.get_mut(r as usize)
    }
}
