//! `lane fpga --report` (LN-2059): the design synthesized by Yosys and
//! placed and routed by nextpnr for each part, when they are installed,
//! with the cells it takes and the clock it runs at; otherwise the logic
//! depth estimate alone. Also the parts a clock target is estimated for
//! (`--clock`, LN-1808).
//!
//! The tools are found as `$LANE_YOSYS`, `$LANE_NEXTPNR_ICE40` and
//! `$LANE_NEXTPNR_ECP5`, on the path (`yosys`, `nextpnr-ice40`, or
//! YoWASP's `yowasp-` builds), or in Python's user scripts folder, where
//! `pip install --user yowasp-yosys yowasp-nextpnr-ice40
//! yowasp-nextpnr-ecp5` puts them.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Family {
    Ice40,
    Ecp5,
}

/// A part to report on, or to estimate a clock target for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub name: &'static str,
    pub family: Family,
    /// nextpnr's arguments for the device and package.
    pub pnr: &'static [&'static str],
    /// The estimate's delay: a cycle's fixed part (the clock to the
    /// register, the state's decoding, the setup) and each level of
    /// logic with its routing. Fitted to nextpnr's results for the
    /// examples of design notes 13.12, from 3 to 24 levels: within about
    /// a quarter for most, but the routing of a small design varies.
    pub overhead_ns: f64,
    pub ns_per_level: f64,
}

pub const PARTS: &[Part] = &[
    Part {
        name: "ice40-up5k",
        family: Family::Ice40,
        pnr: &["--up5k", "--package", "sg48"],
        overhead_ns: 8.0,
        ns_per_level: 2.9,
    },
    Part {
        name: "ice40-hx8k",
        family: Family::Ice40,
        pnr: &["--hx8k", "--package", "ct256"],
        overhead_ns: 6.0,
        ns_per_level: 2.3,
    },
    Part {
        name: "ecp5-25k",
        family: Family::Ecp5,
        pnr: &["--25k", "--package", "CABGA256"],
        overhead_ns: 3.0,
        ns_per_level: 1.2,
    },
    Part {
        name: "ecp5-85k",
        family: Family::Ecp5,
        pnr: &["--85k", "--package", "CABGA381"],
        overhead_ns: 3.0,
        ns_per_level: 1.2,
    },
];

pub fn part(name: &str) -> Option<Part> {
    PARTS
        .iter()
        .copied()
        .find(|p| p.name.eq_ignore_ascii_case(name))
}

/// A clock target, `50MHz`, `50 MHz`, `500kHz` or `20ns`, in MHz.
pub fn parse_clock(text: &str) -> Option<f64> {
    let t = text.trim().to_ascii_lowercase().replace([' ', '_'], "");
    let (num, scale) = if let Some(n) = t.strip_suffix("mhz") {
        (n, 1.0)
    } else if let Some(n) = t.strip_suffix("khz") {
        (n, 0.001)
    } else if let Some(n) = t.strip_suffix("ghz") {
        (n, 1000.0)
    } else if let Some(n) = t.strip_suffix("ns") {
        let ns: f64 = n.parse().ok()?;
        return (ns > 0.0).then(|| 1000.0 / ns);
    } else {
        return None;
    };
    let v: f64 = num.parse().ok()?;
    (v > 0.0 && v.is_finite()).then_some(v * scale)
}

