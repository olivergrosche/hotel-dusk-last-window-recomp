//! Runs code of the game that was not translated, one instruction at a time.
//!
//! Last Window has functions that are encrypted in the ROM and decrypt each
//! other while the game runs, so nobody can translate them in advance. They are
//! executed here from the memory, as the console does it. The same happens with
//! a function that the translator has not found.
//! Meaning of the instructions: ARM Architecture Reference Manual (ARM DDI 0100I).

use crate::dispatch::native;
use crate::memory::{mem_read8, mem_read16, mem_read32, mem_write8, mem_write16, mem_write32};
use crate::cpu::{read_psr, user_register, write_psr};
use crate::system::{bios_call, cp15_read, cp15_write, tick};
use crate::{Cpu, Memory};
use std::cell::Cell;
use hd_arm::{AluOp, Cond, Half, Index, Instr, MsrSource, Offset, Op, Operand, Reg, SatOp, Shift, ShiftKind, Width, decode, decode_thumb};

const LR : usize = 14;
const PC : usize = 15;

/// Runs the function at `entry` until it returns to the address in LR, like a
/// translated one. Functions that it calls are run in their translation, if they
/// have one.
///
/// # Safety
/// As for `call_raw`.
pub unsafe fn run(cpu : *mut Cpu, mem : *mut Memory, entry : u32) {
    unsafe { run_until(cpu, mem, entry, (*cpu).r[LR]) }
}

/// Goes on at `pc` until the game comes to `back`.
///
/// # Safety
/// As for `call_raw`.
pub unsafe fn run_until(cpu : *mut Cpu, mem : *mut Memory, mut pc : u32, back : u32) {
    // The first instruction may be the start of a translated function
    if let Some(run) = native(unsafe { &*mem }, pc) {
        unsafe {
            run(cpu, mem);
            pc = (*cpu).r[PC];
        }
        if pc == back {
            return;
        }
    }
    loop {
        let next = unsafe { step(cpu, mem, pc) };
        let is_jump = next != pc.wrapping_add(if pc & 1 == 1 { 2 } else { 4 });
        pc = next;
        // A translated function comes back with the address where it goes on
        while is_jump && pc != back {
            let Some(run) = native(unsafe { &*mem }, pc) else { break };
            unsafe {
                run(cpu, mem);
                pc = (*cpu).r[PC];
            }
        }
        if is_jump && pc == back {
            unsafe { (*cpu).r[PC] = back };
            return;
        }
    }
}

fn holds(cpu : &Cpu, cond : Cond) -> bool {
    let [n, z, c, v] = [cpu.n, cpu.z, cpu.c, cpu.v].map(|flag| flag == 1);
    match cond {
        Cond::Eq => z,
        Cond::Ne => !z,
        Cond::Cs => c,
        Cond::Cc => !c,
        Cond::Mi => n,
        Cond::Pl => !n,
        Cond::Vs => v,
        Cond::Vc => !v,
        Cond::Hi => c && !z,
        Cond::Ls => !c || z,
        Cond::Ge => n == v,
        Cond::Lt => n != v,
        Cond::Gt => !z && n == v,
        Cond::Le => z || n != v,
        Cond::Al => true,
    }
}

/// The value after a shift, and the carry.
fn shift(cpu : &Cpu, value : u32, kind : ShiftKind, amount : u32, by_register : bool) -> (u32, u8) {
    let bit = |n : u32| (value >> n & 1) as u8;
    match (kind, amount) {
        (_, 0) => (value, cpu.c),
        (ShiftKind::Lsl, 1..=31) => (value << amount, bit(32 - amount)),
        (ShiftKind::Lsl, 32) => (0, bit(0)),
        (ShiftKind::Lsr, 1..=31) => (value >> amount, bit(amount - 1)),
        (ShiftKind::Lsr, 32) => (0, bit(31)),
        (ShiftKind::Lsl | ShiftKind::Lsr, _) => (0, 0),
        (ShiftKind::Asr, 1..=31) => ((value as i32 >> amount) as u32, bit(amount - 1)),
        (ShiftKind::Asr, _) => ((value as i32 >> 31) as u32, bit(31)),
        (ShiftKind::Ror, _) => {
            debug_assert!(by_register || amount < 32);
            (value.rotate_right(amount & 31), bit(amount.wrapping_sub(1) & 31))
        }
    }
}

fn shifted(cpu : &Cpu, reg : Reg, by : Shift, pc : u32) -> (u32, u8) {
    let value = read(cpu, reg, pc);
    match by {
        Shift::Imm(kind, amount) => shift(cpu, value, kind, amount as u32, false),
        Shift::Reg(kind, amount) => shift(cpu, value, kind, read(cpu, amount, pc) & 0xFF, true),
        Shift::Rrx => ((cpu.c as u32) << 31 | value >> 1, (value & 1) as u8),
    }
}

