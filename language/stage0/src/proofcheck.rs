//! Proof certificates and their checker (LN-321, prover proposal 5).
//!
//! **Interim.** The owner decided to qualify the prover itself (LN-541,
//! option (c)). This checker is a temporary aid while the prover grows:
//! an independent second look at what the ranges (`ranges.rs`, design
//! notes 5.2a) prove, so a wrong proof shows up before anyone relies on
//! it. It is not part of the qualification argument.
//!
//! **The certificate** (`lane proof`) is a text file, `<program>.proof`:
//! a header naming the format, the SHA-256 of the `lane ir` text it is
//! about, and the proof rules' version; the *claims*, each whole number's
//! range as the IR declares it (a slot, an array's elements, or a
//! function's result); and the *obligations*, each check the build left
//! out, with the prover's reason as a comment:
//!
//! ```text
//! lane-proof 1
//! ir sha256:4be0c7...91c2
//! rules 2
//! start main
//! claim f2 L0 range 0..100        ; half__count_i: x__count_i
//! claim f2 result range 0..50     ; half__count_i
//! obligation O1 overflow at 52    ; main.lane:15:44: the operands are ...
//! ```
//!
//! **The checker** shares no analysis with the prover: its own interval
//! arithmetic, its own reading of each IR instruction (the triples view,
//! `Program::operands`), and nothing from `ranges.rs`. It never searches
//! and never widens. Its domain is deliberately smaller than the
//! prover's: each value is an interval from constants, the claimed ranges,
//! and arithmetic, the same everywhere in a function (flow-insensitive),
//! with no facts from conditions and no relations to lengths. So:
//! 1. **Claims.** A claim is kept only if every store into its slot (a
//!    declaration, an assignment, an element store, an argument passed
//!    to the parameter, a value returned) is either checked when it runs
//!    (a kept range check) or lies inside the range by the checker's own
//!    intervals, assuming the other kept claims. Claims that fail are
//!    dropped and the rest checked again, until none fails: the greatest
//!    set of claims that holds by induction over every run.
//! 2. **Obligations.** Each left-out overflow, division, bounds, and range
//!    check is *re-verified* when the checker's intervals show it can't
//!    fail, and *not re-verified* otherwise: its domain is too small, which
//!    says nothing against the prover's proof. The audit
//!    (`--audit-checks`) and the random programs remain the other checks
//!    on those.
//!
//! 3. **Decided lines** (prover phase 3). Each proof line the decision
//!    procedure shows (`decide.rs`: a callee's `-- requires` at a call, an
//!    `-- ensures` at a `return`, a loop's invariant, a predicate) is a
//!    `decided` entry: its atoms, its hypotheses as clauses of linear
//!    constraints `Σ c·a + k <= 0` with where each comes from, the line
//!    denied, and the proof: case splits over clauses, branches over
//!    whole numbers (`branch bN c`: the cases `c` and, as the checker
//!    itself denies it, `-c + 1 <= 0`, which cover every whole number,
//!    LN-860), and in each case sums with whole multipliers above 0
//!    (Farkas) and tightenings (divide by a common factor, round the
//!    constant up) ending in `k <= 0` with `k > 0`. The checker replays
//!    every step in its own exact arithmetic, with whole numbers of any
//!    size (its own, sharing nothing with the prover's), and checks each
//!    split names a clause and covers all its cases, and each branch's
//!    name is new on its path. It takes the hypotheses as given: rebuilding them
//!    from the IR is LN-602's work, so a replayed proof shows the
//!    arithmetic right, not that the facts are the program's (LN-863).
//!
//! The checker answers for one build: the IR of the program from its
//! start. It reads the IR in memory, not the `lane ir` text; the hash ties
//! the certificate to that text.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::ast::BinOp;
use crate::ir::{Builtin, Decision, Op, Program, Slot};
use crate::types::Type;
use crate::value::Value;

/// The certificate format's version.
pub const FORMAT: u32 = 1;
/// The version of the proof rules the certificate relies on (design notes
/// 5.2a). 2: a decided line may branch over whole numbers (`branch`, LN-860),
/// its numbers have any size, and its hypotheses may be read-over-write
/// rules (LN-861).
pub const RULES: u32 = 2;

// ----- SHA-256 (FIPS 180-4), for the IR text's fingerprint -----------------

/// The SHA-256 digest of `data`, in lower-case hex.
pub fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for (i, word) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v[7] = v[6];
            v[6] = v[5];
            v[5] = v[4];
            v[4] = v[3].wrapping_add(t1);
            v[3] = v[2];
            v[2] = v[1];
            v[1] = v[0];
            v[0] = t1.wrapping_add(t2);
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

// ----- the certificate ----------------------------------------------------

/// What a claim is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    /// A module-level value.
    Global(u32),
    /// A function's local slot (its parameters first).
    Local(u32, u32),
    /// A function's result.
    Result(u32),
}

/// A certificate, as read back.
#[derive(Debug, Clone, Default)]
pub struct Certificate {
    pub ir_hash: String,
    pub start: String,
    /// Each claimed range: of the value, or of each element of an array.
    pub claims: BTreeMap<Target, (i128, i128)>,
    /// Each obligation: its number, kind, and instruction.
    pub obligations: Vec<(u32, String, u32)>,
    /// Each decided line: its number, and its lines after the header.
    pub decided: Vec<(u32, Vec<String>)>,
}

/// The kind of a left-out check, as a certificate names it.
fn kind_word(code: &str) -> &'static str {
    match code {
        "L1009" => "overflow",
        "L1002" => "division",
        "L1001" => "bounds",
        "L1020" => "range",
        "L1013" | "L1014" => "contract",
        "L1011" => "length",
        "L1015" => "shift",
        "L1017" => "bit-width",
        "L1018" => "room",
        "L1019" => "character-code",
        "L1008" => "file",
        _ => "other",
    }
}

/// Is the slot a whole number, or an array of them?
fn whole(ty: &Type) -> bool {
    match ty {
        Type::Whole => true,
        Type::Array(e, _) => matches!(**e, Type::Whole),
        _ => false,
    }
}

