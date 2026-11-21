//! Loading a program with its project: the bakery that marks the project
//! root, the recipes that apply to each file, and the modules it imports
//! (R26, R43).
//!
//! - **Project root.** The nearest folder at or above the program's that
//!   holds `lane.bakery`. For now the bakery only marks the root: it may be
//!   empty or hold comments. Without one, a program has no project, and a
//!   `use` line is an error (L0841).
//! - **Recipes** apply to their folder and every folder below it: a file
//!   reads the recipes of its own folder and of each folder above it up to
//!   the root (without a root, only its own folder's).
//! - **Modules.** `use local common.parsing { a, b };` reads
//!   `<root>/common/parsing.lane` (the body) and `<root>/common/parsing.liner`
//!   (the spec). The spec holds the public constants and the signatures of
//!   the public functions and procedures, with their contracts; the body
//!   must match it (L0848), and everything else in the body is private.
//!   Each module is checked once, on its own, with its own recipes and
//!   imports. An importer checks against the imported signatures only.
//! - **Rules.** Every imported item is listed and must be public (L0843);
//!   no cycles (L0844, naming the cycle); no unused imports (L0845); an
//!   imported name may not clash with a local one, in any case (L0846);
//!   `use lib` needs pinned libraries, which are not supported yet (L0847).
//!   A record, choice, outcome, named text type, or unit that an imported
//!   signature names must come from a recipe the importer reads too, so
//!   both sides mean the same type (L0849).
//! - **Running.** Every module's items are merged into one program, modules
//!   first, in the order they finished loading (a module before its
//!   importers). Items the program itself imports keep their names; every
//!   other module item is renamed `module:name` (`common.parsing:helper`),
//!   which no Lane name can spell, so private names never meet. All three
//!   engines and the native back end then run one ordinary program, and
//!   every span still says which file it came from.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::names;
use crate::span::Span;
use crate::walk::{self, VisitMut};
use crate::{check_parsed, lex_file, parse_file, parser, Parsed, Recipe};

/// The file whose presence marks a project's root folder.
pub const BAKERY: &str = "lane.bakery";

/// One source file of a program, as diagnostics show it.
#[derive(Debug, Clone)]
pub struct SourceFile {
    pub path: String,
    pub source: String,
}

/// Every file a program was loaded from: `files[n]` is the file of spans
/// whose `file` is `n` (0 is the program itself), and `recipes` holds the
/// recipes (and the bakery), which diagnostics name in `Diagnostic::file`.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    pub files: Vec<SourceFile>,
    pub recipes: Vec<Recipe>,
}

impl Sources {
    /// The file a diagnostic is in, and its text.
    pub fn file_of<'a>(&'a self, d: &'a Diagnostic) -> (&'a str, &'a str) {
        if let Some(f) = &d.file {
            let text = self
                .recipes
                .iter()
                .find(|r| r.file == *f)
                .map_or("", |r| r.source.as_str());
            return (f.as_str(), text);
        }
        let file = self.files.get(d.span.file as usize).or(self.files.first());
        match file {
            Some(f) => (f.path.as_str(), f.source.as_str()),
            None => ("", ""),
        }
    }

    pub fn render(&self, d: &Diagnostic) -> String {
        let (file, text) = self.file_of(d);
        crate::diag::render_human(d, file, text)
    }

    /// (path, text) of every source file, numbered as spans number them.
    pub fn file_table(&self) -> Vec<(String, String)> {
        self.files
            .iter()
            .map(|f| (f.path.clone(), f.source.clone()))
            .collect()
    }
}

/// A program loaded with its project, checked, and ready to run: its own
/// items and every module's, merged.
pub struct Loaded {
    pub program: Program,
    pub diags: Vec<Diagnostic>,
    pub sources: Sources,
}

/// L0841: a `use` line in a program without a project root.
/// The number of the next source file: spans hold it in 16 bits (LN-356).
fn file_id(count: usize) -> Result<u16, String> {
    u16::try_from(count)
        .map_err(|_| format!("a program can read at most {} source files", u16::MAX))
}

pub fn no_root(span: Span) -> Diagnostic {
    Diagnostic::error(
        "L0841",
        span,
        format!("`use` needs a project root, and no `{BAKERY}` was found in this folder or above it"),
    )
    .with_help(format!(
        "create an empty `{BAKERY}` file in the project's top folder; `use local a.b` then reads `a/b.lane` and `a/b.liner` from there"
    ))
}

