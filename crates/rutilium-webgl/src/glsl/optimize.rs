//! Last pass over the instructions: removes what nobody reads, joins
//! multiplications and additions, and gives the temporaries their final
//! registers.
//!
//! The fewer registers, the more of them stay in the processor's cache: one
//! takes 256 bytes.

use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet};

use super::codegen::STATIC;
use crate::vm::{Code, Inst, Op};

/// How far back a value is looked for.
const WINDOW: usize = 48;

/// Calls `visit` on each register that `inst` reads.
fn reads(code: &Code, inst: &Inst, visit: &mut dyn FnMut(u32)) {
    if inst.op == Op::Texture {
        let mut read = code.textures[inst.a as usize];
        read.visit_reads(&mut |r| visit(*r));
        return;
    }
    for r in [inst.a, inst.b, inst.c].iter().take(inst.op.operands()) {
        visit(*r);
    }
    if inst.op == Op::LoadReg {
        visit(inst.b);
    }
}

fn is_control(op: Op) -> bool {
    !op.writes() && !matches!(op, Op::StoreReg | Op::Texture)
}

struct Pass<'a> {
    code: &'a mut Code,
    /// First register of the group of each temporary that is in one.
    groups: HashMap<u32, u32>,
    kept: &'a HashSet<u32>,
    removed: Vec<bool>,
}