/// Write the certificate for `ir`, whose `lane ir` text is `ir_text`.
pub fn write(
    ir: &Program,
    ir_text: &str,
    start: &str,
    contracts: &[crate::ranges::ContractEntry],
    file_of: &dyn Fn(crate::span::Span) -> String,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "lane-proof {FORMAT}");
    let _ = writeln!(
        out,
        "ir sha256:{}  ; the `lane ir` text it is about",
        sha256(ir_text.as_bytes())
    );
    let _ = writeln!(out, "rules {RULES}  ; design notes 5.2a");
    let _ = writeln!(out, "start {start}");
    let _ = writeln!(
        out,
        "\n; claims: each whole number's range; the checker keeps one only if every store keeps it"
    );
    for (k, s) in ir.global_names.iter().enumerate() {
        if let (Some((lo, hi)), true) = (s.range, whole(&s.ty)) {
            let what = if s.dims.is_empty() {
                "range"
            } else {
                "elements"
            };
            let _ = writeln!(out, "claim G{k} {what} {lo}..{hi}  ; {}", s.name.text);
        }
    }
    for (f, info) in ir.funcs.iter().enumerate() {
        for (k, s) in info.locals.iter().enumerate() {
            if let (Some((lo, hi)), true) = (s.range, whole(&s.ty)) {
                let what = if matches!(s.ty, Type::Array(..)) {
                    "elements"
                } else {
                    "range"
                };
                let _ = writeln!(
                    out,
                    "claim f{f} L{k} {what} {lo}..{hi}  ; {}: {}",
                    info.name, s.name.text
                );
            }
        }
        if let (Some((lo, hi)), Type::Whole) = (info.result_range, &info.ty) {
            let _ = writeln!(out, "claim f{f} result range {lo}..{hi}  ; {}", info.name);
        }
    }
    let _ = writeln!(
        out,
        "\n; obligations: each check the build leaves out, with the prover's reason"
    );
    let mut n = 0;
    for s in &ir.sites {
        let proof = match &s.decision {
            Decision::Kept => continue,
            Decision::Omitted(p) | Decision::Audited(p) => p,
        };
        n += 1;
        let span = ir.spans[s.at as usize];
        let _ = writeln!(
            out,
            "obligation O{n} {} at {}  ; {}:{}:{}: {}",
            kind_word(s.code),
            s.at,
            file_of(span),
            span.line,
            span.col,
            proof.replace('\n', " ")
        );
    }
    let _ = writeln!(
        out,
        "\n; decided: each proof line the decision procedure shows, with its hypotheses and proof"
    );
    let mut d = 0;
    for c in contracts {
        let Some(cert) = &c.certificate else { continue };
        let kind = match c.kind {
            crate::ranges::ContractKind::Requires => "requires",
            crate::ranges::ContractKind::Ensures => "ensures",
            crate::ranges::ContractKind::Invariant => "invariant",
            crate::ranges::ContractKind::Predicate => "predicate",
            _ => "other",
        };
        for block in cert.split(crate::ranges::NEXT) {
            d += 1;
            let _ = writeln!(
                out,
                "decided D{d} {kind} at {}:{}:{}  ; `{}`: `{}`",
                file_of(c.span),
                c.span.line,
                c.span.col,
                c.function,
                c.text.replace('\n', " ")
            );
            out.push_str(block);
            let _ = writeln!(out, "  end");
        }
    }
    out
}

/// Read a certificate back. Comments run from `;` to the end of a line.
pub fn read(text: &str) -> Result<Certificate, String> {
    let mut c = Certificate::default();
    let mut lines = text
        .lines()
        .enumerate()
        .map(|(k, l)| (k + 1, l.split(';').next().unwrap_or("").trim()))
        .filter(|(_, l)| !l.is_empty());
    let bad = |k: usize, l: &str| format!("line {k}: can't read `{l}`");
    match lines.next() {
        Some((_, l)) if l == format!("lane-proof {FORMAT}") => {}
        Some((k, l)) => return Err(format!("line {k}: `{l}` isn't `lane-proof {FORMAT}`")),
        None => return Err("an empty certificate".into()),
    }
    let range = |s: &str| -> Option<(i128, i128)> {
        let (lo, hi) = s.split_once("..")?;
        Some((lo.parse().ok()?, hi.parse().ok()?))
    };
    let mut open: Option<(u32, Vec<String>)> = None;
    for (k, l) in lines {
        // Inside a decided entry: its lines, up to `end`.
        if let Some((n, body)) = &mut open {
            if l == "end" {
                c.decided.push((*n, std::mem::take(body)));
                open = None;
            } else {
                body.push(l.to_string());
            }
            continue;
        }
        let words: Vec<&str> = l.split_whitespace().collect();
        match words.as_slice() {
            ["ir", hash] => {
                c.ir_hash = hash
                    .strip_prefix("sha256:")
                    .ok_or_else(|| bad(k, l))?
                    .to_string()
            }
            ["rules", v] if *v == RULES.to_string() => {}
            ["rules", v] => {
                return Err(format!(
                    "line {k}: rules {v}, but this checker knows rules {RULES}"
                ))
            }
            ["start", s] => c.start = s.to_string(),
            ["claim", g, what, r] if g.starts_with('G') => {
                let slot: u32 = g[1..].parse().map_err(|_| bad(k, l))?;
                let _ = what;
                c.claims
                    .insert(Target::Global(slot), range(r).ok_or_else(|| bad(k, l))?);
            }
            ["claim", f, "result", "range", r] => {
                let f: u32 = f
                    .strip_prefix('f')
                    .and_then(|x| x.parse().ok())
                    .ok_or_else(|| bad(k, l))?;
                c.claims
                    .insert(Target::Result(f), range(r).ok_or_else(|| bad(k, l))?);
            }
            ["claim", f, slot, _what, r] => {
                let f: u32 = f
                    .strip_prefix('f')
                    .and_then(|x| x.parse().ok())
                    .ok_or_else(|| bad(k, l))?;
                let s: u32 = slot
                    .strip_prefix('L')
                    .and_then(|x| x.parse().ok())
                    .ok_or_else(|| bad(k, l))?;
                c.claims
                    .insert(Target::Local(f, s), range(r).ok_or_else(|| bad(k, l))?);
            }
            ["obligation", o, kind, "at", at] => {
                let n: u32 = o
                    .strip_prefix('O')
                    .and_then(|x| x.parse().ok())
                    .ok_or_else(|| bad(k, l))?;
                let at: u32 = at.parse().map_err(|_| bad(k, l))?;
                c.obligations.push((n, kind.to_string(), at));
            }
            ["decided", d, _kind, "at", _place] => {
                let n: u32 = d
                    .strip_prefix('D')
                    .and_then(|x| x.parse().ok())
                    .ok_or_else(|| bad(k, l))?;
                open = Some((n, Vec::new()));
            }
            _ => return Err(bad(k, l)),
        }
    }
    if let Some((n, _)) = open {
        return Err(format!("decided D{n} has no `end`"));
    }
    Ok(c)
}

