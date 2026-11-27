//! The reference card (`language/docs/reference-card.md`, LN-480) shows
//! only Lane that the compiler accepts today: every code block on it is
//! written into one project and each `.lane` file passes `lane check`
//! with no error and no warning, and its complete program runs as the
//! card says.
//!
//! A block whose first line is `// <file>` is written to that file (the
//! bakery, the recipe, the liner, and the complete program); any other
//! `recipe` block is `cardN.recipe` and any other `lane` block
//! `snippetN.lane`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The card's fenced blocks: (language, text).
fn blocks(card: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut open: Option<(String, String)> = None;
    for line in card.lines() {
        match (&mut open, line.strip_prefix("```")) {
            (None, Some(lang)) => open = Some((lang.to_string(), String::new())),
            (Some(_), Some("")) => found.push(open.take().unwrap()),
            (Some((_, text)), _) => {
                text.push_str(line);
                text.push('\n');
            }
            (None, None) => {}
        }
    }
    assert!(open.is_none(), "the card has a block with no closing fence");
    found
}

/// The file a block is written to, or none for a block that isn't code.
fn file_name(lang: &str, text: &str, recipes: &mut usize, lanes: &mut usize) -> Option<String> {
    let first = text.lines().next().unwrap_or("");
    if let Some(name) = first.strip_prefix("// ") {
        let name = name.split([' ', ':']).next().unwrap();
        if [".bakery", ".recipe", ".liner", ".lane"]
            .iter()
            .any(|e| name.ends_with(e))
        {
            return Some(name.to_string());
        }
    }
    match lang {
        "recipe" => {
            *recipes += 1;
            Some(format!("card{recipes}.recipe"))
        }
        "lane" => {
            *lanes += 1;
            Some(format!("snippet{lanes:02}.lane"))
        }
        _ => None,
    }
}

fn lane(dir: &Path, args: &[&str]) -> (String, String, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run lane");
    (
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
        out.status.code().unwrap_or(-1),
    )
}

#[test]
fn every_code_block_on_the_reference_card_checks() {
    let card_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/reference-card.md");
    let card = std::fs::read_to_string(&card_path).expect("read the reference card");
    let dir = std::env::temp_dir().join(format!("lane-card-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let (mut recipes, mut lanes) = (0, 0);
    let mut programs = Vec::new();
    for (lang, text) in blocks(&card) {
        let Some(name) = file_name(&lang, &text, &mut recipes, &mut lanes) else {
            continue;
        };
        assert!(
            !dir.join(&name).exists(),
            "two blocks on the card write {name}"
        );
        std::fs::write(dir.join(&name), &text).unwrap();
        if name.ends_with(".lane") {
            programs.push(name);
        }
    }
    assert!(
        programs.len() >= 8,
        "the card's code blocks were not found: {programs:?}"
    );

    let mut failures = Vec::new();
    for name in &programs {
        let (out, err, code) = lane(&dir, &["check", name]);
        if code != 0 || out.contains("warning[") || err.contains("warning[") {
            failures.push(format!("{name}:\n{out}{err}"));
        }
    }

    let (out, err, code) = lane(&dir, &["run", "flights.lane"]);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        failures.is_empty(),
        "code on the reference card doesn't check:\n{}",
        failures.join("\n")
    );
    assert_eq!(
        out, "9561 km = 9561000 m\n",
        "the complete program's output"
    );
    assert_eq!(
        err, "line SFO x is malformed\n",
        "the complete program's errors"
    );
    assert_eq!(code, 1, "the complete program's exit status");
}