/// A module after it was checked.
struct Module {
    /// Its checked and lowered items, as the module names them.
    program: Program,
    /// Its public items (the spec's functions, procedures, and constants).
    public: Vec<Item>,
    /// The items it imports: (module, lowercased name).
    imports: Vec<(String, String)>,
    /// What its recipes declare (types and units, lowercased) and in which
    /// recipe file.
    declared: HashMap<String, String>,
}

struct Loader {
    sources: Sources,
    /// The root folder: as shown in messages, and its canonical path.
    root: Option<(PathBuf, PathBuf)>,
    /// The canonical path of each recipe file, by the name shown.
    canonical: HashMap<String, PathBuf>,
    /// Modules by path (`common.parsing`); `None` if it failed to load.
    modules: HashMap<String, Option<Rc<Module>>>,
    /// Modules in the order they finished loading.
    order: Vec<String>,
    /// Modules being loaded, outermost first (for cycles).
    stack: Vec<String>,
    diags: Vec<Diagnostic>,
}

/// Load the program in `path` (whose text is `source`) with its project:
/// find the root, read the recipes, load and check every module it
/// imports, check the program, and merge everything into one program.
/// `Err` is a file that can't be read.
pub fn load(path: &Path, source: &str) -> Result<Loaded, String> {
    let shown_dir = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let dir = canonical_dir(&shown_dir)?;
    let mut ld = Loader {
        sources: Sources {
            files: vec![SourceFile {
                path: path.display().to_string(),
                source: source.to_string(),
            }],
            recipes: Vec::new(),
        },
        root: None,
        canonical: HashMap::new(),
        modules: HashMap::new(),
        order: Vec::new(),
        stack: Vec::new(),
        diags: Vec::new(),
    };
    ld.find_root(&shown_dir, &dir)?;
    let recipes = ld.recipes_for(&shown_dir, &dir)?;
    let mut parsed = parse_file(source, 0);
    // A module's body checked on its own (`lane check common/parsing.lane`)
    // is checked with its spec, as its importers see it.
    let spec_path = path.with_extension("liner");
    if spec_path.is_file() {
        let spec_text = std::fs::read_to_string(&spec_path)
            .map_err(|e| format!("cannot read `{}`: {e}", spec_path.display()))?;
        let spec_id = file_id(ld.sources.files.len())?;
        ld.sources.files.push(SourceFile {
            path: spec_path.display().to_string(),
            source: spec_text.clone(),
        });
        let spec = parse_spec(&spec_text, spec_id, &mut ld.diags);
        ld.match_spec(&spec, &parsed);
        let mut items: Vec<Item> = spec
            .into_iter()
            .filter(|i| matches!(i, Item::Decl(_)))
            .collect();
        items.append(&mut parsed.program.items);
        parsed.program.items = items;
    }
    let uses = parsed.program.uses.clone();
    let (imported, resolved) = ld.resolve(&uses, &recipes)?;
    let (program, mut diags) = check_parsed(parsed, &recipes, imported);
    diags.extend(unused(&program, &resolved));
    let root_imports: HashSet<(String, String)> = resolved
        .iter()
        .map(|r| (r.module.clone(), r.name.norm.clone()))
        .collect();
    let program = ld.merge(program, &root_imports);
    let mut all = std::mem::take(&mut ld.diags);
    all.append(&mut diags);
    all.sort_by_key(|d| (d.file.clone(), d.span.file, d.span.line, d.span.col));
    all.dedup_by(|a, b| {
        a.code == b.code && a.file == b.file && a.span == b.span && a.message == b.message
    });
    Ok(Loaded {
        program,
        diags: all,
        sources: ld.sources,
    })
}

fn canonical_dir(shown: &Path) -> Result<PathBuf, String> {
    let at = if shown.as_os_str().is_empty() {
        Path::new(".")
    } else {
        shown
    };
    std::fs::canonicalize(at).map_err(|e| format!("cannot read folder `{}`: {e}", at.display()))
}

/// The folder above `shown`, as messages show it.
fn shown_parent(shown: &Path) -> PathBuf {
    let last = shown.components().next_back();
    match last {
        None | Some(Component::CurDir) | Some(Component::ParentDir) => shown.join(".."),
        _ => shown.parent().unwrap_or(Path::new("")).to_path_buf(),
    }
}

