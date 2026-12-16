//! A JS `Map`: iteration in insertion order, `set` on a present key keeps its place, `delete` then `set` moves it to the end. The registries
//! iterate their entries in this order (which block a cleanup takes first, which entry the size cap drops), so the order is part of parity.

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasherDefault, Hash, Hasher};

/// The hash of the key index (TASK-20261214-098, docs/proposed/sim-real/unit-host-cpu.md): std's SipHash of `String` keys (the job's 'x,y,z'
/// keys among them, through this map and others) was about 7 % of the host's cpu on the main storage. The index is only looked up, never
/// iterated (the order is `order`'s), so the hash decides nothing but speed. Eight bytes per round; deterministic.
#[derive(Default, Clone, Copy)]
pub struct KeyHash(u64);

impl KeyHash {
    #[inline]
    fn add(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

impl Hasher for KeyHash {
    #[inline]
    fn finish(&self) -> u64 {
        // the product's high bits depend on the whole key; the table indexes by the low bits
        self.0.rotate_left(26)
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (words, r) = bytes.as_chunks::<8>();
        for w in words {
            self.add(u64::from_le_bytes(*w));
        }
        if !r.is_empty() {
            let mut a = [0u8; 8];
            a[..r.len()].copy_from_slice(r);
            self.add(u64::from_le_bytes(a) ^ ((r.len() as u64) << 59));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(i as u64 | 0x100);
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(i as u64);
    }
    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.add(i as u32 as u64);
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }
}

#[derive(Clone, Debug)]
pub struct OrdMap<K: Eq + Hash + Clone, V> {
    at: HashMap<K, u64, BuildHasherDefault<KeyHash>>,
    order: BTreeMap<u64, (K, V)>,
    seq: u64,
}

impl<K: Eq + Hash + Clone, V> Default for OrdMap<K, V> {
    fn default() -> Self {
        OrdMap {
            at: HashMap::default(),
            order: BTreeMap::new(),
            seq: 0,
        }
    }
}

impl<K: Eq + Hash + Clone, V> OrdMap<K, V> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.at.len()
    }
    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }
    pub fn get(&self, k: &K) -> Option<&V> {
        self.order.get(self.at.get(k)?).map(|e| &e.1)
    }
    pub fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        let s = *self.at.get(k)?;
        self.order.get_mut(&s).map(|e| &mut e.1)
    }
    pub fn has(&self, k: &K) -> bool {
        self.at.contains_key(k)
    }
    /// `map.set(k, v)`.
    pub fn set(&mut self, k: K, v: V) {
        match self.at.get(&k) {
            Some(s) => {
                if let Some(e) = self.order.get_mut(s) {
                    e.1 = v;
                }
            }
            None => {
                self.seq += 1;
                self.at.insert(k.clone(), self.seq);
                self.order.insert(self.seq, (k, v));
            }
        }
    }
    /// `map.delete(k)`: the value when it was there.
    pub fn delete(&mut self, k: &K) -> Option<V> {
        let s = self.at.remove(k)?;
        self.order.remove(&s).map(|e| e.1)
    }
    /// The first key (`map.keys().next().value`).
    pub fn first_key(&self) -> Option<&K> {
        self.order.values().next().map(|e| &e.0)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.order.values().map(|e| (&e.0, &e.1))
    }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.order.values_mut().map(|e| (&e.0, &mut e.1))
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.order.values().map(|e| &e.1)
    }
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.order.values().map(|e| &e.0)
    }
    pub fn clear(&mut self) {
        self.at.clear();
        self.order.clear();
    }
}

/// A JS object used as a counter map (`o[k] = (o[k] || 0) + n`): keys in first-assignment order (names are never array indexes here).
pub type Counts = Vec<(String, f64)>;

/// `o[k] = (o[k] || 0) + n`.
pub fn bump(o: &mut Counts, k: &str, n: f64) {
    match o.iter_mut().find(|e| e.0 == k) {
        Some(e) => e.1 += n,
        None => o.push((k.to_string(), n)),
    }
}