/// PC reads as `pc`, which lies ahead of the instruction.
fn read(cpu : &Cpu, reg : Reg, pc : u32) -> u32 {
    if reg.0 as usize == PC { pc } else { cpu.r[reg.0 as usize] }
}

fn set_nz(cpu : &mut Cpu, value : u32) {
    (cpu.n, cpu.z) = ((value >> 31) as u8, (value == 0) as u8);
}

fn add(cpu : &mut Cpu, a : u32, b : u32, carry : u32, set_flags : bool) -> u32 {
    let sum = a as u64 + b as u64 + carry as u64;
    let result = sum as u32;
    if set_flags {
        set_nz(cpu, result);
        (cpu.c, cpu.v) = ((sum >> 32) as u8, ((!(a ^ b) & (a ^ result)) >> 31) as u8);
    }
    result
}

/// Adds and notes in Q if the signed result does not fit.
fn add_q(cpu : &mut Cpu, a : u32, b : u32) -> u32 {
    cpu.q |= (a as i32).checked_add(b as i32).is_none() as u8;
    a.wrapping_add(b)
}

fn saturated(cpu : &mut Cpu, value : i64) -> i32 {
    let result = value.clamp(i32::MIN as i64, i32::MAX as i64);
    cpu.q |= (result != value) as u8;
    result as i32
}

fn half(value : u32, half : Half) -> i32 {
    match half {
        Half::Bottom => value as i16 as i32,
        Half::Top => (value >> 16) as i16 as i32,
    }
}

/// Decodes an instruction, or remembers it: the films run through the same loops
/// millions of times. The word is a part of the key, since code can change.
fn known(at : u32, word : u32) -> Option<Instr> {
    const SIZE : usize = 1 << 13;
    type Entry = Cell<(u32, u32, Option<Instr>)>;
    thread_local! {
        static KNOWN : Box<[Entry]> = (0..SIZE).map(|_| Cell::new((u32::MAX, 0, None))).collect();
    }
    KNOWN.with(|known| {
        let entry = &known[at as usize / 2 % SIZE];
        let (address, old, instr) = entry.get();
        if (address, old) == (at, word) {
            return instr;
        }
        // The decoder knows no Thumb branches: the game has none
        let instr = if at & 1 == 1 { decode_thumb(word as u16) } else { decode(at, word) };
        entry.set((at, word, instr));
        instr
    })
}

