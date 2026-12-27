//! Binary config files, read into one tree of classes.

use std::collections::HashMap;

use super::Value;

const MAGIC: &[u8] = b"\0raP";
/// Where the root class starts.
const ROOT_AT: usize = 16;
/// How deep classes and lists may be nested.
const MAX_DEPTH: usize = 64;
/// How far a look-up follows classes that inherit from each other.
const MAX_CHAIN: usize = 64;
/// How many classes one look-up may touch while it searches for those inherited from.
const MAX_STEPS: usize = 4096;
/// How often on average the bytes of a file may be read.
const MAX_SHARED: usize = 4;

/// One class. Keys are in lower case.
#[derive(Debug, Default)]
pub struct Node {
    pub name: String,
    /// The class around it.
    outer: Option<usize>,
    /// The name of the class it inherits from.
    base: Option<String>,
    /// Each value with the number of the file that gave it, see [`Tree::merge`].
    pub values: HashMap<String, (Value, usize)>,
    /// What `+=` adds to lists this class inherits, until [`Tree::join_lists`].
    added: HashMap<String, (Vec<Value>, usize)>,
    pub classes: HashMap<String, usize>,
    /// The keys of `classes` in the order of their definition.
    pub order: Vec<String>,
    /// The files that define this class or say what it inherits from, see [`Tree::merge`].
    pub makers: Vec<usize>,
    /// The files that delete a class inside this one.
    pub removers: Vec<usize>,
}

impl Node {
    fn set(&mut self, key: String, value: Value, file: usize) {
        self.added.remove(&key);
        self.values.insert(key, (value, file));
    }
}

/// Classes by number. A deleted class keeps its number, but nothing leads to it.
#[derive(Debug)]
pub struct Tree(Vec<Node>);

impl Default for Tree {
    fn default() -> Self {
        Self(vec![Node::default()])
    }
}

impl Tree {
    pub const ROOT: usize = 0;

    pub fn node(&self, id: usize) -> &Node {
        &self.0[id]
    }

    /// The class `name` inside `outer`, made when it is not there yet.
    fn class_in(&mut self, outer: usize, name: &str) -> usize {
        let key = name.to_lowercase();
        if let Some(&id) = self.0[outer].classes.get(&key) {
            return id;
        }
        let id = self.0.len();
        self.0.push(Node {
            name: name.to_owned(),
            outer: Some(outer),
            ..Node::default()
        });
        self.0[outer].order.push(key.clone());
        self.0[outer].classes.insert(key, id);
        id
    }

    /// The class that `id` inherits from. Gives up when `steps` classes have been looked at:
    /// nested classes with unknown bases would double the work at every level.
    fn base(&self, id: usize, steps: &mut usize) -> Option<usize> {
        let node = self.node(id);
        let name = node.base.as_ref()?.to_lowercase();
        self.find(node.outer?, &name, id, steps)
    }

    /// The class `name` as seen from inside `scope`: there, in what `scope` inherits, or
    /// further out. Never `not` itself, since `class A: A` means an outer one.
    fn find(&self, scope: usize, name: &str, not: usize, steps: &mut usize) -> Option<usize> {
        *steps = steps.checked_sub(1)?;
        let node = self.node(scope);
        match node.classes.get(name) {
            Some(&id) if id != not => Some(id),
            _ => {
                let next = self.base(scope, steps).or(node.outer)?;
                self.find(next, name, not, steps)
            }
        }
    }

    /// Merges the file number `file` into the tree; `None` when it is damaged, with a part of it
    /// merged.
    pub fn merge(&mut self, bytes: &[u8], file: usize) -> Option<()> {
        if !bytes.starts_with(MAGIC) {
            return None;
        }
        let mut reader = Reader {
            bytes,
            file,
            at: ROOT_AT,
            // Every byte is read once, unless classes share a body.
            budget: bytes.len().saturating_mul(MAX_SHARED),
        };
        self.body(&mut reader, ROOT_AT, Self::ROOT, 0)
    }

    /// Puts the lists made with `+=` together with those they add to, when all is merged.
    pub fn join_lists(&mut self) {
        let mut joined = Vec::new();
        for (id, node) in self.0.iter().enumerate() {
            for (key, (_, file)) in &node.added {
                let list = Value::Array(self.whole_list(id, key));
                joined.push((id, key.clone(), list, *file));
            }
        }
        for (id, key, list, file) in joined {
            self.0[id].set(key, list, file);
        }
    }