// ----- decided lines: the decision procedure's proofs, replayed -----------

/// A whole number of any size: the checker's own, sharing nothing with
/// `decide.rs` (LN-860). A sign and base-2^32 digits, least significant
/// first, no leading zero digit; zero has no digits and isn't negative.
/// Only what replaying needs: reading decimal text, sums, products, and
/// division with a remainder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct N {
    neg: bool,
    d: Vec<u32>,
}

impl N {
    fn small(v: i64) -> N {
        let mut d = Vec::new();
        let mut u = v.unsigned_abs();
        while u > 0 {
            d.push(u as u32);
            u >>= 32;
        }
        N { neg: v < 0, d }
    }

    fn fix(mut self) -> N {
        while self.d.last() == Some(&0) {
            self.d.pop();
        }
        if self.d.is_empty() {
            self.neg = false;
        }
        self
    }

    fn zero(&self) -> bool {
        self.d.is_empty()
    }

    /// Above 0?
    fn positive(&self) -> bool {
        !self.neg && !self.d.is_empty()
    }

    /// Decimal text, with an optional sign.
    fn parse(s: &str) -> Option<N> {
        let (neg, digits) = match s.as_bytes().first()? {
            b'-' => (true, &s[1..]),
            b'+' => (false, &s[1..]),
            _ => (false, s),
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let mut d: Vec<u32> = Vec::new();
        for b in digits.bytes() {
            let mut carry = u64::from(b - b'0');
            for x in d.iter_mut() {
                let t = u64::from(*x) * 10 + carry;
                *x = t as u32;
                carry = t >> 32;
            }
            if carry > 0 {
                d.push(carry as u32);
            }
        }
        Some(N { neg, d }.fix())
    }

    fn cmp_digits(a: &[u32], b: &[u32]) -> std::cmp::Ordering {
        a.len()
            .cmp(&b.len())
            .then_with(|| a.iter().rev().cmp(b.iter().rev()))
    }

    fn add(&self, o: &N) -> N {
        let n = self.d.len().max(o.d.len());
        if self.neg == o.neg {
            let mut d = Vec::with_capacity(n + 1);
            let mut carry = 0u64;
            for i in 0..n {
                let t = u64::from(*self.d.get(i).unwrap_or(&0))
                    + u64::from(*o.d.get(i).unwrap_or(&0))
                    + carry;
                d.push(t as u32);
                carry = t >> 32;
            }
            d.push(carry as u32);
            return N { neg: self.neg, d }.fix();
        }
        // Signs differ: the larger magnitude less the smaller.
        let (big, little) = if N::cmp_digits(&self.d, &o.d) == std::cmp::Ordering::Less {
            (o, self)
        } else {
            (self, o)
        };
        let mut d = Vec::with_capacity(n);
        let mut borrow = 0i64;
        for i in 0..n {
            let mut t = i64::from(*big.d.get(i).unwrap_or(&0))
                - i64::from(*little.d.get(i).unwrap_or(&0))
                - borrow;
            borrow = i64::from(t < 0);
            if t < 0 {
                t += 1 << 32;
            }
            d.push(t as u32);
        }
        N { neg: big.neg, d }.fix()
    }

    fn mul(&self, o: &N) -> N {
        let mut d = vec![0u32; self.d.len() + o.d.len() + 1];
        for (i, &x) in self.d.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &y) in o.d.iter().enumerate() {
                let t = u64::from(d[i + j]) + u64::from(x) * u64::from(y) + carry;
                d[i + j] = t as u32;
                carry = t >> 32;
            }
            let mut k = i + o.d.len();
            while carry > 0 {
                let t = u64::from(d[k]) + carry;
                d[k] = t as u32;
                carry = t >> 32;
                k += 1;
            }
        }
        N {
            neg: self.neg != o.neg,
            d,
        }
        .fix()
    }

    /// `self / m` rounded up and whether `m` divides `self`, for `m` above
    /// 0: magnitudes by binary long division, then the sign.
    fn div_up(&self, m: &N) -> (N, bool) {
        let mut q = vec![0u32; self.d.len()];
        let mut r = N::default();
        let two = N::small(2);
        for bit in (0..self.d.len() * 32).rev() {
            r = r
                .mul(&two)
                .add(&N::small(i64::from((self.d[bit / 32] >> (bit % 32)) & 1)));
            if N::cmp_digits(&r.d, &m.d) != std::cmp::Ordering::Less {
                r = r.add(&N {
                    neg: true,
                    d: m.d.clone(),
                });
                q[bit / 32] |= 1 << (bit % 32);
            }
        }
        let exact = r.zero();
        let q = N {
            neg: self.neg,
            d: q,
        }
        .fix();
        // Truncated toward 0: up for a positive inexact quotient.
        let q = if !exact && !self.neg {
            q.add(&N::small(1))
        } else {
            q
        };
        (q, exact)
    }
}

/// `Σ c·a + k`, by atom number: the checker's own linear forms, sharing
/// nothing with `decide.rs`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Form {
    terms: BTreeMap<u32, N>,
    k: N,
}

impl Form {
    /// `self + m·o`, exact.
    fn add(&self, o: &Form, m: &N) -> Form {
        let mut terms = self.terms.clone();
        for (a, c) in &o.terms {
            let e = terms.entry(*a).or_default();
            *e = e.add(&c.mul(m));
            if e.zero() {
                terms.remove(a);
            }
        }
        Form {
            terms,
            k: self.k.add(&o.k.mul(m)),
        }
    }