impl Pass<'_> {
    /// What is allocated as a whole: a register, or its group.
    fn unit(&self, register: u32) -> u32 {
        self.groups.get(&register).copied().unwrap_or(register)
    }

    fn uses(&self) -> HashMap<u32, u32> {
        let mut uses = HashMap::new();
        let preamble = self.code.preamble.iter();
        let body = self.code.body.iter().zip(&self.removed);
        for inst in preamble.chain(body.filter(|(_, r)| !**r).map(|(i, _)| i)) {
            reads(self.code, inst, &mut |r| {
                *uses.entry(self.unit(r)).or_insert(0) += 1;
            });
        }
        uses
    }

    fn remove_unread(&mut self) {
        // Registers read or kept as an array keep all of its writes.
        let arrays: HashSet<u32> = self
            .code
            .body
            .iter()
            .filter(|i| i.op == Op::LoadReg)
            .flat_map(|i| i.b..i.b + i.c)
            .collect();
        let mut uses = self.uses();
        loop {
            let mut changed = false;
            for at in (0..self.code.body.len()).rev() {
                let inst = self.code.body[at];
                if self.removed[at] || is_control(inst.op) {
                    continue;
                }
                let read = |r: u32| {
                    uses.get(&self.unit(r)).is_some_and(|n| *n > 0)
                        || self.kept.contains(&r)
                        || arrays.contains(&r)
                };
                let needed = match inst.op {
                    Op::Texture => self.code.textures[inst.a as usize]
                        .dst
                        .iter()
                        .any(|r| read(*r)),
                    Op::StoreReg => (inst.dst..inst.dst + inst.c).any(read),
                    _ => read(inst.dst),
                };
                if needed {
                    continue;
                }
                self.removed[at] = true;
                changed = true;
                let mut freed = Vec::new();
                reads(self.code, &inst, &mut |r| freed.push(r));
                for r in freed {
                    if let Some(n) = uses.get_mut(&self.unit(r)) {
                        *n -= 1;
                    }
                }
            }
            if !changed {
                return;
            }
        }
    }

    /// Instruction that gives `register` its value just before `at`, if
    /// nothing in between can matter.
    fn definition(&self, register: u32, at: usize) -> Option<usize> {
        for before in (at.saturating_sub(WINDOW)..at).rev() {
            if self.removed[before] {
                continue;
            }
            let inst = self.code.body[before];
            if is_control(inst.op) {
                return None;
            }
            if inst.op.writes() && inst.dst == register {
                return Some(before);
            }
        }
        None
    }

    /// Is `register` written (or read, if `read`) between the two?
    fn touched(&self, register: u32, from: usize, to: usize, read: bool) -> bool {
        let unit = self.unit(register);
        (from + 1..to).any(|at| {
            let inst = &self.code.body[at];
            if self.removed[at] {
                return false;
            }
            let writes = match inst.op {
                Op::Texture => self.code.textures[inst.a as usize].dst.contains(&register),
                Op::StoreReg => {
                    self.unit(inst.dst) == unit || (inst.dst..inst.dst + inst.c).contains(&register)
                }
                op => op.writes() && inst.dst == register,
            };
            let mut seen = false;
            if read {
                reads(self.code, inst, &mut |r| seen |= self.unit(r) == unit);
                seen |= inst.op == Op::LoadReg && (inst.b..inst.b + inst.c).contains(&register);
            }
            writes || seen
        })
    }

    /// A temporary written once and read once.
    fn join(&mut self) {
        let uses = self.uses();
        let mut writes: HashMap<u32, u32> = HashMap::new();
        for inst in &self.code.body {
            if inst.op.writes() {
                *writes.entry(inst.dst).or_insert(0) += 1;
            }
        }
        let single = |p: &Self, r: u32| {
            r & STATIC == 0
                && !p.groups.contains_key(&r)
                && uses.get(&r) == Some(&1)
                && writes.get(&r) == Some(&1)
        };
        for at in 0..self.code.body.len() {
            let inst = self.code.body[at];
            if self.removed[at] {
                continue;
            }
            match inst.op {
                // `t = a * b; d = t + c` is `d = a * b + c`.
                Op::Add => {
                    for (product, other) in [(inst.a, inst.b), (inst.b, inst.a)] {
                        let found = single(self, product)
                            .then(|| self.definition(product, at))
                            .flatten();
                        let Some(from) = found else { continue };
                        let mul = self.code.body[from];
                        if mul.op != Op::Mul
                            || self.touched(mul.a, from, at, false)
                            || self.touched(mul.b, from, at, false)
                        {
                            continue;
                        }
                        self.removed[from] = true;
                        self.code.body[at] = Inst {
                            op: Op::Mad,
                            dst: inst.dst,
                            a: mul.a,
                            b: mul.b,
                            c: other,
                        };
                        break;
                    }
                }
                // `t = …; v = t` is `v = …`.
                Op::Mov if single(self, inst.a) => {
                    if let Some(from) = self.definition(inst.a, at)
                        && self.code.body[from].op != Op::MovMasked
                        && !self.touched(inst.dst, from, at, true)
                    {
                        self.code.body[from].dst = inst.dst;
                        self.removed[at] = true;
                    }
                }
                _ => {}
            }
        }
    }

    /// Drops the removed instructions.
    fn compact(&mut self) {
        let mut target = Vec::with_capacity(self.removed.len() + 1);
        let mut kept = 0u32;
        for removed in &self.removed {
            target.push(kept);
            kept += u32::from(!removed);
        }
        target.push(kept);
        let mut removed = self.removed.iter();
        self.code
            .body
            .retain(|_| !removed.next().is_some_and(|r| *r));
        for inst in &mut self.code.body {
            if is_control(inst.op) && inst.b != 0 {
                inst.b = target.get(inst.b as usize).copied().unwrap_or(kept);
            }
        }
        self.removed = vec![false; self.code.body.len()];
    }

    /// First and last instruction that touch each unit.
    fn intervals(&self) -> BTreeMap<u32, (usize, usize)> {
        let mut out: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
        for (at, inst) in self.code.body.iter().enumerate() {
            let mut touch = |r: u32| {
                if r & STATIC == 0 {
                    out.entry(self.unit(r)).or_insert((at, at)).1 = at;
                }
            };
            reads(self.code, inst, &mut touch);
            if inst.op == Op::Texture {
                let read = &self.code.textures[inst.a as usize];
                read.dst.iter().for_each(|r| touch(*r));
            } else if inst.op.writes() || inst.op == Op::StoreReg {
                touch(inst.dst);
            }
        }
        // What lives when a loop starts lives until it ends. Inner loops
        // come first.
        for (end, inst) in self.code.body.iter().enumerate() {
            if inst.op == Op::LoopBack {
                let start = inst.b as usize;
                for (first, last) in out.values_mut() {
                    if *first < start && *last >= start && *last < end {
                        *last = end;
                    }
                }
            }
        }
        out
    }

    fn allocate(&mut self, sizes: &BTreeMap<u32, u32>, statics: u32) {
        let mut order: Vec<(usize, usize, u32)> = self
            .intervals()
            .into_iter()
            .map(|(unit, (first, last))| (first, last, unit))
            .collect();
        order.sort_unstable();
        let mut free: BTreeSet<u32> = BTreeSet::new();
        let mut next = statics;
        // Units in use, the first to end on top.
        let mut active: BinaryHeap<(std::cmp::Reverse<usize>, u32, u32)> = BinaryHeap::new();
        let mut place: HashMap<u32, u32> = HashMap::new();
        for (first, last, unit) in order {
            while let Some((std::cmp::Reverse(end), register, size)) = active.peek().copied() {
                if end >= first {
                    break;
                }
                active.pop();
                free.extend(register..register + size);
            }
            let size = sizes.get(&unit).copied().unwrap_or(1);
            let register = if size == 1 {
                free.pop_first()
            } else {
                let fits = free
                    .iter()
                    .copied()
                    .find(|r| (*r..*r + size).all(|r| free.contains(&r)));
                if let Some(register) = fits {
                    (register..register + size).for_each(|r| {
                        free.remove(&r);
                    });
                }
                fits
            };
            let register = register.unwrap_or_else(|| {
                next += size;
                next - size
            });
            active.push((std::cmp::Reverse(last), register, size));
            place.insert(unit, register);
        }
        self.code.registers = next;

        let groups = &self.groups;
        let rename = |r: &mut u32| {
            if *r & STATIC != 0 {
                *r &= !STATIC;
                return;
            }
            let unit = groups.get(r).copied().unwrap_or(*r);
            // A component nobody reads, of a result that is read.
            *r = place.get(&unit).map_or(0, |at| at + (*r - unit));
        };
        for inst in self.code.preamble.iter_mut().chain(&mut self.code.body) {
            if inst.op == Op::Texture {
                let read = &mut self.code.textures[inst.a as usize];
                read.visit_reads(&mut |r| rename(r));
                read.dst.iter_mut().for_each(rename);
                continue;
            }
            let count = inst.op.operands();
            let operands = [&mut inst.a, &mut inst.b, &mut inst.c];
            operands.into_iter().take(count).for_each(rename);
            if inst.op == Op::LoadReg {
                rename(&mut inst.b);
            }
            if inst.op.writes() || inst.op == Op::StoreReg {
                rename(&mut inst.dst);
            }
        }
        let code = &mut *self.code;
        code.constants
            .iter_mut()
            .chain(&mut code.uniforms)
            .for_each(|(r, _)| rename(r));
        code.zeroed.iter_mut().for_each(rename);
    }
}

/// Optimizes `code`. `groups` are the temporaries to keep side by side,
/// `kept` the registers read after the run, `statics` the number of
/// registers that already have their place.
pub(crate) fn run(code: &mut Code, sizes: &BTreeMap<u32, u32>, kept: &HashSet<u32>, statics: u32) {
    let groups = sizes
        .iter()
        .flat_map(|(first, size)| (*first..first + size).map(|r| (r, *first)))
        .collect();
    let removed = vec![false; code.body.len()];
    let mut pass = Pass {
        code,
        groups,
        kept,
        removed,
    };
    pass.remove_unread();
    pass.join();
    pass.compact();
    pass.allocate(sizes, statics);
}