/// An item the importer named in a `use` line, found in its module.
struct Resolved {
    module: String,
    name: Name,
}

impl Loader {
    /// The nearest folder at or above `dir` that holds the bakery.
    fn find_root(&mut self, shown_dir: &Path, dir: &Path) -> Result<(), String> {
        let (mut shown, mut at) = (shown_dir.to_path_buf(), dir.to_path_buf());
        loop {
            let bakery = at.join(BAKERY);
            if bakery.is_file() {
                let text = std::fs::read_to_string(&bakery)
                    .map_err(|e| format!("cannot read `{}`: {e}", bakery.display()))?;
                let file = shown.join(BAKERY).display().to_string();
                self.check_bakery(&file, &text);
                self.sources.recipes.push(Recipe { file, source: text });
                self.root = Some((shown, at));
                return Ok(());
            }
            match at.parent() {
                Some(p) => {
                    at = p.to_path_buf();
                    shown = shown_parent(&shown);
                }
                None => return Ok(()),
            }
        }
    }

    /// For now a bakery only marks the root: comments, nothing else.
    fn check_bakery(&mut self, file: &str, text: &str) {
        let mut diags = Vec::new();
        let tokens = crate::lexer::lex(text, &mut diags, &mut Vec::new());
        if let Some(t) = tokens.iter().find(|t| t.tok != crate::lexer::Tok::Eof) {
            diags.push(
                Diagnostic::error(
                    "L0841",
                    t.span,
                    format!("`{BAKERY}` holds only comments for now"),
                )
                .with_help("it marks the project's root folder; pinned libraries, targets, and variants come later (R34)"),
            );
        }
        for mut d in diags {
            d.file = Some(file.to_string());
            self.diags.push(d);
        }
    }