    /// `not (self <= 0)` over whole numbers: `-self + 1 <= 0`.
    fn denied(&self) -> Form {
        Form::default().add(self, &N::small(-1)).add(
            &Form {
                terms: BTreeMap::new(),
                k: N::small(1),
            },
            &N::small(1),
        )
    }
}

/// `+2*a1 -1*a3 +5 <= 0`.
fn read_form(s: &str) -> Option<Form> {
    let s = s.strip_suffix("<= 0")?.trim();
    let mut f = Form::default();
    for word in s.split_whitespace() {
        match word.split_once("*a") {
            Some((c, a)) => {
                let c = N::parse(c)?;
                let a: u32 = a.parse().ok()?;
                if c.zero() || f.terms.insert(a, c).is_some() {
                    return None;
                }
            }
            None => f.k = f.k.add(&N::parse(word)?),
        }
    }
    Some(f)
}

/// A decided line's proof, replayed: `Ok` if every step holds.
fn replay(lines: &[String]) -> Result<(), String> {
    let mut hyps: BTreeMap<String, Vec<Form>> = BTreeMap::new();
    let mut at = 0;
    while at < lines.len() {
        let words: Vec<&str> = lines[at].splitn(3, ' ').collect();
        match words.as_slice() {
            ["atom", ..] => {}
            ["hyp" | "goal", h, clause] => {
                let clause: Option<Vec<Form>> = if *clause == "false" {
                    Some(Vec::new())
                } else {
                    clause.split(" or ").map(read_form).collect()
                };
                let clause = clause.ok_or_else(|| format!("can't read `{}`", lines[at]))?;
                if !h.starts_with('h') || hyps.insert(h.to_string(), clause).is_some() {
                    return Err(format!("`{h}` isn't a new hypothesis"));
                }
            }
            _ => break,
        }
        at += 1;
    }
    let mut cases: Vec<(String, usize)> = Vec::new();
    let end = replay_tree(lines, &mut at, &mut hyps, &mut cases)?;
    if end != lines.len() {
        return Err(format!("`{}` after the proof", lines[end]));
    }
    Ok(())
}

/// One subtree from line `at`: a split and its cases, a branch over whole
/// numbers and its two, or a leaf's steps. A branch `bN` is put among the
/// hypotheses while its cases are replayed: case 1 is its constraint,
/// case 2 the checker's own denial of it.
fn replay_tree(
    lines: &[String],
    at: &mut usize,
    hyps: &mut BTreeMap<String, Vec<Form>>,
    cases: &mut Vec<(String, usize)>,
) -> Result<usize, String> {
    let line = lines.get(*at).ok_or("a proof that stops early")?;
    if let Some(rest) = line.strip_prefix("branch ") {
        let (b, form) = rest
            .split_once(' ')
            .ok_or_else(|| format!("can't read `{line}`"))?;
        let f = read_form(form).ok_or_else(|| format!("can't read `{line}`"))?;
        if !b.starts_with('b') || hyps.contains_key(b) {
            return Err(format!("`{b}` isn't a new branch"));
        }
        let den = f.denied();
        hyps.insert(b.to_string(), vec![f, den]);
        *at += 1;
        for j in 0..2 {
            if lines.get(*at).map(String::as_str) != Some(&format!("case {}", j + 1)) {
                return Err(format!("branch {b} lacks its case {}", j + 1));
            }
            *at += 1;
            cases.push((b.to_string(), j));
            replay_tree(lines, at, hyps, cases)?;
            cases.pop();
        }
        hyps.remove(b);
        return Ok(*at);
    }
    if let Some(h) = line.strip_prefix("split ") {
        let n = hyps
            .get(h)
            .filter(|_| h.starts_with('h'))
            .ok_or_else(|| format!("no hypothesis {h}"))?
            .len();
        *at += 1;
        for j in 0..n {
            if lines.get(*at).map(String::as_str) != Some(&format!("case {}", j + 1)) {
                return Err(format!("split {h} lacks its case {}", j + 1));
            }
            *at += 1;
            cases.push((h.to_string(), j));
            replay_tree(lines, at, hyps, cases)?;
            cases.pop();
        }
        return Ok(*at);
    }
    // A leaf: `sN sum(...)` and `sN cut(x, d)`, then `contradiction x`.
    let mut steps: Vec<Form> = Vec::new();
    let get = |name: &str, steps: &Vec<Form>| -> Result<Form, String> {
        if let Some(k) = name.strip_prefix('s') {
            let k: usize = k.parse().map_err(|_| format!("no step {name}"))?;
            return steps
                .get(k.wrapping_sub(1))
                .cloned()
                .ok_or_else(|| format!("no step {name} yet"));
        }
        match name.split_once('.') {
            Some((h, j)) => {
                let j: usize = j.parse().map_err(|_| format!("no case {name}"))?;
                if !cases.iter().any(|(c, k)| c == h && *k + 1 == j) {
                    return Err(format!("{name} isn't a case this branch is in"));
                }
                hyps.get(h)
                    .and_then(|c| c.get(j - 1))
                    .cloned()
                    .ok_or_else(|| format!("no case {name}"))
            }
            None => match hyps.get(name).map(Vec::as_slice) {
                Some([one]) if name.starts_with('h') => Ok(one.clone()),
                _ => Err(format!("{name} isn't a hypothesis of one constraint")),
            },
        }
    };
    loop {
        let line = lines.get(*at).ok_or("a leaf with no `contradiction`")?;
        *at += 1;
        if let Some(x) = line.strip_prefix("contradiction ") {
            // A false hypothesis (an empty clause) refutes by itself.
            if x.starts_with('h') && hyps.get(x).is_some_and(Vec::is_empty) {
                return Ok(*at);
            }
            let f = get(x, &steps)?;
            if !f.terms.is_empty() || !f.k.positive() {
                return Err(format!("{x} isn't a contradiction"));
            }
            return Ok(*at);
        }
        let (name, body) = line
            .split_once(' ')
            .ok_or_else(|| format!("can't read `{line}`"))?;
        if name != format!("s{}", steps.len() + 1) {
            return Err(format!("step `{name}` out of order"));
        }
        let f = if let Some(parts) = body.strip_prefix("sum(").and_then(|b| b.strip_suffix(')')) {
            let mut acc = Form::default();
            for part in parts.split(", ") {
                let (m, src) = part
                    .split_once(' ')
                    .ok_or_else(|| format!("can't read `{part}`"))?;
                let m = N::parse(m).ok_or_else(|| format!("can't read `{part}`"))?;
                if !m.positive() {
                    return Err(format!("a multiplier {m:?} not above 0"));
                }
                acc = acc.add(&get(src, &steps)?, &m);
            }
            acc
        } else if let Some(args) = body.strip_prefix("cut(").and_then(|b| b.strip_suffix(')')) {
            let (src, d) = args
                .split_once(", ")
                .ok_or_else(|| format!("can't read `{body}`"))?;
            let d = N::parse(d).ok_or_else(|| format!("can't read `{body}`"))?;
            let f = get(src, &steps)?;
            if !d.positive() {
                return Err(format!("a divisor not above 0 in `{body}`"));
            }
            let mut terms = BTreeMap::new();
            for (a, c) in &f.terms {
                let (q, exact) = c.div_up(&d);
                if !exact {
                    return Err(format!("{args} doesn't divide every coefficient"));
                }
                terms.insert(*a, q);
            }
            Form {
                terms,
                k: f.k.div_up(&d).0,
            }
        } else {
            return Err(format!("can't read `{line}`"));
        };
        steps.push(f);
    }
}