    /// The list `key` of a class with all that `+=` adds on the way to it.
    fn whole_list(&self, id: usize, key: &str) -> Vec<Value> {
        let mut parts = Vec::new();
        for id in self.chain(id) {
            let node = self.node(id);
            parts.extend(node.added.get(key).map(|(list, _)| list));
            if let Some((value, _)) = node.values.get(key) {
                if let Value::Array(list) = value {
                    parts.push(list);
                }
                break;
            }
        }
        parts.into_iter().rev().flatten().cloned().collect()
    }

    /// A class and those it inherits from, nearest first.
    pub fn chain(&self, id: usize) -> Vec<usize> {
        let mut ids = vec![id];
        let mut steps = MAX_STEPS;
        while let Some(next) = ids.last().and_then(|&id| self.base(id, &mut steps)) {
            if ids.len() >= MAX_CHAIN || ids.contains(&next) {
                break;
            }
            ids.push(next);
        }
        ids
    }

    /// Reads the class body at `at` into the class `id`.
    fn body(&mut self, r: &mut Reader<'_>, at: usize, id: usize, depth: usize) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        let back = std::mem::replace(&mut r.at, at);
        let base = r.text()?;
        let node = &mut self.0[id];
        let old = node.base.as_deref().unwrap_or_default();
        let is_new = !base.is_empty() && !base.eq_ignore_ascii_case(old);
        if is_new || node.makers.is_empty() {
            node.makers.push(r.file);
        }
        if !base.is_empty() {
            node.base = Some(base);
        }
        for _ in 0..r.count()? {
            match r.byte()? {
                0 => {
                    let name = r.text()?;
                    let at = usize::try_from(r.number()?).ok()?;
                    let class = self.class_in(id, &name);
                    self.body(r, at, class, depth + 1)?;
                }
                1 => {
                    let kind = r.byte()?;
                    let key = r.text()?.to_lowercase();
                    let value = r.value(kind, 0)?;
                    self.0[id].set(key, value, r.file);
                }
                2 => {
                    let key = r.text()?.to_lowercase();
                    let list = r.list(0)?;
                    self.0[id].set(key, Value::Array(list), r.file);
                }
                3 => {
                    let name = r.text()?;
                    self.class_in(id, &name);
                }
                4 => {
                    let key = r.text()?.to_lowercase();
                    let node = &mut self.0[id];
                    if node.classes.remove(&key).is_some() {
                        node.removers.push(r.file);
                    }
                    node.order.retain(|k| *k != key);
                }
                5 => {
                    let _flags = r.number()?;
                    let key = r.text()?.to_lowercase();
                    let mut more = r.list(0)?;
                    let node = &mut self.0[id];
                    let (list, file) =
                        if let Some((Value::Array(list), file)) = node.values.get_mut(&key) {
                            (list, file)
                        } else {
                            let (list, file) = node.added.entry(key).or_default();
                            (list, file)
                        };
                    list.append(&mut more);
                    *file = r.file;
                }
                _ => return None,
            }
        }
        r.at = back;
        Some(())
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    /// The number of the file.
    file: usize,
    at: usize,
    /// How many more bytes may be read.
    budget: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let taken = self.bytes.get(self.at..)?.get(..n)?;
        self.budget = self.budget.checked_sub(n)?;
        self.at += n;
        Some(taken)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn byte(&mut self) -> Option<u8> {
        self.array().map(|[b]| b)
    }

    fn number(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    /// A count: seven bits a byte, the lowest first.
    fn count(&mut self) -> Option<usize> {
        let mut n = 0_usize;
        for shift in (0..28).step_by(7) {
            let b = self.byte()?;
            n |= usize::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    }

    /// A text up to its closing 0.
    fn text(&mut self) -> Option<String> {
        let rest = self.bytes.get(self.at..)?;
        let end = rest.iter().position(|&b| b == 0)?;
        let text = self.take(end)?;
        self.at += 1;
        Some(String::from_utf8_lossy(text).into_owned())
    }

    fn value(&mut self, kind: u8, depth: usize) -> Option<Value> {
        #[expect(
            clippy::cast_precision_loss,
            reason = "the game's numbers are single precision too"
        )]
        Some(match kind {
            0 | 4 => Value::Text(self.text()?),
            1 => Value::Number(self.array().map(f32::from_le_bytes)?),
            2 => Value::Number(self.array().map(i32::from_le_bytes)? as f32),
            3 => Value::Array(self.list(depth + 1)?),
            6 => Value::Number(self.array().map(i64::from_le_bytes)? as f32),
            _ => return None,
        })
    }

    fn list(&mut self, depth: usize) -> Option<Vec<Value>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let n = self.count()?;
        let mut list = Vec::new();
        for _ in 0..n {
            let kind = self.byte()?;
            list.push(self.value(kind, depth)?);
        }
        Some(list)
    }
}