    /// The recipes that apply to files in `dir`: its own, then those of
    /// each folder above it up to the root, each folder's in file-name
    /// order. Without a root, only its own folder's.
    fn recipes_for(&mut self, shown_dir: &Path, dir: &Path) -> Result<Vec<Recipe>, String> {
        let mut folders = vec![(shown_dir.to_path_buf(), dir.to_path_buf())];
        if let Some((_, root)) = &self.root {
            let (mut shown, mut at) = (shown_dir.to_path_buf(), dir.to_path_buf());
            while at != *root && at.starts_with(root) {
                let Some(p) = at.parent() else { break };
                at = p.to_path_buf();
                shown = shown_parent(&shown);
                folders.push((shown.clone(), at.clone()));
            }
        }
        folders.reverse();
        let mut recipes = Vec::new();
        for (shown, at) in folders {
            let entries = std::fs::read_dir(&at)
                .map_err(|e| format!("cannot list `{}`: {e}", at.display()))?;
            let mut paths: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "recipe"))
                .collect();
            paths.sort();
            for p in paths {
                let source = std::fs::read_to_string(&p)
                    .map_err(|e| format!("cannot read `{}`: {e}", p.display()))?;
                let file = shown
                    .join(p.file_name().unwrap_or_default())
                    .display()
                    .to_string();
                self.canonical.insert(file.clone(), p.clone());
                if !self.sources.recipes.iter().any(|r| r.file == file) {
                    self.sources.recipes.push(Recipe {
                        file: file.clone(),
                        source: source.clone(),
                    });
                }
                recipes.push(Recipe { file, source });
            }
        }
        Ok(recipes)
    }

    /// The recipe files `recipes` read, by canonical path.
    fn canonical_set(&self, recipes: &[Recipe]) -> HashSet<PathBuf> {
        recipes
            .iter()
            .filter_map(|r| self.canonical.get(&r.file).cloned())
            .collect()
    }

    /// Load the modules of `uses`, and find each listed item. Returns the
    /// imported items and what each `use` line named.
    fn resolve(
        &mut self,
        uses: &[Use],
        recipes: &[Recipe],
    ) -> Result<(Vec<Imported>, Vec<Resolved>), String> {
        let mut imported: Vec<Imported> = Vec::new();
        let mut resolved: Vec<Resolved> = Vec::new();
        let mine = self.canonical_set(recipes);
        for u in uses {
            if u.kind == UseKind::Lib {
                self.diags.push(
                    Diagnostic::error(
                        "L0847",
                        u.span,
                        format!(
                            "`use lib {}`: libraries need a bakery with pinned versions, which is not supported yet",
                            u.module()
                        ),
                    )
                    .with_help("for now, put shared code in this project and import it with `use local`"),
                );
                continue;
            }
            if self.root.is_none() {
                self.diags.push(no_root(u.span));
                continue;
            }
            let module = u.module();
            let Some(m) = self.module(&module, u.span)? else {
                continue;
            };
            for item in &u.items {
                if resolved.iter().any(|r| r.name.norm == item.norm) {
                    let from = &resolved
                        .iter()
                        .find(|r| r.name.norm == item.norm)
                        .expect("found")
                        .module;
                    let (code, msg) = if *from == module {
                        ("L0843", format!("`{}` is imported twice", item.text))
                    } else {
                        (
                            "L0846",
                            format!(
                                "`{}` is imported from both `{from}` and `{module}` (names ignore case)",
                                item.text
                            ),
                        )
                    };
                    self.diags.push(
                        Diagnostic::error(code, item.span, msg)
                            .with_help("import each name once, from one module"),
                    );
                    continue;
                }
                let Some(found) = m.public.iter().find(|p| item_norm(p) == Some(&item.norm)) else {
                    let private = m
                        .program
                        .items
                        .iter()
                        .any(|p| item_norm(p) == Some(&item.norm));
                    let list: Vec<String> = m
                        .public
                        .iter()
                        .filter_map(item_text)
                        .map(|t| format!("`{t}`"))
                        .collect();
                    let msg = if private {
                        format!(
                            "`{}` is private to `{module}`: its `.liner` doesn't list it",
                            item.text
                        )
                    } else {
                        format!("`{module}` has no public `{}`", item.text)
                    };
                    let help = if private {
                        "add its signature to the module's `.liner` to make it public".to_string()
                    } else if list.is_empty() {
                        "the module's `.liner` lists nothing public".to_string()
                    } else {
                        format!("its `.liner` lists {}", list.join(", "))
                    };
                    self.diags
                        .push(Diagnostic::error("L0843", item.span, msg).with_help(help));
                    continue;
                };
                self.check_boundary(&m, found, item, &module, &mine);
                imported.push(Imported {
                    module: module.clone(),
                    item: found.clone(),
                });
                resolved.push(Resolved {
                    module: module.clone(),
                    name: item.clone(),
                });
            }
        }
        Ok((imported, resolved))
    }

    /// L0849: every type and unit an imported signature names comes from
    /// a recipe the importer reads too.
    fn check_boundary(
        &mut self,
        m: &Module,
        item: &Item,
        at: &Name,
        module: &str,
        mine: &HashSet<PathBuf>,
    ) {
        let mut words = Vec::new();
        match item {
            Item::Function(f) => {
                if f.result.is_some() {
                    words.extend(type_words(&f.name.norm));
                }
                for p in &f.params {
                    words.extend(type_words(&p.name.norm));
                }
            }
            Item::Decl(d) => words.extend(type_words(&d.name.norm)),
            _ => {}
        }
        for w in words {
            let Some(recipe) = m.declared.get(&w) else {
                continue;
            };
            // Every file reads the language's own recipe.
            let seen = recipe == crate::process::RECIPE_FILE
                || self.canonical.get(recipe).is_some_and(|c| mine.contains(c));
            if !seen {
                self.diags.push(
                    Diagnostic::error(
                        "L0849",
                        at.span,
                        format!(
                            "`{}` from `{module}` uses `{w}`, declared in `{recipe}`, which this file doesn't read",
                            at.text
                        ),
                    )
                    .with_help(
                        "recipes apply to their folder and the folders below it: declare the type or unit in a recipe in a folder above both the module and this file (the project root, for example)",
                    ),
                );
            }
        }
    }

    /// Load, check, and remember the module `module` (`common.parsing`),
    /// imported at `at`. `None` if it can't be used.
    fn module(&mut self, module: &str, at: Span) -> Result<Option<Rc<Module>>, String> {
        if let Some(k) = self.stack.iter().position(|m| m == module) {
            let mut cycle: Vec<String> = self.stack[k..].to_vec();
            cycle.push(module.to_string());
            self.diags.push(
                Diagnostic::error(
                    "L0844",
                    at,
                    format!("import cycle: {}", cycle.join(" -> ")),
                )
                .with_help("modules may not import each other in a circle: move what both need into a third module that imports neither"),
            );
            return Ok(None);
        }
        if let Some(done) = self.modules.get(module) {
            return Ok(done.clone());
        }
        let (root_shown, root) = self.root.clone().expect("checked by the caller");
        let parts: Vec<&str> = module.split('.').collect();
        let (mut shown_dir, mut dir) = (root_shown.clone(), root.clone());
        for p in &parts[..parts.len() - 1] {
            shown_dir = shown_dir.join(p);
            dir = dir.join(p);
        }
        let last = parts[parts.len() - 1];
        let body_path = dir.join(format!("{last}.lane"));
        let spec_path = dir.join(format!("{last}.liner"));
        let body_shown = shown_dir.join(format!("{last}.lane")).display().to_string();
        let spec_shown = shown_dir
            .join(format!("{last}.liner"))
            .display()
            .to_string();
        let mut missing = Vec::new();
        if !body_path.is_file() {
            missing.push(format!("its body `{body_shown}`"));
        }
        if !spec_path.is_file() {
            missing.push(format!("its spec `{spec_shown}`"));
        }
        if !missing.is_empty() {
            self.diags.push(
                Diagnostic::error(
                    "L0842",
                    at,
                    format!("module `{module}` is missing {}", missing.join(" and ")),
                )
                .with_help(format!(
                    "`use local {module}` reads `{body_shown}` (the body) and `{spec_shown}` (the public signatures), from the project root, the folder holding `{BAKERY}`"
                )),
            );
            self.modules.insert(module.to_string(), None);
            return Ok(None);
        }
        let read = |p: &Path| {
            std::fs::read_to_string(p).map_err(|e| format!("cannot read `{}`: {e}", p.display()))
        };
        let body_text = read(&body_path)?;
        let spec_text = read(&spec_path)?;
        let body_id = file_id(self.sources.files.len())?;
        self.sources.files.push(SourceFile {
            path: body_shown,
            source: body_text.clone(),
        });
        let spec_id = file_id(self.sources.files.len())?;
        self.sources.files.push(SourceFile {
            path: spec_shown,
            source: spec_text.clone(),
        });
        self.stack.push(module.to_string());
        let mut parsed = parse_file(&body_text, body_id);
        let spec = parse_spec(&spec_text, spec_id, &mut self.diags);
        // R108 holds in a module's contracts too.
        self.diags.extend(crate::literals::check(&spec));
        let dir = canonical_dir(&dir)?;
        let recipes = self.recipes_for(&shown_dir, &dir)?;
        let uses = parsed.program.uses.clone();
        let (imported, resolved) = self.resolve(&uses, &recipes)?;
        self.match_spec(&spec, &parsed);
        // The spec's constants belong to the module: the body uses them,
        // and importers see them.
        let constants: Vec<Item> = spec
            .iter()
            .filter(|i| matches!(i, Item::Decl(_)))
            .cloned()
            .collect();
        let public_names: HashSet<String> = spec.iter().filter_map(item_norm).cloned().collect();
        let mut items = constants;
        items.append(&mut parsed.program.items);
        parsed.program.items = items;
        parsed.program.public = Some(public_names.clone());
        let (program, diags) = check_parsed(parsed, &recipes, imported);
        self.diags.extend(diags);
        self.diags.extend(unused(&program, &resolved));
        self.stack.pop();
        let public: Vec<Item> = program
            .items
            .iter()
            .filter(|i| matches!(i, Item::Function(_) | Item::Decl(_)))
            .filter(|i| item_norm(i).is_some_and(|n| public_names.contains(n)))
            .cloned()
            .collect();
        // Importers read the signatures' ranges as numbers, so they need
        // none of the module's constants to know them (R22).
        let public = crate::ranges::fold_signatures(&program, public);
        let mut declared = HashMap::new();
        for item in &program.items {
            let (name, file) = match item {
                Item::Record(r) => (&r.name, &r.file),
                Item::Choice(c) => (&c.name, &c.file),
                Item::TextType(t) => (&t.name, &t.file),
                Item::Unit(u) => (&u.name, &u.file),
                _ => continue,
            };
            if let Some(f) = file {
                declared
                    .entry(name.norm.clone())
                    .or_insert_with(|| f.clone());
            }
        }
        let m = Rc::new(Module {
            program,
            public,
            imports: resolved
                .iter()
                .map(|r| (r.module.clone(), r.name.norm.clone()))
                .collect(),
            declared,
        });
        self.modules.insert(module.to_string(), Some(m.clone()));
        self.order.push(module.to_string());
        Ok(Some(m))
    }

    /// L0848: the body defines every function and procedure the spec
    /// lists, with the same parameters and contracts.
    fn match_spec(&mut self, spec: &[Item], body: &Parsed) {
        for item in spec {
            let Item::Function(s) = item else { continue };
            let found = body.program.items.iter().find_map(|i| match i {
                Item::Function(f) if f.name.norm == s.name.norm => Some(f),
                _ => None,
            });
            let kind = |f: &Function| {
                if f.result.is_some() {
                    "function"
                } else {
                    "procedure"
                }
            };
            let Some(f) = found else {
                self.diags.push(
                    Diagnostic::error(
                        "L0848",
                        s.name.span,
                        format!(
                            "the `.liner` lists {} `{}`, but the body doesn't define it",
                            kind(s),
                            s.name.text
                        ),
                    )
                    .with_help(
                        "define it in the module's `.lane` file, or remove it from the `.liner`",
                    ),
                );
                continue;
            };
            let mut problems = Vec::new();
            if kind(f) != kind(s) {
                problems.push(format!("it is a {} in the body", kind(f)));
            }
            // A parameter's dimensions' names are part of it (R56).
            let params = |f: &Function| -> Vec<(String, usize, Vec<String>)> {
                f.params
                    .iter()
                    .map(|p| {
                        let names = p.names.iter().map(|n| n.norm.clone()).collect();
                        (p.name.norm.clone(), p.dims.len(), names)
                    })
                    .collect()
            };
            if params(f) != params(s) {
                problems.push("its parameters differ".to_string());
            } else if f
                .params
                .iter()
                .zip(&s.params)
                .any(|(a, b)| !same_range(&a.range, &b.range))
                || !same_range(&f.result_range, &s.result_range)
            {
                problems.push("its ranges differ".to_string());
            }
            // A set's order is part of its type (R103).
            if f.params.len() == s.params.len()
                && (f
                    .params
                    .iter()
                    .zip(&s.params)
                    .any(|(a, b)| OrderSpec::text(&a.order) != OrderSpec::text(&b.order))
                    || OrderSpec::text(&f.result_order) != OrderSpec::text(&s.result_order))
            {
                problems.push("its set orders differ".to_string());
            }
            if !same_exprs(&f.requires, &s.requires) {
                problems.push("its `requires` lines differ".to_string());
            }
            if !same_exprs(&f.ensures, &s.ensures) {
                problems.push("its `ensures` lines differ".to_string());
            }
            if !problems.is_empty() {
                self.diags.push(
                    Diagnostic::error(
                        "L0848",
                        s.name.span,
                        format!(
                            "`{}` in the body doesn't match the `.liner`: {}",
                            s.name.text,
                            problems.join("; ")
                        ),
                    )
                    .with_help("the `.liner` repeats the signature and contracts exactly as the body writes them"),
                );
            }
        }
    }

    /// One program: every module's items (renamed where the program
    /// doesn't import them), then the program's own.
    fn merge(&mut self, mut program: Program, root_imports: &HashSet<(String, String)>) -> Program {
        if self.order.is_empty() {
            return program;
        }
        let modules: Vec<(String, Rc<Module>)> = self
            .order
            .iter()
            .filter_map(|m| {
                self.modules
                    .get(m)
                    .cloned()
                    .flatten()
                    .map(|x| (m.clone(), x))
            })
            .collect();
        // The final name of each module item.
        let final_name = |module: &str, norm: &str, text: &str| -> String {
            if root_imports.contains(&(module.to_string(), norm.to_string())) {
                text.to_string()
            } else {
                format!("{module}:{text}")
            }
        };
        let mut texts: HashMap<(String, String), String> = HashMap::new();
        for (name, m) in &modules {
            for item in &m.program.items {
                if let Some(t) = item_text(item) {
                    let norm = t.to_ascii_lowercase();
                    texts.insert((name.clone(), norm.clone()), final_name(name, &norm, t));
                }
            }
        }
        // Types: one declaration of each, from the recipe file it is in.
        let mut types: HashMap<String, PathBuf> = HashMap::new();
        let canonical = |file: &Option<String>| -> Option<PathBuf> {
            file.as_ref().and_then(|f| self.canonical.get(f).cloned())
        };
        for item in &program.items {
            if let Some((name, file)) = type_of(item) {
                if let Some(c) = canonical(file) {
                    types.insert(name.norm.clone(), c);
                }
            }
        }
        let mut items = Vec::new();
        let mut conflicts = Vec::new();
        for (name, m) in &modules {
            let mut renames: HashMap<String, String> = HashMap::new();
            for item in &m.program.items {
                if let Some(t) = item_text(item) {
                    let norm = t.to_ascii_lowercase();
                    renames.insert(norm.clone(), texts[&(name.clone(), norm)].clone());
                }
            }
            for (from, norm) in &m.imports {
                if let Some(t) = texts.get(&(from.clone(), norm.clone())) {
                    renames.insert(norm.clone(), t.clone());
                }
            }
            for item in &m.program.items {
                if let Some((tname, file)) = type_of(item) {
                    let Some(c) = canonical(file) else { continue };
                    match types.get(&tname.norm) {
                        Some(have) if *have == c => continue,
                        Some(_) => {
                            conflicts.push((tname.clone(), file.clone(), name.clone()));
                            continue;
                        }
                        None => {
                            types.insert(tname.norm.clone(), c);
                        }
                    }
                    items.push(item.clone());
                    continue;
                }
                if matches!(item, Item::Unit(_)) {
                    continue;
                }
                let mut item = item.clone();
                let mut r = Rename { renames: &renames };
                match &mut item {
                    Item::Function(f) => {
                        r.rename(&mut f.name);
                        if let Some(result) = &mut f.result {
                            r.rename(result);
                        }
                        walk::walk_function(&mut r, f);
                    }
                    Item::Decl(d) => walk::walk_decl(&mut r, d, true),
                    _ => {}
                }
                items.push(item);
            }
        }
        for (tname, file, module) in conflicts {
            let mut d = Diagnostic::error(
                "L0849",
                tname.span,
                format!(
                    "`{}` from a recipe of `{module}` is another type than the program's own `{}`",
                    tname.text, tname.text
                ),
            )
            .with_help("a module's internal types must not share a name with the program's; rename one, or declare it once in a recipe both read");
            d.file = file;
            self.diags.push(d);
        }
        items.append(&mut program.items);
        program.items = items;
        program.imported.clear();
        // Each module was analysed on its own: its proofs that checks
        // can't fail (R100) go with its items.
        for (_, m) in &modules {
            program.ranges.absorb(&m.program.ranges);
        }
        // The merged program is one program: its names and types again,
        // with every module's items (renamed) beside the program's own.
        program.typed = crate::typed::analyse(&mut program);
        program
    }
}