// ----- the checker's own intervals ----------------------------------------

/// A closed interval of whole numbers, kept to ±2^100 (far beyond 64 bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct I {
    lo: i128,
    hi: i128,
}

const BIG: i128 = 1 << 100;

impl I {
    fn new(lo: i128, hi: i128) -> I {
        I {
            lo: lo.clamp(-BIG, BIG),
            hi: hi.clamp(-BIG, BIG),
        }
    }
    fn point(v: i128) -> I {
        I::new(v, v)
    }
    fn within(self, lo: i128, hi: i128) -> bool {
        lo <= self.lo && self.hi <= hi
    }
    fn corners(self, o: I, f: fn(i128, i128) -> i128) -> I {
        let c = [
            f(self.lo, o.lo),
            f(self.lo, o.hi),
            f(self.hi, o.lo),
            f(self.hi, o.hi),
        ];
        I::new(*c.iter().min().unwrap(), *c.iter().max().unwrap())
    }
}

fn mul(a: i128, b: i128) -> i128 {
    a.checked_mul(b)
        .unwrap_or(if (a < 0) == (b < 0) { BIG } else { -BIG })
}

/// An abstract value: a whole number in an interval, an array whose
/// elements lie in one, or anything.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Av {
    Int(I),
    Elems(I),
    Any,
}

const I64: (i128, i128) = (i64::MIN as i128, i64::MAX as i128);

/// The checker's verdict on a certificate.
#[derive(Debug, Clone, Default)]
pub struct Verdict {
    pub obligations: usize,
    pub verified: usize,
    /// Decided lines, and those whose proofs replay.
    pub decided: usize,
    pub replayed: usize,
    /// Obligations not re-verified, by kind.
    pub unverified: BTreeMap<String, usize>,
    pub claims: usize,
    /// Claims the checker couldn't keep, as `f2 L4`.
    pub dropped: Vec<String>,
}

/// Check `cert` against `ir`, whose `lane ir` text is `ir_text`. An error
/// is a certificate that doesn't fit the IR; otherwise the verdict.
pub fn check(ir: &Program, ir_text: &str, cert: &Certificate) -> Result<Verdict, String> {
    if cert.ir_hash != sha256(ir_text.as_bytes()) {
        return Err("the certificate is about other IR than this program's".into());
    }
    // Every claim must be the range the IR declares.
    for (t, r) in &cert.claims {
        let declared = match *t {
            Target::Global(k) => ir.global_names.get(k as usize).and_then(|s| s.range),
            Target::Local(f, k) => ir
                .funcs
                .get(f as usize)
                .and_then(|f| f.locals.get(k as usize))
                .and_then(|s| s.range),
            Target::Result(f) => ir.funcs.get(f as usize).and_then(|f| f.result_range),
        };
        if declared != Some(*r) {
            return Err(format!(
                "the claim {t:?} {}..{} isn't the IR's range",
                r.0, r.1
            ));
        }
    }
    let mut kept: BTreeMap<Target, (i128, i128)> = cert.claims.clone();
    let mut avs;
    loop {
        let mut c = Checker {
            ir,
            claims: &kept,
            avs: vec![Av::Any; ir.code.len()],
            broken: Vec::new(),
        };
        c.run();
        avs = c.avs;
        if c.broken.is_empty() {
            break;
        }
        for t in c.broken {
            kept.remove(&t);
        }
    }
    let mut v = Verdict {
        obligations: cert.obligations.len(),
        claims: cert.claims.len(),
        dropped: cert
            .claims
            .keys()
            .filter(|t| !kept.contains_key(t))
            .map(|t| match t {
                Target::Global(k) => format!("G{k}"),
                Target::Local(f, k) => format!("f{f} L{k}"),
                Target::Result(f) => format!("f{f} result"),
            })
            .collect(),
        ..Verdict::default()
    };
    for (n, lines) in &cert.decided {
        v.decided += 1;
        replay(lines).map_err(|e| format!("decided D{n}: {e}"))?;
        v.replayed += 1;
    }
    let operands = ir.operands(0, ir.code.len() as u32);
    for (_, kind, at) in &cert.obligations {
        let at = *at as usize;
        if at >= ir.code.len() {
            return Err(format!("an obligation at {at}, past the IR's end"));
        }
        let args: Vec<Av> = operands[at].iter().map(|&o| avs[o as usize]).collect();
        let int = |k: usize| match args.get(k) {
            Some(Av::Int(i)) => Some(*i),
            _ => None,
        };
        let ok = match (kind.as_str(), &ir.code[at]) {
            ("overflow", Op::Binary(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul))) => {
                match (int(0), int(1)) {
                    (Some(a), Some(b)) => arith(*op, a, b).is_some_and(|r| r.within(I64.0, I64.1)),
                    _ => false,
                }
            }
            ("overflow", Op::Binary(BinOp::Div(_))) => match (int(0), int(1)) {
                (Some(a), Some(b)) => a.lo > I64.0 || !b.within(-1, -1) && (b.hi < -1 || b.lo > -1),
                _ => false,
            },
            ("overflow", Op::Negate) => int(0).is_some_and(|a| a.lo > I64.0),
            ("division", Op::Binary(BinOp::Div(_) | BinOp::Rem | BinOp::Mod)) => {
                int(1).is_some_and(|b| b.hi < 0 || b.lo > 0)
            }
            ("bounds", Op::LoadIndex(slot, n) | Op::StoreIndex(slot, n)) => {
                let dims = slot_dims(ir, at as u32, *slot);
                (0..*n as usize).all(|k| match (int(k), dims.get(k).copied().flatten()) {
                    (Some(i), Some(size)) => i.within(0, size - 1),
                    _ => false,
                })
            }
            ("range", Op::RangeCheck(id)) => {
                let (lo, hi, _, _, _) = &ir.ranges[*id as usize];
                int(0).is_some_and(|i| i.within(lo.clamp_i128(), hi.clamp_i128()))
            }
            _ => false,
        };
        if ok {
            v.verified += 1;
        } else {
            *v.unverified.entry(kind.clone()).or_default() += 1;
        }
    }
    Ok(v)
}

