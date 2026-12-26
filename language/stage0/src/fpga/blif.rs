//! A gate-level simulator of the BLIF netlist Yosys writes after
//! synthesis (tests only): so the differential tests check the circuit
//! as synthesized, gate by gate, not only the Verilog it came from.
//!
//! It reads `.inputs`, `.outputs`, `.names` (a cover: the rows that give
//! the output, or its complement) and `.latch` (a D flip-flop on the
//! rising edge, starting at 0), which is all `synth; dffunmap;
//! write_blif` produces.

use std::collections::HashMap;

struct Gate {
    inputs: Vec<usize>,
    output: usize,
    /// Each row: the inputs' pattern (`Some(bit)` or `None` for `-`).
    rows: Vec<Vec<Option<bool>>>,
    /// The value the rows give (`1`), or `false` for a cover of 0s.
    on: bool,
}

pub struct Sim {
    nets: HashMap<String, usize>,
    values: Vec<bool>,
    gates: Vec<Gate>,
    latches: Vec<(usize, usize)>,
    order: Vec<usize>,
}

impl Sim {
    pub fn parse(text: &str) -> Result<Sim, String> {
        // Join continued lines and drop comments.
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("");
            if let Some(stripped) = line.strip_suffix('\\') {
                cur.push_str(stripped);
                cur.push(' ');
                continue;
            }
            cur.push_str(line);
            if !cur.trim().is_empty() {
                lines.push(cur.trim().to_string());
            }
            cur = String::new();
        }
        let mut sim = Sim {
            nets: HashMap::new(),
            values: Vec::new(),
            gates: Vec::new(),
            latches: Vec::new(),
            order: Vec::new(),
        };
        let mut k = 0;
        let mut models = 0;
        while k < lines.len() {
            let words: Vec<&str> = lines[k].split_whitespace().collect();
            k += 1;
            match words[0] {
                ".model" => {
                    models += 1;
                    if models > 1 {
                        return Err("more than one model: flatten the design".to_string());
                    }
                }
                ".inputs" | ".outputs" => {
                    for w in &words[1..] {
                        sim.net(w);
                    }
                }
                ".names" => {
                    let nets: Vec<usize> = words[1..].iter().map(|w| sim.net(w)).collect();
                    let (output, inputs) = nets.split_last().ok_or(".names with no net")?;
                    let mut rows = Vec::new();
                    let mut on = true;
                    while k < lines.len() && !lines[k].starts_with('.') {
                        let parts: Vec<&str> = lines[k].split_whitespace().collect();
                        k += 1;
                        let (pattern, value) = if inputs.is_empty() {
                            ("", parts[0])
                        } else {
                            (parts[0], parts[1])
                        };
                        on = value == "1";
                        rows.push(
                            pattern
                                .chars()
                                .map(|c| match c {
                                    '0' => Some(false),
                                    '1' => Some(true),
                                    _ => None,
                                })
                                .collect(),
                        );
                    }
                    sim.gates.push(Gate {
                        inputs: inputs.to_vec(),
                        output: *output,
                        rows,
                        on,
                    });
                }
                ".latch" => {
                    let d = sim.net(words[1]);
                    let q = sim.net(words[2]);
                    if words.len() > 3 && !matches!(words[3], "re" | "2" | "0" | "3") {
                        return Err(format!("latch type {} is not simulated", words[3]));
                    }
                    sim.latches.push((d, q));
                }
                ".end" => {}
                other => return Err(format!("BLIF statement {other} is not simulated")),
            }
        }
        sim.order = sim.topological()?;
        Ok(sim)
    }

    fn net(&mut self, name: &str) -> usize {
        if let Some(n) = self.nets.get(name) {
            return *n;
        }
        let n = self.values.len();
        self.values.push(false);
        self.nets.insert(name.to_string(), n);
        n
    }

    fn topological(&self) -> Result<Vec<usize>, String> {
        let mut driver: HashMap<usize, usize> = HashMap::new();
        for (g, gate) in self.gates.iter().enumerate() {
            driver.insert(gate.output, g);
        }
        // 0: not visited, 1: in progress, 2: done.
        let mut state = vec![0u8; self.gates.len()];
        let mut order = Vec::new();
        for start in 0..self.gates.len() {
            if state[start] != 0 {
                continue;
            }
            let mut stack = vec![(start, 0usize)];
            state[start] = 1;
            while let Some((g, i)) = stack.pop() {
                let gate = &self.gates[g];
                if i < gate.inputs.len() {
                    stack.push((g, i + 1));
                    if let Some(&d) = driver.get(&gate.inputs[i]) {
                        match state[d] {
                            0 => {
                                state[d] = 1;
                                stack.push((d, 0));
                            }
                            1 => return Err("a combinational loop".to_string()),
                            _ => {}
                        }
                    }
                } else {
                    state[g] = 2;
                    order.push(g);
                }
            }
        }
        Ok(order)
    }

    pub fn eval(&mut self) {
        for &g in &self.order {
            let gate = &self.gates[g];
            let hit = gate.rows.iter().any(|row| {
                row.iter()
                    .zip(&gate.inputs)
                    .all(|(p, n)| p.is_none_or(|b| self.values[*n] == b))
            });
            self.values[gate.output] = if gate.on { hit } else { !hit };
        }
    }

    /// One rising edge of the clock: every latch takes its input.
    pub fn clock(&mut self) {
        self.eval();
        let next: Vec<bool> = self.latches.iter().map(|(d, _)| self.values[*d]).collect();
        for ((_, q), v) in self.latches.iter().zip(next) {
            self.values[*q] = v;
        }
        self.eval();
    }

    fn bit_net(&self, port: &str, width: u32, k: u32) -> Option<usize> {
        if width == 1 {
            if let Some(n) = self.nets.get(port) {
                return Some(*n);
            }
        }
        self.nets.get(&format!("{port}[{k}]")).copied()
    }

    /// Sets an input port to a value (its low `width` bits).
    pub fn set(&mut self, port: &str, width: u32, v: i128) {
        for k in 0..width {
            if let Some(n) = self.bit_net(port, width, k) {
                self.values[n] = (v >> k) & 1 == 1;
            }
        }
    }

    /// Reads a port: `width` bits, signed or not. A bit the netlist
    /// doesn't name (an output synthesis tied off) reads as 0.
    pub fn get(&self, port: &str, width: u32, signed: bool) -> i128 {
        let mut v: i128 = 0;
        for k in 0..width {
            if let Some(n) = self.bit_net(port, width, k) {
                if self.values[n] {
                    v |= 1 << k;
                }
            }
        }
        if signed && width < 128 && (v >> (width - 1)) & 1 == 1 {
            v -= 1 << width;
        }
        v
    }

    pub fn has(&self, port: &str) -> bool {
        self.nets.contains_key(port) || self.nets.contains_key(&format!("{port}[0]"))
    }
}