/// Parse a `.liner` as file number `file`.
fn parse_spec(source: &str, file: u16, diags: &mut Vec<Diagnostic>) -> Vec<Item> {
    let tokens = lex_file(source, file, diags, &mut Vec::new());
    let mut p = parser::Parser::new(&tokens).with_source(source);
    let items = p.parse_spec();
    diags.extend(p.diags);
    items
}

/// The lowercased name of a function, procedure, or module-level value.
fn item_norm(item: &Item) -> Option<&String> {
    match item {
        Item::Function(f) => Some(&f.name.norm),
        Item::Decl(d) => Some(&d.name.norm),
        _ => None,
    }
}

fn item_text(item: &Item) -> Option<&str> {
    match item {
        Item::Function(f) => Some(&f.name.text),
        Item::Decl(d) => Some(&d.name.text),
        _ => None,
    }
}

/// A recipe type's name and recipe file.
fn type_of(item: &Item) -> Option<(&Name, &Option<String>)> {
    match item {
        Item::Record(r) => Some((&r.name, &r.file)),
        Item::Choice(c) => Some((&c.name, &c.file)),
        Item::TextType(t) => Some((&t.name, &t.file)),
        _ => None,
    }
}

/// The type and unit words a value name relies on: its unit (without a
/// nullable mark or representation letter), or a collection's item, key,
/// and value types.
fn type_words(norm: &str) -> Vec<String> {
    let Some(unit) = names::unit(norm) else {
        return Vec::new();
    };
    let parts: Vec<&str> = match names::collection(unit) {
        Some((names::CollKind::Map, inner)) => match names::map_parts(inner) {
            Some((k, v)) => vec![k, v],
            None => vec![],
        },
        Some((_, inner)) => vec![inner],
        None => vec![unit],
    };
    let mut out = Vec::new();
    for p in parts {
        let base = names::nullable_base(p).unwrap_or_else(|| p.to_string());
        out.push(base.clone());
        if let Some(word) = names::number_unit(&base) {
            out.push(word.to_string());
        }
    }
    out
}

