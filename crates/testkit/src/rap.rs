/// One entry of a class in a binary config.
pub enum Rap {
    /// Name, the class it inherits from (or empty), its entries.
    Class(&'static str, &'static str, Vec<Rap>),
    /// `class Name;`
    Extern(&'static str),
    Delete(&'static str),
    Set(&'static str, Val),
    /// `name[] += {...};`
    Append(&'static str, Vec<Val>),
}

pub enum Val {
    T(&'static str),
    F(f32),
    I(i32),
    A(Vec<Val>),
}

/// A binary config with these entries at its root.
pub fn rap(entries: &[Rap]) -> Vec<u8> {
    let mut out = b"\0raP".to_vec();
    out.extend([0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0]);
    body(&mut out, "", entries);
    out
}

fn body(out: &mut Vec<u8>, base: &str, entries: &[Rap]) {
    name(out, base);
    count(out, entries.len());
    let mut offsets = Vec::new();
    for e in entries {
        match e {
            Rap::Class(n, ..) => {
                out.push(0);
                name(out, n);
                offsets.push(out.len());
                out.extend([0; 4]);
            }
            Rap::Set(n, Val::A(list)) => {
                out.push(2);
                name(out, n);
                array(out, list);
            }
            Rap::Set(n, v) => {
                out.extend([1, kind(v)]);
                name(out, n);
                value(out, v);
            }
            Rap::Extern(n) => {
                out.push(3);
                name(out, n);
            }
            Rap::Delete(n) => {
                out.push(4);
                name(out, n);
            }
            Rap::Append(n, list) => {
                out.extend([5, 1, 0, 0, 0]);
                name(out, n);
                array(out, list);
            }
        }
    }
    let mut offsets = offsets.into_iter();
    for e in entries {
        if let Rap::Class(_, base, inner) = e {
            let at = offsets.next().unwrap();
            let start = u32::try_from(out.len()).unwrap().to_le_bytes();
            out[at..at + 4].copy_from_slice(&start);
            body(out, base, inner);
        }
    }
}

fn name(out: &mut Vec<u8>, text: &str) {
    out.extend(text.as_bytes());
    out.push(0);
}

fn count(out: &mut Vec<u8>, n: usize) {
    assert!(n < 128, "one byte is enough here");
    out.push(u8::try_from(n).unwrap());
}

fn kind(v: &Val) -> u8 {
    match v {
        Val::T(_) => 0,
        Val::F(_) => 1,
        Val::I(_) => 2,
        Val::A(_) => 3,
    }
}

fn value(out: &mut Vec<u8>, v: &Val) {
    match v {
        Val::T(t) => name(out, t),
        Val::F(f) => out.extend(f.to_le_bytes()),
        Val::I(i) => out.extend(i.to_le_bytes()),
        Val::A(list) => array(out, list),
    }
}

fn array(out: &mut Vec<u8>, list: &[Val]) {
    count(out, list.len());
    for v in list {
        out.push(kind(v));
        value(out, v);
    }
}