/// Runs one instruction and returns the address of the next one, odd for Thumb.
unsafe fn step(cpu_ : *mut Cpu, mem : *mut Memory, at : u32) -> u32 {
    let thumb = at & 1 == 1;
    let addr = at & !1;
    let size = if thumb { 2 } else { 4 };
    let following = at.wrapping_add(size);
    unsafe {
        (*cpu_).budget -= 1;
        if (*cpu_).budget < 0 {
            tick(cpu_, mem);
        }
    }
    let word = unsafe { if thumb { mem_read16(mem, addr) } else { mem_read32(mem, addr) } };
    let Some(Instr { cond, op }) = known(at, word) else { panic!("{addr:#010x}: {word:#010x} hiçbir komut değil") };
    // SAFETY: the game is stopped here, and the calls below that let other
    // threads run get the pointers while `cpu` is not used
    let cpu = unsafe { &mut *cpu_ };
    if !holds(cpu, cond) {
        return following;
    }
    let pc = addr.wrapping_add(2 * size);
    let mut next = following;
    // PC as a target: ARM code goes on at an even address, and the loads can
    // switch to Thumb
    macro_rules! set {
        ($reg:expr, $value:expr, $switches:expr) => {{
            let value = $value;
            match $reg.0 as usize {
                PC => next = if $switches { value } else { value & !3 },
                n => cpu.r[n] = value,
            }
        }};
    }
    match op {
        Op::Alu { op, set_flags, rd, rn, operand } => {
            let (b, carry) = match operand {
                Operand::Imm { value, rotate } => (value, if rotate == 0 { cpu.c } else { (value >> 31) as u8 }),
                Operand::Reg(rm, by @ Shift::Reg(..)) => shifted(cpu, rm, by, pc + 4),
                Operand::Reg(rm, by) => shifted(cpu, rm, by, pc),
            };
            let a = read(cpu, rn, if matches!(operand, Operand::Reg(_, Shift::Reg(..))) { pc + 4 } else { pc });
            let returns = set_flags && rd.0 as usize == PC && !op.is_compare();
            let flags = set_flags && !returns;
            let c = cpu.c as u32;
            let logical = match op {
                AluOp::And | AluOp::Tst => Some(a & b),
                AluOp::Eor | AluOp::Teq => Some(a ^ b),
                AluOp::Orr => Some(a | b),
                AluOp::Bic => Some(a & !b),
                AluOp::Mov => Some(b),
                AluOp::Mvn => Some(!b),
                _ => None,
            };
            let result = match (logical, op) {
                (Some(result), _) => {
                    if flags {
                        set_nz(cpu, result);
                        cpu.c = carry;
                    }
                    result
                }
                (_, AluOp::Add | AluOp::Cmn) => add(cpu, a, b, 0, flags),
                (_, AluOp::Adc) => add(cpu, a, b, c, flags),
                (_, AluOp::Sub | AluOp::Cmp) => add(cpu, a, !b, 1, flags),
                (_, AluOp::Sbc) => add(cpu, a, !b, c, flags),
                (_, AluOp::Rsb) => add(cpu, b, !a, 1, flags),
                (_, _) => add(cpu, b, !a, c, flags),
            };
            if !op.is_compare() {
                set!(rd, result, false);
            }
            if returns {
                // The end of an exception
                let old = *cpu.spsr();
                cpu.set_cpsr(old);
                next = result | old >> 5 & 1;
            }
        }
        Op::Mul { set_flags, rd, rm, rs, acc } => {
            let result = cpu.r[rm.0 as usize].wrapping_mul(cpu.r[rs.0 as usize]).wrapping_add(acc.map_or(0, |rn| cpu.r[rn.0 as usize]));
            if set_flags {
                set_nz(cpu, result);
            }
            cpu.r[rd.0 as usize] = result;
        }
        Op::MulLong { signed, accumulate, set_flags, lo, hi, rm, rs } => {
            let [a, b, lo_, hi_] = [rm, rs, lo, hi].map(|reg| cpu.r[reg.0 as usize]);
            let product = if signed { (a as i32 as i64 * b as i32 as i64) as u64 } else { a as u64 * b as u64 };
            let result = if accumulate { product.wrapping_add((hi_ as u64) << 32 | lo_ as u64) } else { product };
            if set_flags {
                (cpu.n, cpu.z) = ((result >> 63) as u8, (result == 0) as u8);
            }
            (cpu.r[lo.0 as usize], cpu.r[hi.0 as usize]) = (result as u32, (result >> 32) as u32);
        }
        Op::MulHalf { rd, rm, x, rs, y, acc } => {
            let product = (half(cpu.r[rm.0 as usize], x) * half(cpu.r[rs.0 as usize], y)) as u32;
            cpu.r[rd.0 as usize] = match acc {
                Some(rn) => add_q(cpu, product, cpu.r[rn.0 as usize]),
                None => product,
            };
        }
        Op::MulWordHalf { rd, rm, rs, y, acc } => {
            let product = (cpu.r[rm.0 as usize] as i32 as i64 * half(cpu.r[rs.0 as usize], y) as i64 >> 16) as u32;
            cpu.r[rd.0 as usize] = match acc {
                Some(rn) => add_q(cpu, product, cpu.r[rn.0 as usize]),
                None => product,
            };
        }
        Op::MulHalfLong { lo, hi, rm, x, rs, y } => {
            let product = half(cpu.r[rm.0 as usize], x) as i64 * half(cpu.r[rs.0 as usize], y) as i64;
            let sum = ((cpu.r[hi.0 as usize] as u64) << 32 | cpu.r[lo.0 as usize] as u64).wrapping_add(product as u64);
            (cpu.r[lo.0 as usize], cpu.r[hi.0 as usize]) = (sum as u32, (sum >> 32) as u32);
        }
        Op::Saturating { op, rd, rm, rn } => {
            let (a, b) = (cpu.r[rm.0 as usize] as i32 as i64, cpu.r[rn.0 as usize] as i32 as i64);
            let b = if matches!(op, SatOp::DoubleAdd | SatOp::DoubleSub) { saturated(cpu, 2 * b) as i64 } else { b };
            let sum = if matches!(op, SatOp::Add | SatOp::DoubleAdd) { a + b } else { a - b };
            cpu.r[rd.0 as usize] = saturated(cpu, sum) as u32;
        }
        Op::Clz { rd, rm } => cpu.r[rd.0 as usize] = cpu.r[rm.0 as usize].leading_zeros(),
        Op::Load { width, rd, addr : from, .. } | Op::Store { width, rd, addr : from, .. } => {
            let base = read(cpu, from.base, if thumb { pc & !3 } else { pc });
            let offset = match from.offset {
                Offset::Imm(value) => value as u32,
                Offset::Reg(rm, by) => shifted(cpu, rm, by, pc).0,
            };
            let moved = if from.add { base.wrapping_add(offset) } else { base.wrapping_sub(offset) };
            let at = if from.index == Index::Post { base } else { moved };
            if matches!(op, Op::Load { .. }) {
                // The loaded value wins if rd is also the base
                if from.index != Index::Offset {
                    cpu.r[from.base.0 as usize] = moved;
                }
                let value = unsafe {
                    match width {
                        Width::Word | Width::Double => mem_read32(mem, at & !3).rotate_right((at & 3) * 8),
                        Width::Byte => mem_read8(mem, at),
                        Width::Half => mem_read16(mem, at & !1),
                        Width::SignedByte => mem_read8(mem, at) as i8 as u32,
                        Width::SignedHalf => mem_read16(mem, at & !1) as i16 as u32,
                    }
                };
                set!(rd, value, true);
                if width == Width::Double {
                    set!(Reg(rd.0 + 1), unsafe { mem_read32(mem, (at & !3) + 4) }, true);
                }
            } else {
                let value = read(cpu, rd, pc + 4);
                unsafe {
                    match width {
                        Width::Word => mem_write32(mem, at & !3, value),
                        Width::Double => {
                            mem_write32(mem, at & !3, value);
                            mem_write32(mem, (at & !3) + 4, read(cpu, Reg(rd.0 + 1), pc + 4));
                        }
                        Width::Byte | Width::SignedByte => mem_write8(mem, at, value),
                        Width::Half | Width::SignedHalf => mem_write16(mem, at & !1, value),
                    }
                }
                if from.index != Index::Offset {
                    cpu.r[from.base.0 as usize] = moved;
                }
            }
        }
        Op::Block { load, base, regs, add, before, writeback, user } => {
            let start = cpu.r[base.0 as usize];
            let size = regs.count_ones() * 4;
            let mut at = if add { start } else { start.wrapping_sub(size) };
            let moved = if add { start.wrapping_add(size) } else { at };
            if add == before {
                at = at.wrapping_add(4);
            }
            let has_pc = regs >> PC & 1 == 1;
            // With PC in the list, `^` means the end of an exception instead
            let user = user && !(load && has_pc);
            let ends = matches!(op, Op::Block { user : true, .. }) && !user;
            if load && writeback {
                cpu.r[base.0 as usize] = moved;
            }
            for n in (0..16).filter(|n| regs >> n & 1 == 1) {
                let place = match n {
                    13 | 14 if user => unsafe { user_register(cpu, n as u32) },
                    n => &raw mut cpu.r[n],
                };
                unsafe {
                    if load {
                        let value = mem_read32(mem, at & !3);
                        if n == PC { next = value } else { *place = value }
                    } else {
                        mem_write32(mem, at & !3, if n == PC { pc + 4 } else { *place });
                    }
                }
                at = at.wrapping_add(4);
            }
            if !load && writeback {
                cpu.r[base.0 as usize] = moved;
            }
            if ends {
                let old = *cpu.spsr();
                cpu.set_cpsr(old);
            }
        }
        Op::Swap { byte, rd, rm, rn } => {
            let (at, new) = (cpu.r[rn.0 as usize], cpu.r[rm.0 as usize]);
            cpu.r[rd.0 as usize] = unsafe {
                if byte {
                    let old = mem_read8(mem, at);
                    mem_write8(mem, at, new);
                    old
                } else {
                    let old = mem_read32(mem, at & !3).rotate_right((at & 3) * 8);
                    mem_write32(mem, at & !3, new);
                    old
                }
            };
        }
        Op::Branch { link, target } => {
            if link {
                cpu.r[LR] = following;
            }
            next = target;
        }
        Op::BranchThumb { target } => {
            cpu.r[LR] = following;
            next = target | 1;
        }
        Op::BranchReg { link, rm } => {
            next = read(cpu, rm, pc);
            if link {
                cpu.r[LR] = following;
            }
        }
        Op::Mrs { spsr, rd } => cpu.r[rd.0 as usize] = unsafe { read_psr(cpu, spsr as u32) },
        Op::Msr { spsr, fields, source } => {
            let value = match source {
                MsrSource::Imm(value) => value,
                MsrSource::Reg(rm) => cpu.r[rm.0 as usize],
            };
            unsafe { write_psr(cpu, spsr as u32, fields as u32, value) };
        }
        Op::Coproc { load, cp : 15, rd, crn, crm, op2, .. } => unsafe {
            let [crn, crm, op2] = [crn, crm, op2].map(u32::from);
            if load {
                let value = cp15_read(mem, crn, crm, op2);
                set!(rd, value, false);
            } else {
                let value = cpu.r[rd.0 as usize];
                cp15_write(cpu_, mem, crn, crm, op2, value);
            }
        },
        Op::Preload { .. } => {}
        Op::Swi { comment } => unsafe { bios_call(cpu_, mem, if comment > 0xFF { comment >> 16 } else { comment }) },
        Op::Coproc { .. } | Op::Bkpt { .. } => panic!("{addr:#010x}: {word:#010x} desteklenmiyor"),
    }
    next
}