/// A tool, if it can be found and runs.
fn find(env: &str, names: &[&str], version: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var(env) {
        candidates.push(PathBuf::from(p));
    }
    for n in names {
        candidates.push(PathBuf::from(n));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        if let Ok(entries) = std::fs::read_dir(PathBuf::from(appdata).join("Python")) {
            for e in entries.flatten() {
                for n in names.iter().filter(|n| n.starts_with("yowasp")) {
                    candidates.push(e.path().join("Scripts").join(format!("{n}.exe")));
                }
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        for n in names.iter().filter(|n| n.starts_with("yowasp")) {
            candidates.push(PathBuf::from(&home).join(".local/bin").join(n));
        }
    }
    candidates.into_iter().find(|c| {
        std::process::Command::new(c)
            .arg(version)
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

pub fn yosys() -> Option<PathBuf> {
    find("LANE_YOSYS", &["yosys", "yowasp-yosys"], "-V")
}

fn nextpnr(family: Family) -> Option<PathBuf> {
    match family {
        Family::Ice40 => find(
            "LANE_NEXTPNR_ICE40",
            &["nextpnr-ice40", "yowasp-nextpnr-ice40"],
            "--version",
        ),
        Family::Ecp5 => find(
            "LANE_NEXTPNR_ECP5",
            &["nextpnr-ecp5", "yowasp-nextpnr-ecp5"],
            "--version",
        ),
    }
}

/// The cells a design takes, from Yosys's `stat`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cells {
    pub luts: u64,
    pub carries: u64,
    pub ffs: u64,
    pub block_ram: u64,
    /// ECP5's distributed RAM (`TRELLIS_DPR16X4`), 16 words of 4 bits.
    pub lut_ram: u64,
    pub dsps: u64,
}

/// Reads Yosys's `stat`: each line a count and a cell type.
pub fn parse_stat(text: &str) -> Cells {
    let mut c = Cells::default();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let (Some(n), Some(cell), None) = (words.next(), words.next(), words.next()) else {
            continue;
        };
        let Ok(n) = n.parse::<u64>() else {
            continue;
        };
        match cell {
            "SB_LUT4" | "LUT4" => c.luts += n,
            "SB_CARRY" | "CCU2C" => c.carries += n,
            "SB_RAM40_4K" | "DP16KD" | "PDPW16KD" => c.block_ram += n,
            "TRELLIS_DPR16X4" => c.lut_ram += n,
            "SB_MAC16" | "MULT18X18D" => c.dsps += n,
            _ if cell.starts_with("SB_DFF") || cell == "TRELLIS_FF" => c.ffs += n,
            _ => {}
        }
    }
    c
}

/// What nextpnr's log says of timing: the clock's highest frequency, or,
/// with no clock, the longest delay from an input to an output.
#[derive(Clone, Debug, PartialEq)]
pub enum Timing {
    Mhz(f64),
    Delay(f64),
    None,
}

/// Reads nextpnr's log: its last `Max frequency` line (after routing),
/// or its longest `Max delay` with no clock.
pub fn parse_pnr(text: &str) -> Timing {
    let mut mhz = None;
    let mut delay: Option<f64> = None;
    for line in text.lines() {
        if let Some(i) = line.find("Max frequency for clock") {
            let rest = &line[i..];
            if let Some(colon) = rest.find("': ") {
                let v = rest[colon + 3..].split_whitespace().next();
                if let Some(v) = v.and_then(|v| v.parse::<f64>().ok()) {
                    mhz = Some(v);
                }
            }
        } else if line.contains("Max delay <async>") && line.matches("<async>").count() == 2 {
            if let Some(v) = line
                .rsplit(':')
                .next()
                .and_then(|r| r.split_whitespace().next())
                .and_then(|v| v.parse::<f64>().ok())
            {
                delay = Some(v);
            }
        }
    }
    match (mhz, delay) {
        (Some(m), _) => Timing::Mhz(m),
        (None, Some(d)) => Timing::Delay(d),
        _ => Timing::None,
    }
}

/// One part's line of the report.
pub struct PartReport {
    pub part: Part,
    pub cells: Option<Cells>,
    pub timing: Timing,
    /// Why a step didn't run or failed.
    pub problem: Option<String>,
}

/// Synthesizes and places the Verilog for each part, in a fresh folder
/// that is removed afterwards. `None` when Yosys isn't found.
pub fn run(
    verilog: &str,
    top: &str,
    parts: &[Part],
    clock_mhz: Option<f64>,
) -> Option<Vec<PartReport>> {
    let y = yosys()?;
    let dir = std::env::temp_dir().join(format!("lane-fpga-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(dir.join("design.v"), verilog).ok()?;
    let mut out = Vec::new();
    for p in parts {
        let synth = match p.family {
            Family::Ice40 => "synth_ice40",
            Family::Ecp5 => "synth_ecp5",
        };
        let json = format!("{}.json", p.name);
        let stat = format!("{}.stat.txt", p.name);
        let script = format!(
            "read_verilog design.v; {synth} -top {top} -json {json}; tee -q -o {stat} stat"
        );
        let r = std::process::Command::new(&y)
            .args(["-q", "-p", &script])
            .current_dir(&dir)
            .output();
        let ok = r.as_ref().is_ok_and(|o| o.status.success());
        if !ok {
            let why = r
                .map(|o| {
                    let text = String::from_utf8_lossy(&o.stderr).to_string()
                        + &String::from_utf8_lossy(&o.stdout);
                    text.lines()
                        .rfind(|l| l.contains("ERROR"))
                        .unwrap_or("failed")
                        .trim()
                        .to_string()
                })
                .unwrap_or_else(|e| e.to_string());
            out.push(PartReport {
                part: *p,
                cells: None,
                timing: Timing::None,
                problem: Some(format!("Yosys: {why}")),
            });
            continue;
        }
        let cells = std::fs::read_to_string(dir.join(&stat))
            .ok()
            .map(|t| parse_stat(&t));
        let Some(pnr) = nextpnr(p.family) else {
            out.push(PartReport {
                part: *p,
                cells,
                timing: Timing::None,
                problem: Some("nextpnr not found, so no clock rate".to_string()),
            });
            continue;
        };
        let log = format!("{}.pnr.txt", p.name);
        let freq = format!("{}", clock_mhz.unwrap_or(12.0));
        let mut args: Vec<&str> = p.pnr.to_vec();
        args.extend(["--json", &json, "--freq", &freq, "--quiet", "--log", &log]);
        let r = std::process::Command::new(&pnr)
            .args(&args)
            .current_dir(&dir)
            .output();
        let text = std::fs::read_to_string(dir.join(&log)).unwrap_or_default();
        // nextpnr fails when the clock misses `--freq`, after placing and
        // routing: its timing is still the answer.
        let timing = parse_pnr(&text);
        let placed = r.as_ref().is_ok_and(|o| o.status.success()) || timing != Timing::None;
        let problem = if placed {
            None
        } else {
            let why = text
                .lines()
                .rfind(|l| l.starts_with("ERROR"))
                .map(|l| l.trim().to_string())
                .unwrap_or_else(|| "failed".to_string());
            Some(format!("nextpnr: {why}"))
        };
        out.push(PartReport {
            part: *p,
            cells,
            timing: if placed {
                parse_pnr(&text)
            } else {
                Timing::None
            },
            problem,
        });
    }
    let _ = std::fs::remove_dir_all(&dir);
    Some(out)
}

/// The report's text: a line a part, then the estimate, then the clock
/// target's verdict.
pub fn text(
    top: &str,
    parts: Option<&[PartReport]>,
    estimate: &str,
    clock_mhz: Option<f64>,
) -> String {
    let mut t = format!("Report for `{top}`:\n");
    match parts {
        None => t.push_str(
            "  Yosys not found (pip install --user yowasp-yosys, or set LANE_YOSYS): the estimate alone.\n",
        ),
        Some(parts) => {
            for r in parts {
                let mut line = format!("  {}:", r.part.name);
                if let Some(c) = &r.cells {
                    let carry = match r.part.family {
                        Family::Ice40 => "SB_CARRY",
                        Family::Ecp5 => "CCU2C",
                    };
                    line.push_str(&format!(
                        " {} LUT4, {} {carry}, {} FF, {} block RAM",
                        c.luts, c.carries, c.ffs, c.block_ram
                    ));
                    if c.lut_ram > 0 {
                        line.push_str(&format!(", {} LUT RAM", c.lut_ram));
                    }
                    line.push_str(&format!(", {} DSP", c.dsps));
                }
                match r.timing {
                    Timing::Mhz(m) => {
                        line.push_str(&format!("; {m:.2} MHz"));
                        if let Some(target) = clock_mhz {
                            line.push_str(if m >= target {
                                " (meets the target)"
                            } else {
                                " (misses the target)"
                            });
                        }
                    }
                    Timing::Delay(d) => line.push_str(&format!("; {d:.2} ns from the inputs to the result")),
                    Timing::None => {}
                }
                if let Some(p) = &r.problem {
                    line.push_str(&format!("; {p}"));
                }
                t.push_str(&line);
                t.push('\n');
            }
        }
    }
    t.push_str(&format!("  {estimate}\n"));
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_target_is_read_in_mhz() {
        assert_eq!(parse_clock("50MHz"), Some(50.0));
        assert_eq!(parse_clock("12.5 MHz"), Some(12.5));
        assert_eq!(parse_clock("500kHz"), Some(0.5));
        assert_eq!(parse_clock("20ns"), Some(50.0));
        assert_eq!(parse_clock("50"), None);
        assert_eq!(parse_clock("-5MHz"), None);
    }

    #[test]
    fn yosys_stat_and_nextpnr_logs_are_read() {
        let stat = "      189 cells\n       64   SB_CARRY\n       12   SB_DFFE\n        9   SB_DFFESR\n      102   SB_LUT4\n        1   SB_RAM40_4K\n";
        let c = parse_stat(stat);
        assert_eq!(
            (c.luts, c.carries, c.ffs, c.block_ram, c.dsps),
            (102, 64, 21, 1, 0)
        );
        let log = "Info: Max frequency for clock 'clock$SB_IO_IN_$glb_clk': 10.10 MHz (PASS at 12.00 MHz)\nInfo: Max frequency for clock 'clock$SB_IO_IN_$glb_clk': 12.78 MHz (PASS at 12.00 MHz)\nInfo: Max delay <async>                         -> posedge clock: 12.54 ns\n";
        assert_eq!(parse_pnr(log), Timing::Mhz(12.78));
        let comb = "Info: Max delay <async> -> <async>: 25.30 ns\n";
        assert_eq!(parse_pnr(comb), Timing::Delay(25.3));
    }
}