/// The sizes of the array in `slot`, as the function holding `at` (or
/// the module) declares them.
fn slot_dims(ir: &Program, at: u32, slot: Slot) -> Vec<Option<i128>> {
    match slot {
        Slot::Global(k) => ir.global_names[k as usize].dims.clone(),
        Slot::Local(k) => ir
            .funcs
            .iter()
            .find(|f| (f.entry..f.end).contains(&at))
            .and_then(|f| f.locals.get(k as usize))
            .map(|s| s.dims.clone())
            .unwrap_or_default(),
    }
}

fn arith(op: BinOp, a: I, b: I) -> Option<I> {
    Some(match op {
        BinOp::Add => I::new(a.lo + b.lo, a.hi + b.hi),
        BinOp::Sub => I::new(a.lo - b.hi, a.hi - b.lo),
        BinOp::Mul => a.corners(b, mul),
        _ => return None,
    })
}

struct Checker<'a> {
    ir: &'a Program,
    claims: &'a BTreeMap<Target, (i128, i128)>,
    avs: Vec<Av>,
    broken: Vec<Target>,
}

impl Checker<'_> {
    fn run(&mut self) {
        let ir = self.ir;
        let all = ir.operands(0, ir.code.len() as u32);
        let regions = std::iter::once((None, ir.init_entry, ir.init_end)).chain(
            ir.funcs
                .iter()
                .enumerate()
                .map(|(k, f)| (Some(k as u32), f.entry, f.end)),
        );
        for (func, start, end) in regions {
            for at in start..end {
                let args: Vec<Av> = all[at as usize]
                    .iter()
                    .map(|&o| self.avs[o as usize])
                    .collect();
                self.avs[at as usize] = self.step(func, at, &args);
            }
        }
    }

    fn claim(&self, t: Target) -> Option<I> {
        // A claim beyond what the intervals hold is none (LN-1403).
        self.claims
            .get(&t)
            .filter(|(lo, hi)| lo.unsigned_abs() < BIG as u128 && hi.unsigned_abs() < BIG as u128)
            .map(|(lo, hi)| I::new(*lo, *hi))
    }

    fn target(func: Option<u32>, slot: Slot) -> Option<Target> {
        match (slot, func) {
            (Slot::Global(k), _) => Some(Target::Global(k)),
            (Slot::Local(k), Some(f)) => Some(Target::Local(f, k)),
            (Slot::Local(_), None) => None,
        }
    }

    /// A store of `v` into the claimed `t` (whole, or one element):
    /// broken unless `v` lies inside.
    fn store(&mut self, t: Option<Target>, v: Av, element: bool) {
        let Some(t) = t else { return };
        let Some(c) = self.claim(t) else { return };
        let inside = match v {
            Av::Int(i) => i.within(c.lo, c.hi),
            Av::Elems(i) => !element && i.within(c.lo, c.hi),
            Av::Any => false,
        };
        if !inside && !self.broken.contains(&t) {
            self.broken.push(t);
        }
    }

    /// The abstract value of instruction `at`. A 128-bit whole number
    /// (LN-1403) is anything to this checker: its intervals stop at
    /// `2^100`, so it verifies no claim about one.
    fn step(&mut self, func: Option<u32>, at: u32, args: &[Av]) -> Av {
        let v = self.step_value(func, at, args);
        if matches!(self.ir.ty(at).present(), crate::types::Type::Wide(_)) {
            return Av::Any;
        }
        v
    }

    fn step_value(&mut self, func: Option<u32>, at: u32, args: &[Av]) -> Av {
        let ir = self.ir;
        let int = |k: usize| match args.get(k) {
            Some(Av::Int(i)) => Some(*i),
            _ => None,
        };
        let last = args.last().copied().unwrap_or(Av::Any);
        match &ir.code[at as usize] {
            Op::Const(k) => match &ir.consts[*k as usize] {
                Value::Int(v) => Av::Int(I::point(*v as i128)),
                _ => Av::Any,
            },
            Op::First => Av::Int(I::point(0)),
            Op::Last => int(0).map_or(Av::Any, |l| Av::Int(I::new(l.lo - 1, l.hi - 1))),
            Op::LengthOf(..) | Op::LengthTop(_) | Op::LengthDim(_) => Av::Int(I::new(0, I64.1)),
            Op::Load(slot) => self.load(func, *slot, false),
            Op::LoadIndex(slot, _) => self.load(func, *slot, true),
            Op::Binary(op) => match (op, int(0), int(1)) {
                (BinOp::Add | BinOp::Sub | BinOp::Mul, Some(a), Some(b)) => {
                    arith(*op, a, b).map_or(Av::Any, Av::Int)
                }
                _ => Av::Any,
            },
            Op::Negate => int(0).map_or(Av::Any, |a| Av::Int(I::new(-a.hi, -a.lo))),
            Op::RangeCheck(id) => {
                let (lo, hi, _, proof, _) = &ir.ranges[*id as usize];
                let (lo, hi) = (lo.clamp_i128(), hi.clamp_i128());
                match (proof, int(0)) {
                    // Kept: past it, the value is in the range.
                    (None, Some(i)) => Av::Int(I::new(i.lo.max(lo), i.hi.min(hi))),
                    (None, None) => Av::Int(I::new(lo, hi)),
                    // Left out (audited): only what the value already is.
                    (Some(_), _) => last,
                }
            }
            Op::Fit(_) => last,
            Op::MakeList(_) => {
                let mut hull: Option<I> = None;
                for a in args {
                    let Av::Int(i) = a else { return Av::Any };
                    hull = Some(hull.map_or(*i, |h| I::new(h.lo.min(i.lo), h.hi.max(i.hi))));
                }
                hull.map_or(Av::Any, Av::Elems)
            }
            Op::MakeFill(_) => match last {
                Av::Int(i) => Av::Elems(i),
                _ => Av::Any,
            },
            Op::CallBuiltin(b, _) => match (b, int(0), int(1)) {
                (Builtin::Minimum, Some(a), Some(b)) => {
                    Av::Int(I::new(a.lo.min(b.lo), a.hi.min(b.hi)))
                }
                (Builtin::Maximum, Some(a), Some(b)) => {
                    Av::Int(I::new(a.lo.max(b.lo), a.hi.max(b.hi)))
                }
                _ => Av::Any,
            },
            Op::Call(f, _, _) => {
                // Each argument goes into its parameter's claim.
                for (k, a) in args.iter().enumerate() {
                    self.store(Some(Target::Local(*f, k as u32)), *a, false);
                }
                self.claim(Target::Result(*f)).map_or(Av::Any, Av::Int)
            }
            Op::ReturnValue => {
                if let Some(f) = func {
                    self.store(Some(Target::Result(f)), last, false);
                }
                Av::Any
            }
            Op::Store(slot) | Op::Set(slot) | Op::Declare(slot, _) => {
                self.store(Self::target(func, *slot), last, false);
                Av::Any
            }
            Op::StoreIndex(slot, _) => {
                self.store(Self::target(func, *slot), last, true);
                Av::Any
            }
            // Anything else that changes a slot in place breaks its claim.
            Op::StorePath(slot, _)
            | Op::MapStore(slot)
            | Op::MethodInPlace(slot, _, _)
            | Op::ViewStore(slot, _, _) => {
                self.store(Self::target(func, *slot), Av::Any, false);
                Av::Any
            }
            Op::EachItem(_, _, item) | Op::OnValue(item) | Op::EachStart(item, _) => {
                self.store(Self::target(func, Slot::Local(*item)), Av::Any, false);
                Av::Any
            }
            Op::CounterReset(slot, _) | Op::CounterStep(slot) => {
                self.store(Self::target(func, Slot::Local(*slot)), Av::Any, false);
                Av::Any
            }
            _ => Av::Any,
        }
    }

    fn load(&self, func: Option<u32>, slot: Slot, element: bool) -> Av {
        let info = match (slot, func) {
            (Slot::Global(k), _) => self.ir.global_names.get(k as usize),
            (Slot::Local(k), Some(f)) => self.ir.funcs[f as usize].locals.get(k as usize),
            _ => None,
        };
        if let (Some(v), false) = (info.and_then(|s| s.konst), element) {
            return Av::Int(I::point(v));
        }
        let Some(c) = Self::target(func, slot).and_then(|t| self.claim(t)) else {
            return Av::Any;
        };
        let array = info.is_some_and(|s| matches!(s.ty, Type::Array(..)));
        match (array, element) {
            (true, false) => Av::Elems(c),
            _ => Av::Int(c),
        }
    }
}