/// L0845: every imported item is used.
fn unused(program: &Program, resolved: &[Resolved]) -> Vec<Diagnostic> {
    if resolved.is_empty() {
        return Vec::new();
    }
    let mut used = Used::default();
    let mut items = program.items.clone();
    walk::walk_items(&mut used, &mut items);
    resolved
        .iter()
        .filter(|r| !used.names.contains(&r.name.norm))
        .map(|r| {
            Diagnostic::error(
                "L0845",
                r.name.span,
                format!(
                    "`{}` is imported from `{}` but never used",
                    r.name.text, r.module
                ),
            )
            .with_help("remove it from the `use` line (and the line, if it lists nothing else)")
        })
        .collect()
}

/// The names a program refers to.
#[derive(Default)]
struct Used {
    names: HashSet<String>,
}

impl VisitMut for Used {
    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        match &e.kind {
            ExprKind::Name(n) => {
                self.names.insert(n.norm.clone());
            }
            ExprKind::Index { base, .. } => {
                self.names.insert(base.norm.clone());
            }
            ExprKind::Call { callee, .. } => {
                self.names.insert(callee.norm.clone());
            }
            ExprKind::MethodCall { method, .. } => {
                self.names.insert(method.norm.clone());
            }
            _ => {}
        }
    }
}

