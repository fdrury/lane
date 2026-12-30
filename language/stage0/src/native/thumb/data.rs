//! The Cortex-M target's static memory: read-only data (kept in flash
//! after the code) and zeroed data (`.bss`, in RAM). Code names a piece of
//! either by a symbol, whose address is patched into its `movw`/`movt`
//! pair once the code's size, and so where the read-only data starts, is
//! known. Lane has no initialised `.data` of its own (module-level values
//! are set by the program's initialisation code, as `lane run` sets them),
//! but the reset handler copies it all the same, so the image keeps the
//! usual shape (`elf32.rs`).

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sect {
    Rodata,
    Bss,
}

#[derive(Default)]
pub struct Data {
    pub rodata: Vec<u8>,
    pub bss: u32,
    syms: Vec<(Sect, u32)>,
    strings: HashMap<Vec<u8>, u32>,
}

impl Data {
    pub fn rodata(&mut self, bytes: &[u8], align: usize) -> u32 {
        while self.rodata.len() % align != 0 {
            self.rodata.push(0);
        }
        let at = self.rodata.len() as u32;
        self.rodata.extend_from_slice(bytes);
        self.syms.push((Sect::Rodata, at));
        self.syms.len() as u32 - 1
    }

    /// Read-only bytes, shared with any other use of the same bytes.
    pub fn string(&mut self, bytes: &[u8]) -> u32 {
        if let Some(&s) = self.strings.get(bytes) {
            return s;
        }
        let s = self.rodata(bytes, 1);
        self.strings.insert(bytes.to_vec(), s);
        s
    }

    pub fn bss(&mut self, size: u32, align: u32) -> u32 {
        self.bss = self.bss.div_ceil(align) * align;
        let at = self.bss;
        self.bss += size;
        self.syms.push((Sect::Bss, at));
        self.syms.len() as u32 - 1
    }

    /// Where symbol `s` is, given where each section starts.
    pub fn address(&self, s: u32, rodata_base: u32, bss_base: u32) -> u32 {
        let (sect, at) = self.syms[s as usize];
        match sect {
            Sect::Rodata => rodata_base + at,
            Sect::Bss => bss_base + at,
        }
    }
}