/// The checker's verdict in words, one line each.
pub fn summary(v: &Verdict) -> String {
    let mut out = format!(
        "{} obligation(s): {} re-verified by the checker, {} not\n",
        v.obligations,
        v.verified,
        v.obligations - v.verified
    );
    for (kind, n) in &v.unverified {
        let _ = writeln!(out, "  not re-verified: {kind} {n}");
    }
    let _ = writeln!(
        out,
        "{} decided line(s): {} replayed",
        v.decided, v.replayed
    );
    let _ = writeln!(
        out,
        "{} claim(s): {} kept, {} the checker couldn't keep{}",
        v.claims,
        v.claims - v.dropped.len(),
        v.dropped.len(),
        if v.dropped.is_empty() {
            String::new()
        } else {
            format!(" ({})", v.dropped.join(", "))
        }
    );
    out
}

/// `lane proof <file.lane> --main <procedure> [-o <file.proof>] [--check
/// <file.proof>]`: write the certificate of the build from `procedure`,
/// then check it (or check a certificate written before).
pub fn command(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    let mut file = None;
    let mut entry = None;
    let mut output = None;
    let mut given = None;
    let mut k = 0;
    while k < args.len() {
        match args[k].as_str() {
            "--main" => {
                entry = args.get(k + 1).cloned();
                k += 1;
            }
            "-o" => {
                output = args.get(k + 1).cloned();
                k += 1;
            }
            "--check" => {
                given = args.get(k + 1).cloned();
                k += 1;
            }
            f => file = Some(f.to_string()),
        }
        k += 1;
    }
    let (Some(file), Some(entry)) = (file, entry) else {
        eprintln!("usage: lane proof <file.lane> --main <procedure> [-o <file.proof>] [--check <file.proof>]");
        return ExitCode::from(crate::diag::exit::USAGE);
    };
    let source = match std::fs::read_to_string(&file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(crate::diag::exit::NO_INPUT);
        }
    };
    let loaded = match crate::project::load(std::path::Path::new(&file), &source) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(crate::diag::exit::NO_INPUT);
        }
    };
    for d in &loaded.diags {
        eprint!("{}", loaded.sources.render(d));
    }
    if loaded
        .diags
        .iter()
        .any(|d| d.severity == crate::diag::Severity::Error)
    {
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    // `--main check` names the bakery's start `check` (LN-1107).
    let entry = loaded.entry(Some(&entry)).unwrap_or(entry);
    if let Err(d) = crate::start::find(&loaded.program, &entry) {
        eprint!("{}", loaded.sources.render(&d));
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    let ir = crate::ir::lower(&loaded.program);
    let text = crate::ir::print_with(&ir, &crate::ir_header(&loaded, &entry));
    let file_of = |s: crate::span::Span| {
        loaded
            .sources
            .files
            .get(s.file as usize)
            .map_or(String::new(), |f| f.path.clone())
    };
    let cert_text = match &given {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("cannot read `{path}`: {e}");
                return ExitCode::from(crate::diag::exit::NO_INPUT);
            }
        },
        None => write(
            &ir,
            &text,
            &entry,
            &loaded.program.ranges.contracts,
            &file_of,
        ),
    };
    if given.is_none() {
        let path = output.unwrap_or_else(|| {
            std::path::Path::new(&file)
                .with_extension("proof")
                .to_string_lossy()
                .into_owned()
        });
        if let Err(e) = std::fs::write(&path, &cert_text) {
            eprintln!("error: cannot write {path}: {e}");
            return ExitCode::from(crate::diag::exit::CANT_CREATE);
        }
        eprintln!("wrote {path}");
    }
    match read(&cert_text).and_then(|c| check(&ir, &text, &c)) {
        Ok(v) => {
            print!("{}", summary(&v));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("certificate refused: {e}");
            ExitCode::from(crate::diag::exit::COMPILE)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_the_standard_vectors() {
        assert_eq!(
            sha256(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    fn certified(src: &str) -> (Program, String, String) {
        let (program, diags) = crate::front_end(src);
        assert!(
            diags
                .iter()
                .all(|d| d.severity != crate::diag::Severity::Error),
            "{diags:?}"
        );
        let ir = crate::ir::lower(&program);
        let text = crate::ir::print(&ir, "main.lane", "main");
        let cert = write(&ir, &text, "main", &program.ranges.contracts, &|_| {
            "main.lane".to_string()
        });
        (ir, text, cert)
    }

    const SRC: &str = "constant LIMIT__COUNT_I := 10__count_i;

function scaled__count_i(x__count_i range 0 .. 100__count_i) range 0 .. 1_000__count_i {
    return x__count_i * LIMIT__COUNT_I;
} end scaled__count_i;

procedure main(void) {
    variable xs__count_i[4__count_i] range 0 .. 9__count_i := { all := 0 };
    variable i__count_i range 0 .. 3__count_i := 0;
    xs__count_i[first + i__count_i] := LIMIT__COUNT_I - 1__count_i;
    write_output(\"{scaled__count_i(xs__count_i[first + i__count_i])}\");
    return;
} end main;
";

    #[test]
    fn a_certificate_reads_back_and_its_proofs_re_verify() {
        let (ir, text, cert) = certified(SRC);
        assert!(cert.starts_with("lane-proof 1\nir sha256:"), "{cert}");
        let c = read(&cert).unwrap();
        assert!(!c.obligations.is_empty(), "{cert}");
        assert!(!c.claims.is_empty(), "{cert}");
        let v = check(&ir, &text, &c).unwrap();
        assert!(v.dropped.is_empty(), "{v:?}\n{cert}");
        assert_eq!(v.verified, v.obligations, "{v:?}\n{cert}");
    }

    #[test]
    fn a_certificate_for_other_ir_or_with_a_wrong_claim_is_refused() {
        let (ir, text, cert) = certified(SRC);
        let c = read(&cert).unwrap();
        assert!(check(&ir, &format!("{text} "), &c).is_err());
        let wrong = cert.replacen("range 0..100", "range 0..99", 1);
        assert!(read(&wrong).and_then(|c| check(&ir, &text, &c)).is_err());
        assert!(read("lane-proof 2\n").is_err());
    }

    #[test]
    fn a_claim_a_store_breaks_is_dropped() {
        // `range ?` grows by a loop the checker's domain can't bound: the
        // calculated range is dropped, and what rests on it isn't
        // re-verified, but the certificate stands.
        let src = "constant LIMIT__COUNT_I := 10__count_i;

procedure main(void) {
    variable n__count_i range ? := 0;
    start loop_n if loop_n.restarts() < LIMIT__COUNT_I {
        n__count_i := n__count_i + 1__count_i;
        restart loop_n;
    } end loop_n;
    start context_written_1 {
        constant SHOWN_1__COUNT_I := n__count_i + 1__count_i;
        write_output(\"{SHOWN_1__COUNT_I}\");
        leave context_written_1;
    } end context_written_1;
    return;
} end main;
";
        let (ir, text, cert) = certified(src);
        let v = check(&ir, &text, &read(&cert).unwrap()).unwrap();
        assert!(!v.dropped.is_empty(), "{v:?}\n{cert}");
        assert!(v.verified < v.obligations, "{v:?}\n{cert}");
    }

    /// Every Advent of Code day's certificate reads back and checks: its
    /// claims are the IR's, and some of its proofs re-verify. The totals
    /// are printed, for the design notes (5.2a).
    #[test]
    fn every_advent_of_code_certificate_checks() {
        let Some(root) = crate::test_projects::project_dir("advent-of-code") else {
            return;
        };
        let (mut days, mut obligations, mut verified, mut decided) = (0, 0, 0, 0);
        for year in ["2015", "2016"] {
            let mut files: Vec<_> = std::fs::read_dir(root.join(year))
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.extension().is_some_and(|x| x == "lane"))
                .collect();
            files.sort();
            for path in files {
                let source = std::fs::read_to_string(&path).unwrap();
                let loaded = crate::project::load(&path, &source).unwrap();
                if crate::start::find(&loaded.program, "solve").is_err() {
                    continue;
                }
                let ir = crate::ir::lower(&loaded.program);
                let text = crate::ir::print(&ir, "day.lane", "solve");
                let cert = write(
                    &ir,
                    &text,
                    "solve",
                    &loaded.program.ranges.contracts,
                    &|_| String::new(),
                );
                let v = read(&cert)
                    .and_then(|c| check(&ir, &text, &c))
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                days += 1;
                obligations += v.obligations;
                verified += v.verified;
                decided += v.decided;
                assert_eq!(v.replayed, v.decided, "{}", path.display());
            }
        }
        println!(
            "{days} days: {verified} of {obligations} obligations re-verified; {decided} decided lines replayed"
        );
        assert!(days >= 50, "{days}");
        assert!(verified > 0);
        assert!(decided > 0);
    }
}