/// Give a module's items their names in the merged program.
struct Rename<'a> {
    renames: &'a HashMap<String, String>,
}

impl Rename<'_> {
    fn rename(&self, n: &mut Name) {
        if let Some(t) = self.renames.get(&n.norm) {
            if *t != n.text {
                n.norm = t.to_ascii_lowercase();
                n.text = t.clone();
            }
        }
    }
}

impl VisitMut for Rename<'_> {
    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        match &mut e.kind {
            ExprKind::Name(n) => self.rename(n),
            ExprKind::Index { base, .. } => self.rename(base),
            ExprKind::Call { callee, .. } => self.rename(callee),
            ExprKind::MethodCall { method, .. } => self.rename(method),
            _ => {}
        }
    }

    fn decl_name(&mut self, name: &mut Name, module_level: bool) {
        if module_level {
            self.rename(name);
        }
    }
}

/// Two lists of contract expressions are the same, apart from where they
/// are written and how names are capitalized.
fn same_exprs(a: &[Expr], b: &[Expr]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| shape(x) == shape(y))
}

/// Two declared ranges are written the same (R22).
fn same_range(a: &Option<RangeSpec>, b: &Option<RangeSpec>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(RangeSpec::Calculated { .. }), Some(RangeSpec::Calculated { .. })) => true,
        (
            Some(RangeSpec::Bounds {
                low: l1, high: h1, ..
            }),
            Some(RangeSpec::Bounds {
                low: l2, high: h2, ..
            }),
        ) => shape(l1) == shape(l2) && shape(h1) == shape(h2),
        _ => false,
    }
}

/// An expression's structure without spans or the written case of names.
fn shape(e: &Expr) -> String {
    let text = format!("{e:?}");
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    loop {
        let span = rest.find("Span {");
        let name = rest.find("text: \"");
        let next = match (span, name) {
            (Some(s), Some(n)) => s.min(n),
            (Some(s), None) => s,
            (None, Some(n)) => n,
            (None, None) => break,
        };
        out.push_str(&rest[..next]);
        rest = &rest[next..];
        let end = if rest.starts_with("Span {") {
            rest.find('}').map_or(rest.len(), |k| k + 1)
        } else {
            rest[7..].find('"').map_or(rest.len(), |k| 7 + k + 1)
        };
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}
