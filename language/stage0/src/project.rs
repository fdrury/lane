//! Loading a program with its project: the bakery that marks the project
//! root, the recipes that apply to each file, and the modules it imports
//! (R26, R43).
//!
//! - **Project root.** The nearest folder at or above the program's that
//!   holds `lane.bakery`, the bakery (`bakery.rs`). Without one, a program
//!   has no project, and a `use` line is an error (L0841). An empty bakery,
//!   or one of only comments, means every default.
//! - **The bakery's checks** that need the file system: the Lane version
//!   (L0887, LN-523); each dependency's folder, version, and content hash
//!   (L0885, L0886, LN-521, LN-522); one version of each package (L0847,
//!   LN-470); each program's file (L0889, LN-527). The target (`--target`,
//!   LN-524) and the `limits` block give the limits the program is parsed
//!   and checked against (LN-525).
//! - **Recipes** apply to their folder and every folder below it: a file
//!   reads the recipes of its own folder and of each folder above it up to
//!   the root (without a root, only its own folder's).
//! - **Modules.** `use local common::parsing { a, b };` reads
//!   `<root>/common/parsing.lane` (the body) and `<root>/common/parsing.liner`
//!   (the spec). The spec holds the public constants and the signatures of
//!   the public functions and procedures, with their contracts; the body
//!   must match it (L0848), and everything else in the body is private.
//!   Each module is checked once, on its own, with its own recipes and
//!   imports. An importer checks against the imported signatures only.
//! - **Rules.** Every imported item is listed and must be public (L0843);
//!   no cycles (L0844, naming the cycle); no unused imports (L0845); an
//!   imported name may not clash with a local one, in any case (L0846).
//! - **Packages.** `use lib geodesy::distance { a };` reads the module
//!   `distance` of the dependency `geodesy`, from its folder in the project
//!   (`dependencies/geodesy/distance.lane`). Inside a dependency, `use
//!   local` reads from the dependency's own root, and `use lib` names the
//!   root bakery's dependencies: every dependency of a build is pinned in
//!   the root bakery, once, as Go and Alire flatten them.
//! - **Types across the boundary (LN-664).** A module's `.liner` may
//!   declare the records, choices, outcomes, text types, and units its
//!   public items use, as a recipe does; they apply to its body as its
//!   recipes do. An importer lists the ones it needs in its `use` line,
//!   like any other item (`use lib geodesy::distance { great_circle__nautical_miles_q,
//!   nautical_miles };`), and must list every one that an item it imports
//!   names, or else read the recipe that declares it (L0849). A listed
//!   type may not share a name with one the importer's recipes declare
//!   (L0846).
//! - **Running.** Every module's items are merged into one program, modules
//!   first, in the order they finished loading (a module before its
//!   importers). Items the program itself imports keep their names; every
//!   other module item is renamed `module:name` (`common.parsing:helper`),
//!   which no Lane name can spell, so private names never meet. All three
//!   engines and the native back end then run one ordinary program, and
//!   every span still says which file it came from.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use crate::ast::*;
use crate::bakery::{self, Bakery};
use crate::diag::Diagnostic;
use crate::limits::Limits;
use crate::names;
use crate::native::target::Target;
use crate::span::Span;
use crate::walk::{self, VisitMut};
use crate::{check_parsed_in, parse_file_with, parser, Parsed, Recipe};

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
    /// The target the build is for (LN-524).
    pub target: Selected,
    /// The program's main procedure, from its bakery `program` block
    /// (R45, K10), if it has one.
    pub main: Option<String>,
    /// The program's other starts, each with its short name, from its
    /// bakery `program` block (LN-1107).
    pub starts: Vec<bakery::Start>,
    /// The program's tasks, checked against its bakery (LN-500 to LN-512),
    /// if it is a program with tasks and they check.
    pub system: Option<crate::tasks::System>,
    /// Whether the program is one of the bakery's programs with tasks
    /// (checked or not).
    pub has_tasks: bool,
    /// The bakery `program` block the file is, by its path
    /// (`tools::compare_routes`), if it has one.
    pub name: Option<String>,
    /// For a test program, the program with tasks it tests (LN-1265):
    /// `system` is that program's.
    pub tests: Option<String>,
    /// The project's bakery, read and checked, and its file.
    pub bakery: Option<(Rc<Bakery>, String)>,
    /// What the load read from the file system (LN-1722).
    pub reads: Rc<Reads>,
}

impl Loaded {
    /// The procedure a run starts at (R45, LN-1107): the start of the
    /// program's bakery block that `--main` names by its short name
    /// (`--main check` for `test_check: check__verdict,`), else the
    /// procedure `--main` names, else the block's `main`.
    pub fn entry(&self, requested: Option<&str>) -> Option<String> {
        match requested {
            Some(r) => Some(
                self.starts
                    .iter()
                    .find(|s| s.name.value.eq_ignore_ascii_case(r))
                    .map_or(r.to_string(), |s| s.procedure.value.clone()),
            ),
            None => self.main.clone(),
        }
    }

    /// The starts the bakery names, as `lane run` lists them when there is
    /// no main (LN-1107): `` `--main check` ``, ...
    pub fn starts_shown(&self) -> String {
        self.starts
            .iter()
            .map(|s| format!("`--main {}`", s.name.value))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// How a program is loaded: the target chosen with `--target`, and
/// whether the build is proven (`--proven`, R115).
#[derive(Debug, Clone, Default)]
pub struct Options {
    pub target: Option<String>,
    pub proven: bool,
}

/// What a load asked of the file system, with the answers (LN-1722): each
/// file's text, whether each path is a file or a folder, the recipes in
/// each folder, each dependency's content hash and each canonical path.
/// `lane debug` keeps what its launch read and loads each expression's
/// program from it, so a module, recipe or bakery edited since the launch
/// is read as the running program was built from it, and the file system
/// isn't asked again.
#[derive(Debug, Default)]
pub struct Reads {
    texts: HashMap<PathBuf, Result<String, String>>,
    files: HashMap<PathBuf, bool>,
    folders: HashMap<PathBuf, bool>,
    recipes: HashMap<PathBuf, Result<Vec<PathBuf>, String>>,
    hashes: HashMap<PathBuf, Result<String, String>>,
    canonical: HashMap<PathBuf, Result<PathBuf, String>>,
}

/// What `lane debug` keeps from its launch's load for each expression's
/// (LN-1721, LN-1722): what the launch read from the file system, and the
/// modules as the first expression's load checked them.
pub struct Kept {
    reads: Rc<Reads>,
    modules: RefCell<Option<Modules>>,
}

impl Kept {
    pub fn new(reads: Rc<Reads>) -> Kept {
        Kept {
            reads,
            modules: RefCell::new(None),
        }
    }
}

/// What a load may take from an earlier one.
#[derive(Clone, Copy)]
pub struct Earlier<'k> {
    pub kept: &'k Kept,
    /// The splice leaves every module's body as it is, so the modules
    /// check as they did in the load that kept them (LN-1721).
    pub same_modules: bool,
}

/// The modules a load checked and what loading them added to the loader,
/// to be added again by a load of the same files that imports the same
/// (LN-1721): the program's own `use` lines, as written, and how many
/// files and recipes were loaded before them, which numbers the modules'
/// files; then what `Loader::resolve` gave and added.
struct Modules {
    key: (String, usize, usize),
    found: (Vec<Imported>, Vec<Resolved>, Vec<Item>),
    files: Vec<SourceFile>,
    recipes: Vec<Recipe>,
    diags: Vec<Diagnostic>,
    modules: HashMap<String, Option<Rc<Module>>>,
    order: Vec<String>,
    canonical: HashMap<String, PathBuf>,
    liners: HashMap<String, String>,
}

/// The file system as a load sees it: the answers kept from an earlier
/// load, if it is given them, else the disk's, each remembered.
#[derive(Default)]
struct Disk {
    kept: Option<Rc<Reads>>,
    reads: Reads,
}

/// The answer `kept` has for `p`, else the one remembered in `mine`, else
/// `ask`'s, remembered.
fn answer<T: Clone>(
    kept: Option<&HashMap<PathBuf, T>>,
    mine: &mut HashMap<PathBuf, T>,
    p: &Path,
    ask: impl FnOnce() -> T,
) -> T {
    if let Some(v) = kept.and_then(|k| k.get(p)).or_else(|| mine.get(p)) {
        return v.clone();
    }
    let v = ask();
    mine.insert(p.to_path_buf(), v.clone());
    v
}

impl Disk {
    /// The text of file `p`, or why it can't be read.
    fn text(&mut self, p: &Path) -> Result<String, String> {
        let kept = self.kept.clone();
        answer(
            kept.as_ref().map(|k| &k.texts),
            &mut self.reads.texts,
            p,
            || std::fs::read_to_string(p).map_err(|e| e.to_string()),
        )
    }

    fn is_file(&mut self, p: &Path) -> bool {
        let kept = self.kept.clone();
        answer(
            kept.as_ref().map(|k| &k.files),
            &mut self.reads.files,
            p,
            || p.is_file(),
        )
    }

    fn is_dir(&mut self, p: &Path) -> bool {
        let kept = self.kept.clone();
        answer(
            kept.as_ref().map(|k| &k.folders),
            &mut self.reads.folders,
            p,
            || p.is_dir(),
        )
    }

    /// The recipe files in folder `p`, in file-name order.
    fn recipes_in(&mut self, p: &Path) -> Result<Vec<PathBuf>, String> {
        let kept = self.kept.clone();
        answer(
            kept.as_ref().map(|k| &k.recipes),
            &mut self.reads.recipes,
            p,
            || {
                let entries = std::fs::read_dir(p).map_err(|e| e.to_string())?;
                let mut paths: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "recipe"))
                    .collect();
                paths.sort();
                Ok(paths)
            },
        )
    }

    /// The content hash of dependency folder `p` (LN-522).
    fn hash(&mut self, p: &Path) -> Result<String, String> {
        let kept = self.kept.clone();
        answer(
            kept.as_ref().map(|k| &k.hashes),
            &mut self.reads.hashes,
            p,
            || content_hash(p),
        )
    }

    fn canonical(&mut self, p: &Path) -> Result<PathBuf, String> {
        let kept = self.kept.clone();
        answer(
            kept.as_ref().map(|k| &k.canonical),
            &mut self.reads.canonical,
            p,
            || std::fs::canonicalize(p).map_err(|e| e.to_string()),
        )
    }

    /// What this load read, for a later one: the answers it was given, if
    /// it was given some.
    fn into_reads(self) -> Rc<Reads> {
        match self.kept {
            Some(k) => k,
            None => Rc::new(self.reads),
        }
    }
}

/// The target of a build: a bakery `target` block, or a system's
/// defaults.
#[derive(Debug, Clone)]
pub struct Selected {
    /// The block's name, or the system's.
    pub name: String,
    pub system: Target,
    pub memory_mebibytes: u64,
    pub stack_kibibytes: u64,
    /// Its block's name in the bakery, and the bakery's file.
    pub at: Option<(Span, String)>,
    /// A WebAssembly module for WASI (`wasi-wasm32`, LN-2031): checked
    /// as for `system`, the machine running the compiler.
    pub wasm: bool,
}

impl Selected {
    fn defaults(system: Target) -> Selected {
        Selected {
            name: system.name().to_string(),
            system,
            memory_mebibytes: crate::limits::DEFAULT_MEMORY_MEBIBYTES,
            stack_kibibytes: crate::limits::DEFAULT_STACK_KIBIBYTES,
            at: None,
            wasm: false,
        }
    }

    /// `--target wasi-wasm32` with no block of that name: the module may
    /// use the engine's default call stack (LN-2034).
    fn wasm_defaults() -> Selected {
        Selected {
            name: crate::wasm::TARGET.to_string(),
            stack_kibibytes: crate::wasm::DEFAULT_STACK_KIBIBYTES,
            wasm: true,
            ..Selected::defaults(Target::host())
        }
    }

    fn of(block: &bakery::TargetBlock, system: Target, file: &str) -> Selected {
        Selected {
            name: block.name.value.clone(),
            system,
            memory_mebibytes: block.memory_mebibytes,
            stack_kibibytes: block.stack_kibibytes,
            at: Some((block.name.span, file.to_string())),
            wasm: block.wasm,
        }
    }
}

/// Why a program couldn't be loaded: a file that can't be read, or a
/// command line that names no target (a usage error).
#[derive(Debug)]
pub struct LoadError {
    pub message: String,
    pub usage: bool,
}

impl LoadError {
    /// The exit status `lane` gives for it.
    pub fn exit_code(&self) -> u8 {
        if self.usage {
            crate::diag::exit::USAGE
        } else {
            crate::diag::exit::NO_INPUT
        }
    }
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<String> for LoadError {
    fn from(message: String) -> LoadError {
        LoadError {
            message,
            usage: false,
        }
    }
}

/// The Lane version this compiler is (LN-523).
pub const LANE_VERSION: &str = env!("CARGO_PKG_VERSION");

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
        "create an empty `{BAKERY}` file in the project's top folder; `use local a::b` then reads `a/b.lane` and `a/b.liner` from there"
    ))
}

/// L0260: a unit renamed on a `use` line (LN-668). A type may be renamed
/// (LN-1340, `Loader::rename_types`); a unit is written in full, with its
/// letter, in every number's name, and is not.
fn renamed_unit(original: &Name, alias: &Name, module: &str) -> Diagnostic {
    let module = shown(module);
    Diagnostic::error(
        "L0260",
        alias.span,
        format!(
            "`{}` is a unit from `{module}`, and a unit can't be renamed with `as`",
            original.text
        ),
    )
    .with_help(format!(
        "import it as `{}`: a unit is part of every number's name (`x__{}_i`), so `as` renames functions, procedures, constants and types only (LN-668, LN-1340)",
        original.text, original.norm
    ))
}

/// L0260: what a new name may be (R119, LN-668). `as` renames only the
/// part of a name before its unit, so a reader still sees each value's
/// unit, and keeps the item's kind of name: a constant's in capitals, a
/// routine's in lower case. `None` if `alias` is a good new name.
fn bad_alias(found: &Item, original: &Name, alias: &Name) -> Option<Diagnostic> {
    let unit = |n: &str| names::unit(n).map(str::to_string);
    let constant = matches!(found, Item::Decl(_));
    let problem = if alias.norm == original.norm {
        Some((
            format!("`{} as {}` renames nothing", original.text, alias.text),
            format!("write `{}` alone", original.text),
        ))
    } else if unit(&alias.norm) != unit(&original.norm) {
        let wanted = match unit(&original.text) {
            Some(u) => format!(
                "a new name that ends in `__{u}`, as `{}` does",
                original.text
            ),
            None => "a new name with no unit, as the procedure has none".to_string(),
        };
        Some((
            format!(
                "`{}` and `{}` name different units: `as` renames only the part before `__`",
                original.text, alias.text
            ),
            format!("write {wanted}; the unit is the item's, and a reader must see it (R3)"),
        ))
    } else if constant && alias.text != alias.text.to_ascii_uppercase() {
        Some((
            format!(
                "`{}` is a constant, so its new name is in capitals",
                original.text
            ),
            format!("write `{}`", alias.text.to_ascii_uppercase()),
        ))
    } else if !constant && alias.text != alias.text.to_ascii_lowercase() {
        Some((
            format!(
                "`{}` is a function or procedure, so its new name is in lower case",
                original.text
            ),
            format!("write `{}`", alias.text.to_ascii_lowercase()),
        ))
    } else {
        None
    };
    problem.map(|(msg, help)| {
        Diagnostic::error("L0260", alias.span, msg).with_help(format!("{help} (LN-668)"))
    })
}

/// An imported routine or constant as the importer sees it, under its new
/// name (R119, LN-668): the importer knows it by that name alone.
fn rename_item(item: &mut Item, alias: &Name) {
    let named = |name: &mut Name| {
        name.text.clone_from(&alias.text);
        name.norm.clone_from(&alias.norm);
    };
    match item {
        Item::Function(f) => {
            named(&mut f.name);
            // A result is named as its function (R66).
            if let Some(r) = &mut f.result {
                named(r);
            }
        }
        Item::Decl(d) => named(&mut d.name),
        _ => {}
    }
}

/// A module after it was checked.
struct Module {
    /// Its checked and lowered items, as the module names them.
    program: Program,
    /// Its public items (the spec's functions, procedures, and constants).
    public: Vec<Item>,
    /// The items it imports: (module, lowercased name in that module,
    /// lowercased name here, which differs when renamed with `as`).
    imports: Vec<(String, String, String)>,
    /// What its recipes and `.liner` declare, and the types it imports
    /// (types and units, lowercased), and in which file.
    declared: HashMap<String, String>,
    /// The types and units its `.liner` declares, which importers list
    /// (LN-664), as parsed, each with its `.liner` as its file.
    types: Vec<Item>,
}

/// A dependency the root bakery pins, ready to import from.
struct Package {
    /// Its root folder: as shown in messages, and its canonical path.
    root: (PathBuf, PathBuf),
    /// Its own bakery's formats, which its holes name (LN-526).
    formats: Rc<Vec<bakery::Format>>,
}

struct Loader<'s> {
    sources: Sources,
    /// The root folder: as shown in messages, and its canonical path.
    root: Option<(PathBuf, PathBuf)>,
    /// The root's bakery, checked, and the file it is in.
    bakery: Option<(Rc<Bakery>, String)>,
    /// The dependencies that can be imported from, by local name.
    packages: HashMap<String, Package>,
    /// The limits every file of the build is checked against.
    limits: Limits,
    /// The canonical path of each recipe file, by the name shown.
    canonical: HashMap<String, PathBuf>,
    /// Modules by key (`common.parsing` for `common::parsing`); `None` if it failed to load.
    modules: HashMap<String, Option<Rc<Module>>>,
    /// Modules in the order they finished loading.
    order: Vec<String>,
    /// Modules being loaded, outermost first (for cycles).
    stack: Vec<String>,
    /// The module whose `.liner` each `.liner` file is, by the name shown.
    liners: HashMap<String, String>,
    /// The clock of the program being built, if it has tasks (LN-509):
    /// every module of the build reads `release_time()` in it.
    clock: Option<String>,
    /// The members of its `task_part` (LN-1301).
    parts: Vec<String>,
    /// Its devices, wired (LN-561): every module of the build reads and
    /// writes them alike.
    devices: Vec<crate::devices::wire::Wired>,
    diags: Vec<Diagnostic>,
    /// The file system, or what an earlier load read from it (LN-1722).
    disk: Disk,
    /// Given each file's program as parsed, before it is checked: the
    /// program's own (`load_spliced`), then each module's body, with its
    /// file's number.
    splice: &'s mut dyn FnMut(&mut Program, u16),
}

/// Load the program in `path` (whose text is `source`) with its project:
/// find the root, read the recipes, load and check every module it
/// imports, check the program, and merge everything into one program.
/// `Err` is a file that can't be read.
pub fn load(path: &Path, source: &str) -> Result<Loaded, String> {
    load_with(path, source, &Options::default()).map_err(|e| e.message)
}

/// `load`, for a chosen target and profile.
pub fn load_with(path: &Path, source: &str, options: &Options) -> Result<Loaded, LoadError> {
    load_spliced(path, source, options, None, &mut |_, _| {})
}

/// The modules' items for `uses`, loaded and checked (`Loader::resolve`),
/// or, when `earlier` says nothing changed them, as an earlier load of the
/// same files with the same `use` lines left them (LN-1721).
#[allow(clippy::type_complexity)]
fn modules_for(
    ld: &mut Loader<'_>,
    earlier: Option<Earlier<'_>>,
    uses: &[Use],
    recipes: &[Recipe],
) -> Result<(Vec<Imported>, Vec<Resolved>, Vec<Item>), String> {
    let Some(kept) = earlier.filter(|e| e.same_modules).map(|e| e.kept) else {
        return ld.resolve(uses, recipes, None);
    };
    let key = (
        format!("{uses:?}"),
        ld.sources.files.len(),
        ld.sources.recipes.len(),
    );
    if let Some(m) = kept.modules.borrow().as_ref().filter(|m| m.key == key) {
        ld.sources.files.extend(m.files.iter().cloned());
        ld.sources.recipes.extend(m.recipes.iter().cloned());
        ld.diags.extend(m.diags.iter().cloned());
        ld.modules.clone_from(&m.modules);
        ld.order.clone_from(&m.order);
        ld.canonical.clone_from(&m.canonical);
        ld.liners.clone_from(&m.liners);
        return Ok(m.found.clone());
    }
    let (files, recipes_before, diags) = (
        ld.sources.files.len(),
        ld.sources.recipes.len(),
        ld.diags.len(),
    );
    let found = ld.resolve(uses, recipes, None)?;
    *kept.modules.borrow_mut() = Some(Modules {
        key,
        found: found.clone(),
        files: ld.sources.files[files..].to_vec(),
        recipes: ld.sources.recipes[recipes_before..].to_vec(),
        diags: ld.diags[diags..].to_vec(),
        modules: ld.modules.clone(),
        order: ld.order.clone(),
        canonical: ld.canonical.clone(),
        liners: ld.liners.clone(),
    });
    Ok(found)
}

/// `load_with`, with `splice` given the file's own program as parsed (a
/// test program's with the tested program's file joined to it), and then
/// each module's body, each with its file's number, before anything
/// checks it: `lane debug` adds the routine it makes up to evaluate an
/// expression in (LN-1591), in the file of the routine the program is
/// stopped in (LN-1720). With `earlier`, what an earlier load kept, every
/// file is read as it was then (LN-1722), and the modules are checked
/// again only if the splice changes one (LN-1721).
pub fn load_spliced(
    path: &Path,
    source: &str,
    options: &Options,
    earlier: Option<Earlier<'_>>,
    splice: &mut dyn FnMut(&mut Program, u16),
) -> Result<Loaded, LoadError> {
    let mut disk = Disk {
        kept: earlier.map(|e| e.kept.reads.clone()),
        reads: Reads::default(),
    };
    let shown_dir = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let dir = canonical_dir(&mut disk, &shown_dir)?;
    let mut ld = Loader {
        sources: Sources {
            files: vec![SourceFile {
                path: path.display().to_string(),
                source: source.to_string(),
            }],
            recipes: Vec::new(),
        },
        root: None,
        bakery: None,
        packages: HashMap::new(),
        limits: Limits::default(),
        canonical: HashMap::new(),
        modules: HashMap::new(),
        order: Vec::new(),
        stack: Vec::new(),
        liners: HashMap::new(),
        clock: None,
        parts: Vec::new(),
        devices: Vec::new(),
        diags: Vec::new(),
        disk,
        splice,
    };
    ld.find_root(&shown_dir, &dir)?;
    let target = ld.select_target(options)?;
    ld.limits.memory_mebibytes = target.memory_mebibytes;
    let mut main = None;
    let mut starts = Vec::new();
    // The bakery's own names for where the program starts, each checked
    // against the program once it checks (LN-1107).
    let mut block: Option<(bakery::Program, String)> = None;
    let mut has_tasks = false;
    let mut name = None;
    // The program whose tasks the build has: the file's, or for a test
    // program the one it tests (LN-1265), and that program's file.
    let mut tasks_of = None;
    let mut tested_file = None;
    if let Some((b, file)) = ld.bakery.clone() {
        // LN-1261: the program the file is, and its clock if it has tasks.
        if let Some(p) = ld.program_of(&b, path) {
            name = Some(p.shown());
            let owner = match &p.tests {
                Some(t) => b
                    .program(&t.value)
                    .filter(|q| q.clock.is_some() && q.shown() != p.shown()),
                None => Some(p),
            };
            if let (Some(q), Some((root_shown, root))) = (owner, ld.root.as_ref()) {
                ld.clock = q.clock.as_ref().map(|c| c.value.clone());
                has_tasks = ld.clock.is_some();
                if has_tasks {
                    ld.parts = crate::tasks::parts(&b, &q.shown());
                    tasks_of = Some(q.shown());
                    // LN-560, LN-561: the program's registers, from its
                    // target's chip file.
                    let (root_shown, root) = (root_shown.clone(), root.clone());
                    let disk = &mut ld.disk;
                    let (devices, found) =
                        crate::devices::wire::wire(&b, &file, &q.shown(), &mut |rel| {
                            let shown = root_shown.join(rel).display().to_string();
                            disk.text(&root.join(rel)).map(|t| (shown, t))
                        });
                    ld.devices = devices;
                    ld.diags.extend(found);
                }
                if p.tests.is_some() {
                    // Read from the canonical root, named from the root as
                    // shown, as the test program's own file is named
                    // (LN-1740): a canonical path on Windows is a verbatim
                    // one (`\\?\C:\...`), which no editor writes.
                    let shown = q
                        .path
                        .value
                        .iter()
                        .fold(root_shown.clone(), |at, part| at.join(part))
                        .with_extension("lane");
                    tested_file = Some((shown, root.join(q.file())));
                }
            }
        }
        ld.limits.nesting = b.limits.nesting;
        ld.limits.operators = b.limits.operators;
        ld.limits.dimensions = b.limits.dimensions;
        ld.check_lane_version(&b, &file, options.proven);
        ld.check_programs(&b, &file);
        ld.check_dependencies(&b, &file)?;
        if let Some(p) = ld.program_of(&b, path) {
            main = p.main.as_ref().map(|m| m.value.clone());
            starts = p.starts.clone();
            block = Some((p.clone(), file.clone()));
        }
    }
    let recipes = ld.recipes_for(&shown_dir, &dir, None)?;
    let mut parsed = parse_file_with(source, 0, &ld.limits);
    // LN-1340: a type renamed on a `use` line, mapped back to its own name.
    if let Some(renamed) = ld.rename_types(&parsed.program.uses, source, 0, None, &recipes) {
        parsed = renamed;
    }
    // LN-1265: a test program is compiled with the program it tests, as
    // one program: its own file is file 0, whose routines alone drive the
    // system.
    let tests = tested_file.as_ref().and(tasks_of.clone());
    if let Some((shown, tested)) = &tested_file {
        let text = ld
            .disk
            .text(tested)
            .map_err(|e| format!("cannot read `{}`: {e}", shown.display()))?;
        let id = file_id(ld.sources.files.len())?;
        ld.sources.files.push(SourceFile {
            path: shown.display().to_string(),
            source: text.clone(),
        });
        let mut other = parse_file_with(&text, id, &ld.limits);
        parsed.program.items.append(&mut other.program.items);
        for u in other.program.uses {
            match parsed
                .program
                .uses
                .iter_mut()
                .find(|v| v.module() == u.module())
            {
                Some(v) => {
                    for item in u.items {
                        if !v.items.iter().any(|x| x.norm == item.norm) {
                            v.items.push(item);
                        }
                    }
                }
                None => parsed.program.uses.push(u),
            }
        }
        parsed.diags.append(&mut other.diags);
        parsed.comment_lines.append(&mut other.comment_lines);
        parsed.program.test_file = Some(0);
    }
    // After a test program's tested file joins it, so a routine of that
    // file can be spliced too (`lane debug`'s evaluate, LN-1590).
    (ld.splice)(&mut parsed.program, 0);
    // A module's body checked on its own (`lane check common/parsing.lane`)
    // is checked with its spec, as its importers see it.
    let spec_path = path.with_extension("liner");
    if ld.disk.is_file(&spec_path) {
        let spec_text = ld
            .disk
            .text(&spec_path)
            .map_err(|e| format!("cannot read `{}`: {e}", spec_path.display()))?;
        let spec_id = file_id(ld.sources.files.len())?;
        ld.sources.files.push(SourceFile {
            path: spec_path.display().to_string(),
            source: spec_text.clone(),
        });
        let spec = parse_spec(&spec_text, spec_id, &ld.limits, &mut ld.diags);
        let shown = spec_path.display().to_string();
        let spec = ld.liner_types(spec, &shown, &spec_path, &spec_text, None)?;
        ld.match_spec(&spec, &parsed);
        let mut items: Vec<Item> = spec
            .into_iter()
            .filter(|i| {
                matches!(i, Item::Decl(_) | Item::Encoding(_)) || declaration_of(i).is_some()
            })
            .collect();
        items.append(&mut parsed.program.items);
        parsed.program.items = items;
    }
    let uses = parsed.program.uses.clone();
    let (imported, resolved, types) = modules_for(&mut ld, earlier, &uses, &recipes)?;
    let mut items = types;
    items.append(&mut parsed.program.items);
    parsed.program.items = items;
    let formats = ld.formats(None);
    parsed.program.clock = ld.clock();
    parsed.program.task_parts = ld.parts.clone();
    parsed.program.devices = ld.devices.clone();
    // LN-198: the program's name and version, for its command's messages.
    let project = ld.bakery.as_ref().and_then(|(b, _)| b.project.as_ref());
    parsed.program.command_program = Some(crate::command::About {
        name: name.clone(),
        package: project.map(|p| p.name.value.clone()),
        version: project
            .and_then(|p| p.version.as_ref())
            .map(|v| v.value.clone()),
    });
    let (program, mut diags) = check_parsed_in(parsed, &recipes, imported, &ld.limits, &formats);
    diags.extend(unused(&program, &resolved));
    // Each item the program imports, by its module and its name there,
    // with the name the program knows it by (R119, LN-668).
    let root_imports: HashMap<(String, String), String> = resolved
        .iter()
        .map(|r| {
            (
                (r.module.clone(), r.original.norm.clone()),
                r.name.text.clone(),
            )
        })
        .collect();
    let program = ld.merge(program, &root_imports);
    // LN-500 to LN-512: the bakery's tasks against the program's code,
    // once the program checks.
    let mut system = None;
    let clean = !diags
        .iter()
        .chain(&ld.diags)
        .any(|d| d.severity == crate::diag::Severity::Error);
    if let (true, true, Some((b, file)), Some(shown)) =
        (has_tasks, clean, ld.bakery.clone(), tasks_of.as_deref())
    {
        let test_file = tests.as_ref().map(|_| 0);
        let (mut s, wiring) = crate::tasks::check_wiring(&b, &file, &program, shown, test_file);
        // LN-1360: the links' other ends, and the program a test program
        // runs beside the one it tests (LN-2164).
        if let (Some(sys), Some((shown_root, root))) = (s.as_mut(), ld.root.as_ref()) {
            let with = block.as_ref().and_then(|(p, _)| p.with.as_ref());
            let root = crate::tasks::link::Root {
                shown: shown_root,
                canonical: root,
            };
            let with = with.filter(|_| tests.is_some());
            diags.extend(crate::tasks::link::join(
                sys, &program, &b, &file, &root, with,
            ));
        }
        // A test program's scenario, its bakery `main` (LN-1265).
        if let (Some(s), Some(entry), Some(_)) = (&s, &main, &tests) {
            if let Err(d) = crate::tasks::run::scenario(&program, s, entry) {
                diags.push(d);
            }
        }
        system = s;
        diags.extend(wiring);
    }
    if let (true, Some((p, file))) = (clean, &block) {
        diags.extend(check_starts(&program, p, file, system.as_ref()));
    }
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
        target,
        main,
        starts,
        system,
        has_tasks,
        name,
        tests,
        bakery: ld.bakery.clone(),
        reads: ld.disk.into_reads(),
    })
}

/// L0895 (LN-1107): each start a program's bakery block names is a
/// procedure of the program where a program may start (`start::find`), or
/// for a test program a scenario (LN-1265), and no start's short name is
/// another procedure's, so `--main check` means one thing.
fn check_starts(
    program: &Program,
    p: &bakery::Program,
    file: &str,
    system: Option<&crate::tasks::System>,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let mut report = |span: Span, message: String, help: String| {
        let mut d = Diagnostic::error("L0895", span, message).with_help(help);
        d.file = Some(file.to_string());
        diags.push(d);
    };
    // A test program's `main` is checked as its scenario when it loads.
    let main = p.main.iter().filter(|_| p.tests.is_none());
    let named = main.map(|m| ("main".to_string(), m)).chain(
        p.starts
            .iter()
            .map(|s| (s.name.value.clone(), &s.procedure)),
    );
    // LN-1330: nothing calls a start, as nothing calls the main procedure.
    let mut called = Vec::new();
    for (name, procedure) in named {
        let why = match (&p.tests, system) {
            (Some(_), Some(s)) => crate::tasks::run::scenario(program, s, &procedure.value)
                .err()
                .map(|d| d.message),
            // A test program whose system doesn't check is reported there.
            (Some(_), None) => None,
            // A call to it is L0640, reported below at each call.
            (None, _) => match crate::start::find(program, &procedure.value) {
                Err(d) if d.code != "L0640" => Some(d.message),
                _ => None,
            },
        };
        if p.tests.is_none() {
            called.extend(crate::start::calls_to(program, &procedure.value));
        }
        if let Some(why) = why {
            report(
                procedure.span,
                format!("the start `{name}` of program `{}` can't start: {why}", p.shown()),
                "a start names a procedure of the program's file with no parameters (R45), and a test program's a scenario (LN-1265): `test_check: check__verdict,` runs `procedure check__verdict(void)` (LN-1107)".to_string(),
            );
        }
    }
    for s in &p.starts {
        let norm = s.name.value.to_ascii_lowercase();
        let other = program.items.iter().find_map(|i| match i {
            crate::ast::Item::Function(f)
                if f.name.norm == norm && f.name.norm != s.procedure.value.to_ascii_lowercase() =>
            {
                Some(f)
            }
            _ => None,
        });
        if let Some(f) = other {
            report(
                s.name.span,
                format!(
                    "`--main {}` would name both the start `{}` (`{}`) and the routine `{}`",
                    s.name.value, s.name.value, s.procedure.value, f.name.text
                ),
                "a start's short name is what `--main` takes, so it names no other routine (LN-1107): rename the start, or the routine".to_string(),
            );
        }
    }
    diags.append(&mut called);
    diags
}

/// The content hash of a dependency's folder (LN-522): SHA-256 over its
/// files in a fixed order. Each file adds its path from the folder (parts
/// joined by `/`), a zero byte, its length as 8 bytes (most significant
/// first), and its contents, in the order of the paths' bytes. A file or
/// folder whose name starts with `.` is left out (version control's own
/// folders). Line ends are hashed as line feeds, so a checkout that writes
/// carriage returns and line feeds (on Windows) hashes the same as one
/// that doesn't.
///
/// Compared: Go's `dirhash` hashes a list of each file's SHA-256 and path,
/// raw bytes; Zig hashes each file's path and contents (and whether it is
/// executable) in path order; Cargo checks each file's SHA-256 against
/// the `.cargo-checksum.json` beside a vendored crate.
pub fn content_hash(dir: &Path) -> Result<String, String> {
    let mut files = Vec::new();
    list_files(dir, "", &mut files)?;
    files.sort();
    let mut h = crate::sha256::Sha256::new();
    for rel in files {
        let p = dir.join(&rel);
        let bytes = std::fs::read(&p).map_err(|e| format!("cannot read `{}`: {e}", p.display()))?;
        let mut text = Vec::with_capacity(bytes.len());
        let mut k = 0;
        while k < bytes.len() {
            if !(bytes[k] == b'\r' && bytes.get(k + 1) == Some(&b'\n')) {
                text.push(bytes[k]);
            }
            k += 1;
        }
        h.update(rel.as_bytes());
        h.update(&[0]);
        h.update(&(text.len() as u64).to_be_bytes());
        h.update(&text);
    }
    Ok(h.hex())
}

fn list_files(dir: &Path, prefix: &str, out: &mut Vec<String>) -> Result<(), String> {
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("cannot list `{}`: {e}", dir.display()))?;
    for e in entries {
        let e = e.map_err(|e| format!("cannot list `{}`: {e}", dir.display()))?;
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let path = e.path();
        if path.is_dir() {
            list_files(&path, &rel, out)?;
        } else if path.is_file() {
            out.push(rel);
        }
    }
    Ok(())
}

fn canonical_dir(disk: &mut Disk, shown: &Path) -> Result<PathBuf, String> {
    let at = if shown.as_os_str().is_empty() {
        Path::new(".")
    } else {
        shown
    };
    disk.canonical(at)
        .map_err(|e| format!("cannot read folder `{}`: {e}", at.display()))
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
#[derive(Clone)]
struct Resolved {
    module: String,
    /// The item's name in the importer: its new name if the `use` line
    /// renames it (R119, LN-668), else its own.
    name: Name,
    /// The item's name in its module.
    original: Name,
    /// A type or unit from the module's `.liner` (LN-664).
    is_type: bool,
}

impl Loader<'_> {
    /// The nearest folder at or above `dir` that holds the bakery, and the
    /// bakery, read and checked.
    fn find_root(&mut self, shown_dir: &Path, dir: &Path) -> Result<(), String> {
        let (mut shown, mut at) = (shown_dir.to_path_buf(), dir.to_path_buf());
        loop {
            let bakery = at.join(BAKERY);
            if self.disk.is_file(&bakery) {
                let text = self
                    .disk
                    .text(&bakery)
                    .map_err(|e| format!("cannot read `{}`: {e}", bakery.display()))?;
                let file = shown.join(BAKERY).display().to_string();
                let b = self.read_bakery(&file, &text);
                self.sources.recipes.push(Recipe {
                    file: file.clone(),
                    source: text,
                });
                self.bakery = Some((Rc::new(b), file));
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

    /// The clock of the program being built (LN-509), which every module
    /// of the build reads `release_time()` in.
    fn clock(&self) -> Option<String> {
        self.clock.clone()
    }

    /// Read and check a bakery (`bakery.rs`), reporting in its file.
    fn read_bakery(&mut self, file: &str, text: &str) -> Bakery {
        let (b, diags) = bakery::parse(text);
        for mut d in diags {
            d.file = Some(file.to_string());
            self.diags.push(d);
        }
        b
    }

    /// The target `--target` names: a bakery `target` block by its name,
    /// or else a system by its name, with that system's defaults (LN-524).
    /// Without `--target`, the bakery's first target for the system the
    /// compiler runs on, or else that system's defaults.
    fn select_target(&self, options: &Options) -> Result<Selected, LoadError> {
        let (blocks, file): (&[bakery::TargetBlock], &str) = match &self.bakery {
            Some((b, f)) => (&b.targets, f),
            None => (&[], ""),
        };
        let Some(name) = &options.target else {
            let host = Target::host();
            return Ok(blocks
                .iter()
                .find(|t| t.system == Some(host))
                .map_or_else(|| Selected::defaults(host), |t| Selected::of(t, host, file)));
        };
        if let Some(t) = blocks
            .iter()
            .find(|t| t.name.value == name.to_ascii_lowercase())
        {
            // A WebAssembly target is checked as for the machine running
            // the compiler (LN-2031).
            if t.wasm {
                return Ok(Selected::of(t, Target::host(), file));
            }
            // A target with a timing model and no system is analysed by
            // `lane timing`, never built for (LN-511).
            let Some(system) = t.system else {
                return Err(LoadError {
                    message: format!("the target `{name}` has no `system`: `lane timing --target {name}` analyses its timing, and Lane builds and runs for it once it has a back end for its core (LN-511)"),
                    usage: true,
                });
            };
            return Ok(Selected::of(t, system, file));
        }
        if let Some(system) = Target::parse(name) {
            return Ok(Selected::defaults(system));
        }
        if name.eq_ignore_ascii_case(crate::wasm::TARGET) {
            return Ok(Selected::wasm_defaults());
        }
        let mut names: Vec<String> = blocks
            .iter()
            .map(|t| format!("`{}`", t.name.value))
            .collect();
        let where_ = if names.is_empty() {
            "the systems are"
        } else {
            "the bakery's targets are"
        };
        if names.is_empty() {
            names = crate::native::target::ALL
                .iter()
                .map(|t| format!("`{}`", t.name()))
                .collect();
        } else {
            names.extend(
                crate::native::target::ALL
                    .iter()
                    .map(|t| format!("`{}`", t.name())),
            );
        }
        let rest = if where_ == "the systems are" {
            String::new()
        } else {
            ", and the systems".to_string()
        };
        Err(LoadError {
            message: format!(
                "unknown target `{name}`: {where_} {}{rest}",
                names.join(", ")
            ),
            usage: true,
        })
    }

    /// L0887 (LN-523): the bakery's `lane` version is this compiler's. A
    /// development build warns; a proven build refuses.
    fn check_lane_version(&mut self, b: &Bakery, file: &str, proven: bool) {
        let Some(lane) = b.project.as_ref().and_then(|p| p.lane.as_ref()) else {
            return;
        };
        if lane.value == LANE_VERSION || !bakery::is_version(&lane.value) {
            return;
        }
        let message = format!(
            "this project is built with Lane {}, and this is Lane {LANE_VERSION}",
            lane.value
        );
        let mut d = if proven {
            Diagnostic::error("L0887", lane.span, message)
                .with_help("a proven build uses the exact Lane its bakery names (LN-523): build with that compiler, or change `lane` once the project builds and passes with this one")
        } else {
            Diagnostic::warning("L0887", lane.span, message)
                .with_help("a development build goes on; a proven build will refuse (LN-523). Change `lane` once the project builds and passes with this compiler")
        };
        d.file = Some(file.to_string());
        self.diags.push(d);
    }

    /// L0889 (LN-527): each program block names a file that exists.
    fn check_programs(&mut self, b: &Bakery, file: &str) {
        let Some((root_shown, root)) = self.root.clone() else {
            return;
        };
        for p in &b.programs {
            let path = root.join(p.file());
            if !self.disk.is_file(&path) {
                let shown = root_shown.join(p.file()).display().to_string();
                let mut d = Diagnostic::error(
                    "L0889",
                    p.path.span,
                    format!("program `{}` has no file `{shown}`", p.shown()),
                )
                .with_help("a program is named by its file's path from the project root, with `::` between folders: `program tools::compare_routes` is `tools/compare_routes.lane` (LN-527)");
                d.file = Some(file.to_string());
                self.diags.push(d);
            }
        }
    }

    /// The bakery `program` block whose file is `path`, if one is.
    fn program_of<'b>(&mut self, b: &'b Bakery, path: &Path) -> Option<&'b bakery::Program> {
        let (_, root) = self.root.clone()?;
        let me = self.disk.canonical(path).ok()?;
        b.programs.iter().find(|p| {
            self.disk
                .canonical(&root.join(p.file()))
                .is_ok_and(|c| c == me)
        })
    }

    /// The dependencies (LN-521, LN-522, LN-470): each one's folder holds a
    /// bakery naming the package and version pinned here, its files hash
    /// to the pinned hash, and every dependency it pins in turn is pinned
    /// here, at the same version. A build reads only the project's own
    /// folders: it never uses the network.
    fn check_dependencies(&mut self, b: &Bakery, file: &str) -> Result<(), String> {
        let Some((root_shown, root)) = self.root.clone() else {
            return Ok(());
        };
        let report =
            |ld: &mut Loader, code: &'static str, span: Span, msg: String, help: String| {
                let mut d = Diagnostic::error(code, span, msg).with_help(help);
                d.file = Some(file.to_string());
                ld.diags.push(d);
            };
        // Each dependency's own bakery, once read.
        let mut theirs: Vec<(usize, Rc<Bakery>, String)> = Vec::new();
        for (k, dep) in b.dependencies.iter().enumerate() {
            let rel = dep.directory();
            let dir = root.join(&rel);
            let shown_dir = root_shown.join(&rel);
            let name = &dep.name.value;
            if !self.disk.is_dir(&dir) {
                let help = if dep.url.is_some() {
                    "run `lane fetch` to copy it into the project from its `url` (LN-521)"
                        .to_string()
                } else {
                    format!(
                        "copy the package into `{}`, or add a `url` and run `lane fetch` (LN-521)",
                        shown_dir.display()
                    )
                };
                report(
                    self,
                    "L0885",
                    dep.name.span,
                    format!(
                        "dependency `{name}` has no folder `{}`",
                        shown_dir.display()
                    ),
                    help,
                );
                continue;
            }
            let their_file = shown_dir.join(BAKERY).display().to_string();
            let bakery_path = dir.join(BAKERY);
            let Ok(text) = self.disk.text(&bakery_path) else {
                report(self, "L0885", dep.name.span, format!("dependency `{name}` has no `{their_file}`"), "a dependency is a project: its folder holds its bakery, whose `project` block names the package and its version".to_string());
                continue;
            };
            let their = self.read_bakery(&their_file, &text);
            if !self.sources.recipes.iter().any(|r| r.file == their_file) {
                self.sources.recipes.push(Recipe {
                    file: their_file.clone(),
                    source: text,
                });
            }
            let package = dep.package();
            let (their_name, their_version) = match &their.project {
                Some(p) => (
                    Some(p.name.value.clone()),
                    p.version.as_ref().map(|v| v.value.clone()),
                ),
                None => (None, None),
            };
            if their_name.as_deref() != Some(package) {
                let found = match &their_name {
                    Some(n) => format!("names the package `{n}`"),
                    None => "has no `project` block".to_string(),
                };
                let help = if dep.copy_of.is_some() {
                    "`copy_of` names the package this is a copy of, as its bakery's `project` block names it (LN-470)".to_string()
                } else {
                    format!("name the dependency as its package is named, or, for a second copy under another name, add `copy_of: {}` (LN-470)", their_name.as_deref().unwrap_or("its_package"))
                };
                report(self, "L0885", dep.name.span, format!("dependency `{name}` is the package `{package}`, but `{their_file}` {found}"), help);
                continue;
            }
            if let Some(v) = &dep.version {
                if their_version.as_deref() != Some(v.value.as_str()) {
                    let found =
                        their_version.map_or("no version".to_string(), |t| format!("version {t}"));
                    report(self, "L0885", v.span, format!("dependency `{name}` is pinned at {}, and `{their_file}` gives {found}", v.value), "the copy in the project is another version: fetch the version pinned here (`lane fetch`), or pin the one the copy is".to_string());
                    continue;
                }
            }
            // LN-522: the hash, on every build.
            let hash = self.disk.hash(&dir)?;
            match &dep.sha256 {
                None => {
                    report(
                        self,
                        "L0886",
                        dep.name.span,
                        format!("dependency `{name}` has no `sha256`"),
                        format!(
                            "run `lane fetch`: it writes the hash of `{}` into the bakery (LN-522)",
                            shown_dir.display()
                        ),
                    );
                    continue;
                }
                Some(h) if h.value != hash && bakery::is_sha256(&h.value) => {
                    let help = if dep.copy_of.is_some() {
                        "a second copy may be edited, so its hash is its own: if the change is meant, run `lane fetch` to write the new hash (LN-470, LN-522)"
                    } else {
                        "a file of the dependency changed since `lane fetch` wrote the hash: restore it (`lane fetch` copies it again from its `url`), or, if the change is meant, make the package a second copy (`copy_of`) and run `lane fetch` (LN-522)"
                    };
                    report(
                        self,
                        "L0886",
                        h.span,
                        format!(
                            "the files of `{}` don't match this hash: they hash to {hash}",
                            shown_dir.display()
                        ),
                        help.to_string(),
                    );
                    continue;
                }
                Some(_) => {}
            }
            let formats = Rc::new(their.formats.clone());
            theirs.push((k, Rc::new(their), their_file));
            self.packages.insert(
                name.clone(),
                Package {
                    root: (shown_dir, dir),
                    formats,
                },
            );
        }
        // LN-470: one version of each package. Every dependency a
        // dependency pins is pinned here too, by the same local name, at
        // the same version.
        for (k, their, their_file) in &theirs {
            let dep = &b.dependencies[*k];
            for need in &their.dependencies {
                let want = need.version.as_ref().map_or("", |v| v.value.as_str());
                let mine = b
                    .dependencies
                    .iter()
                    .find(|d| d.name.value == need.name.value);
                let same_package = b
                    .dependencies
                    .iter()
                    .find(|d| d.copy_of.is_none() && d.package() == need.package());
                match mine {
                    Some(m) if m.package() == need.package() => {
                        let have = m.version.as_ref().map_or("", |v| v.value.as_str());
                        if have != want {
                            self.two_versions(
                                file,
                                m,
                                have,
                                &dep.name.value,
                                their_file,
                                need.package(),
                                want,
                            );
                        }
                    }
                    Some(m) => {
                        report(self, "L0885", dep.name.span, format!("`{}` names `{}` the package `{}`, and this bakery names it the package `{}`", dep.name.value, need.name.value, need.package(), m.package()), "every dependency of a build is pinned in the root bakery under one name, as its dependencies name it".to_string());
                    }
                    None => match same_package {
                        Some(m) if m.version.as_ref().is_some_and(|v| v.value != want) => {
                            let have = m.version.as_ref().map_or("", |v| v.value.as_str());
                            self.two_versions(
                                file,
                                m,
                                have,
                                &dep.name.value,
                                their_file,
                                need.package(),
                                want,
                            );
                        }
                        _ => {
                            report(self, "L0885", dep.name.span, format!("`{}` needs `{}` {want}, which this bakery doesn't pin", dep.name.value, need.name.value), format!("every dependency of a build is pinned in the root bakery: add `dependency {} {{` with `version: \"{want}\",` and run `lane fetch`", need.name.value));
                        }
                    },
                }
            }
        }
        Ok(())
    }

    /// L0847 (LN-470): two versions of one package, named, with the three
    /// ways out.
    #[allow(clippy::too_many_arguments)]
    fn two_versions(
        &mut self,
        file: &str,
        mine: &bakery::Dependency,
        have: &str,
        who: &str,
        their_file: &str,
        package: &str,
        want: &str,
    ) {
        let span = mine.version.as_ref().map_or(mine.name.span, |v| v.span);
        let mut d = Diagnostic::error(
            "L0847",
            span,
            format!(
                "two versions of `{package}`: this bakery pins {have}, and `{who}` needs {want} (`{their_file}`)"
            ),
        )
        .with_help(format!(
            "a build holds one version of each package (LN-470). In this order: find a version of `{who}` that needs {have}; or, in a pinch, change the version `{who}`'s bakery asks for and check it still builds and passes its tests; or, last, keep a second copy of `{package}` {want} under another name (`dependency {package}_copy {{ copy_of: {package}, ... }}`) and import that copy by its own name"
        ));
        d.file = Some(file.to_string());
        self.diags.push(d);
    }

    /// The recipes that apply to files in `dir`: its own, then those of
    /// each folder above it up to the root (`root`, or the project's),
    /// each folder's in file-name order. Without a root, only its own
    /// folder's.
    fn recipes_for(
        &mut self,
        shown_dir: &Path,
        dir: &Path,
        root: Option<&Path>,
    ) -> Result<Vec<Recipe>, String> {
        let mut folders = vec![(shown_dir.to_path_buf(), dir.to_path_buf())];
        let root = match root {
            Some(r) => Some(r.to_path_buf()),
            None => self.root.as_ref().map(|(_, r)| r.clone()),
        };
        if let Some(root) = &root {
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
            let paths = self
                .disk
                .recipes_in(&at)
                .map_err(|e| format!("cannot list `{}`: {e}", at.display()))?;
            for p in paths {
                let source = self
                    .disk
                    .text(&p)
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

    /// LN-1340: the file parsed again with every type its `use` lines
    /// rename mapped back to the type's own name (`type_alias::rewrite`),
    /// or `None` if they rename none. A type is found in its module's
    /// `.liner` (LN-664), read here on its own; the module is loaded and
    /// checked later, when the `use` lines are resolved. A new name with
    /// `__`, the same as the old, or the name of a type the file's recipes
    /// declare is L1384, and the type is imported by its own name.
    fn rename_types(
        &mut self,
        uses: &[Use],
        source: &str,
        file: u16,
        package: Option<&str>,
        recipes: &[Recipe],
    ) -> Option<Parsed> {
        let mut aliases: Vec<(String, String)> = Vec::new();
        let mut own: Option<HashMap<String, String>> = None;
        for u in uses {
            let candidates: Vec<(&Name, &Name)> = u
                .items
                .iter()
                .zip(&u.aliases)
                .filter_map(|(o, a)| a.as_ref().map(|a| (o, a)))
                .filter(|(o, _)| !o.norm.contains("__"))
                .collect();
            if candidates.is_empty() {
                continue;
            }
            let Some(liner) = self.liner_path(u, package) else {
                continue;
            };
            let Ok(text) = self.disk.text(&liner) else {
                continue;
            };
            let spec = parse_spec(&text, 0, &self.limits, &mut Vec::new());
            for (original, alias) in candidates {
                let is_type = spec.iter().any(|t| {
                    !matches!(t, Item::Unit(_))
                        && declaration_of(t).is_some_and(|(n, _)| n.norm == original.norm)
                });
                if !is_type {
                    continue;
                }
                let own = own.get_or_insert_with(|| recipe_declarations(recipes, &self.limits));
                let problem = if alias.norm.contains("__") {
                    Some((
                        format!(
                            "`{}` is a type, so its new name is a type's name, with no `__`",
                            original.text
                        ),
                        format!(
                            "write `{} as {}`",
                            original.text,
                            alias.norm.replace("__", "_")
                        ),
                    ))
                } else if alias.norm == original.norm {
                    Some((
                        format!("`{} as {}` renames nothing", original.text, alias.text),
                        format!("write `{}` alone", original.text),
                    ))
                } else if let Some(file) = own.get(&alias.norm) {
                    Some((
                        format!("`{}` is a type `{file}` declares too (names ignore case)", alias.text),
                        "a name means one type in a file: give the imported type another new name, or import it by its own".to_string(),
                    ))
                } else if aliases.iter().any(|(n, _)| *n == alias.norm) {
                    Some((
                        format!("`{}` is the new name of two types", alias.text),
                        "give each type a new name of its own".to_string(),
                    ))
                } else {
                    None
                };
                match problem {
                    Some((message, help)) => self.diags.push(
                        Diagnostic::error("L1384", alias.span, message)
                            .with_help(format!("{help} (LN-1340)")),
                    ),
                    None => aliases.push((alias.norm.clone(), original.norm.clone())),
                }
            }
        }
        if aliases.is_empty() {
            return None;
        }
        Some(crate::parse_file_rewritten(
            source,
            file,
            &self.limits,
            &mut |tokens| crate::type_alias::rewrite(tokens, &aliases),
        ))
    }

    /// The `.liner` of the module a `use` line names, as `module` finds
    /// it, if its package is known.
    fn liner_path(&self, u: &Use, package: Option<&str>) -> Option<PathBuf> {
        let (root, parts): (PathBuf, &[Name]) = match u.kind {
            UseKind::Local => {
                let root = match package {
                    Some(p) => self.packages.get(p)?.root.1.clone(),
                    None => self.root.as_ref()?.1.clone(),
                };
                (root, &u.path[..])
            }
            UseKind::Lib => {
                let pkg = &u.path.first()?.norm;
                (self.packages.get(pkg)?.root.1.clone(), &u.path[1..])
            }
        };
        let (last, dirs) = parts.split_last()?;
        let dir = dirs.iter().fold(root, |p, d| p.join(&d.norm));
        Some(dir.join(format!("{}.liner", last.norm)))
    }

    /// The recipe files `recipes` read, by canonical path.
    fn canonical_set(&self, recipes: &[Recipe]) -> HashSet<PathBuf> {
        recipes
            .iter()
            .filter_map(|r| self.canonical.get(&r.file).cloned())
            .collect()
    }

    /// Load the modules of `uses`, and find each listed item. Returns the
    /// imported items, what each `use` line named, and the types and units
    /// imported from `.liner`s (LN-664), which the importer is checked
    /// with as if its recipes declared them.
    /// `package` is the dependency the importing file belongs to, if it
    /// isn't the root project.
    #[allow(clippy::type_complexity)]
    fn resolve(
        &mut self,
        uses: &[Use],
        recipes: &[Recipe],
        package: Option<&str>,
    ) -> Result<(Vec<Imported>, Vec<Resolved>, Vec<Item>), String> {
        let mut imported: Vec<Imported> = Vec::new();
        let mut resolved: Vec<Resolved> = Vec::new();
        let mut types: Vec<Item> = Vec::new();
        let mut crossing: Vec<(Rc<Module>, Item, Name, String)> = Vec::new();
        let mine = self.canonical_set(recipes);
        let own = recipe_declarations(recipes, &self.limits);
        for u in uses {
            if self.root.is_none() {
                self.diags.push(no_root(u.span));
                continue;
            }
            // Which package, and which module of it.
            let (pkg, path) = match u.kind {
                UseKind::Local => (package.map(str::to_string), u.module()),
                UseKind::Lib => {
                    let parts: Vec<&str> = u.path.iter().map(|n| n.norm.as_str()).collect();
                    let pkg = parts[0].to_string();
                    if parts.len() < 2 {
                        self.diags.push(
                            Diagnostic::error(
                                "L0842",
                                u.span,
                                format!("`use lib {pkg}` names a package but no module of it"),
                            )
                            .with_help(format!("name the module after the package: `use lib {pkg}::distance {{ ... }}` reads `distance.lane` and `distance.liner` from the dependency's folder")),
                        );
                        continue;
                    }
                    if !self.packages.contains_key(&pkg) {
                        let pinned = self.bakery.as_ref().is_some_and(|(b, _)| {
                            b.dependencies.iter().any(|d| d.name.value == pkg)
                        });
                        // A pinned dependency that failed its checks was
                        // reported in the bakery.
                        if !pinned {
                            self.diags.push(
                                Diagnostic::error(
                                    "L0842",
                                    u.path[0].span,
                                    format!("no dependency `{pkg}` is pinned in the bakery"),
                                )
                                .with_help(format!("`use lib` imports from a dependency the root bakery pins: add `dependency {pkg} {{` with its `version` and `url`, and run `lane fetch` (LN-521); for this project's own modules, write `use local`")),
                            );
                        }
                        continue;
                    }
                    (Some(pkg), parts[1..].join("."))
                }
            };
            let module = match &pkg {
                Some(p) => format!("{p}::{path}"),
                None => path.clone(),
            };
            let Some(m) = self.module(pkg.as_deref(), &path, &module, u.span)? else {
                continue;
            };
            for (k, original) in u.items.iter().enumerate() {
                let alias = u.aliases.get(k).cloned().flatten();
                // The name the importer knows the item by (LN-668).
                let item = alias.as_ref().unwrap_or(original);
                if resolved.iter().any(|r| {
                    r.name.norm == item.norm
                        || (r.original.norm == original.norm && r.module == module)
                }) {
                    let from = &resolved
                        .iter()
                        .find(|r| {
                            r.name.norm == item.norm
                                || (r.original.norm == original.norm && r.module == module)
                        })
                        .expect("found")
                        .module;
                    let (code, msg) = if *from == module {
                        ("L0843", format!("`{}` is imported twice", original.text))
                    } else {
                        (
                            "L0846",
                            format!(
                                "`{}` is imported from both `{}` and `{}` (names ignore case)",
                                item.text,
                                shown(from),
                                shown(&module)
                            ),
                        )
                    };
                    self.diags.push(
                        Diagnostic::error(code, item.span, msg)
                            .with_help("import each name once, from one module"),
                    );
                    continue;
                }
                if let Some(t) = m
                    .types
                    .iter()
                    .find(|t| declaration_of(t).is_some_and(|(n, _)| n.norm == original.norm))
                {
                    // A type's new name was mapped back before the file was
                    // parsed (LN-1340); one left here is a unit's, or one
                    // L1384 refused.
                    if let (Some(a), Item::Unit(_)) = (&alias, t) {
                        self.diags.push(renamed_unit(original, a, &module));
                    }
                    let item = original;
                    resolved.push(Resolved {
                        module: module.clone(),
                        name: item.clone(),
                        original: original.clone(),
                        is_type: true,
                    });
                    if let Some(file) = own.get(&item.norm) {
                        self.diags.push(
                            Diagnostic::error(
                                "L0846",
                                item.span,
                                format!(
                                    "`{}` is imported from `{}`, and `{file}` declares its own (names ignore case)",
                                    item.text,
                                    shown(&module)
                                ),
                            )
                            .with_help(format!(
                                "a name means one type in a file: if the two mean the same, remove the declaration from `{file}` and use the imported one; if they differ, rename one of them"
                            )),
                        );
                        continue;
                    }
                    crossing.push((m.clone(), t.clone(), item.clone(), module.clone()));
                    types.push(t.clone());
                    // A choice's encodings in its `.liner` come with it
                    // (LN-1161).
                    if let Item::Choice(c) = t {
                        types.extend(
                            m.types
                                .iter()
                                .filter(
                                    |e| matches!(e, Item::Encoding(e) if e.of.norm == c.name.norm),
                                )
                                .cloned(),
                        );
                    }
                    continue;
                }
                let Some(found) = m
                    .public
                    .iter()
                    .find(|p| item_norm(p) == Some(&original.norm))
                else {
                    let item = original;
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
                            "`{}` is private to `{}`: its `.liner` doesn't list it",
                            item.text,
                            shown(&module)
                        )
                    } else {
                        format!("`{}` has no public `{}`", shown(&module), item.text)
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
                crossing.push((m.clone(), found.clone(), original.clone(), module.clone()));
                let mut seen = found.clone();
                if let Some(a) = &alias {
                    if let Some(d) = bad_alias(found, original, a) {
                        self.diags.push(d);
                        continue;
                    }
                    rename_item(&mut seen, a);
                }
                imported.push(Imported {
                    module: module.clone(),
                    item: seen,
                });
                resolved.push(Resolved {
                    module: module.clone(),
                    name: item.clone(),
                    original: original.clone(),
                    is_type: false,
                });
            }
        }
        // Once every `use` line is read, so a type may be listed after the
        // function that names it.
        for (m, item, at, module) in &crossing {
            self.check_boundary(m, item, at, module, &mine, &mut types, package);
        }
        Ok((imported, resolved, types))
    }

    /// L0849: every type and unit an imported item names (a signature's,
    /// a constant's, a record's fields, an outcome's payloads, or a unit's
    /// definition) comes from a recipe the importer reads too, or from a
    /// `.liner`, and then the importer lists it (LN-664). `types` holds
    /// the types imported from `.liner`s; one that should have been listed
    /// is added to it once reported, so the importer's check doesn't
    /// report it again as unknown.
    #[allow(clippy::too_many_arguments)]
    fn check_boundary(
        &mut self,
        m: &Module,
        item: &Item,
        at: &Name,
        module: &str,
        mine: &HashSet<PathBuf>,
        types: &mut Vec<Item>,
        package: Option<&str>,
    ) {
        let module = shown(module);
        for w in depends_on(item) {
            let Some(file) = m.declared.get(&w) else {
                continue;
            };
            // Every file reads the language's own recipe.
            let seen = file == crate::process::RECIPE_FILE
                || self.canonical.get(file).is_some_and(|c| mine.contains(c))
                || types.iter().any(|t| {
                    declaration_of(t).is_some_and(|(n, f)| n.norm == w && f.as_ref() == Some(file))
                });
            if seen {
                continue;
            }
            let Some(owner) = self.liners.get(file).cloned() else {
                self.diags.push(
                    Diagnostic::error(
                        "L0849",
                        at.span,
                        format!(
                            "`{}` from `{module}` uses `{w}`, declared in `{file}`, which this file doesn't read",
                            at.text
                        ),
                    )
                    .with_help(
                        "recipes apply to their folder and the folders below it: declare the type or unit in the module's `.liner`, which its importers list in their `use` lines (LN-664), or in a recipe in a folder above both the module and this file",
                    ),
                );
                continue;
            };
            let line = use_line(&owner, package);
            let d = Diagnostic::error(
                "L0849",
                at.span,
                format!(
                    "`{}` from `{module}` uses `{w}`, which `{}` declares in its `.liner` and this file doesn't import",
                    at.text,
                    shown(&owner)
                ),
            )
            .with_help(format!(
                "list it in a `use` line, as any other item: `{line} {{ ..., {w} }};`"
            ));
            if let Some(t) = self.modules.get(&owner).cloned().flatten().and_then(|o| {
                o.types
                    .iter()
                    .find(|t| declaration_of(t).is_some_and(|(n, _)| n.norm == w))
                    .cloned()
            }) {
                types.push(t);
            }
            self.diags.push(d);
        }
    }

    /// Load, check, and remember the module `path` (the key `common.parsing`, for `common::parsing`) of
    /// `package` (or the root project), known as `module`
    /// (`geodesy::distance` for a dependency's), imported at `at`. `None`
    /// if it can't be used.
    /// The formats the holes of a file of `package` name (the root
    /// project's for `None`): its own bakery's (LN-526).
    fn formats(&self, package: Option<&str>) -> Rc<Vec<bakery::Format>> {
        match package {
            Some(p) => self.packages[p].formats.clone(),
            None => self
                .bakery
                .as_ref()
                .map_or_else(|| Rc::new(Vec::new()), |(b, _)| Rc::new(b.formats.clone())),
        }
    }

    fn module(
        &mut self,
        package: Option<&str>,
        path: &str,
        module: &str,
        at: Span,
    ) -> Result<Option<Rc<Module>>, String> {
        if let Some(k) = self.stack.iter().position(|m| m == module) {
            let mut cycle: Vec<String> = self.stack[k..].to_vec();
            cycle.push(module.to_string());
            self.diags.push(
                Diagnostic::error(
                    "L0844",
                    at,
                    format!(
                        "import cycle: {}",
                        cycle.iter().map(|m| shown(m)).collect::<Vec<_>>().join(" -> ")
                    ),
                )
                .with_help("modules may not import each other in a circle: move what both need into a third module that imports neither"),
            );
            return Ok(None);
        }
        if let Some(done) = self.modules.get(module) {
            return Ok(done.clone());
        }
        let (root_shown, root) = match package {
            Some(p) => self.packages[p].root.clone(),
            None => self.root.clone().expect("checked by the caller"),
        };
        let parts: Vec<&str> = path.split('.').collect();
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
        if !self.disk.is_file(&body_path) {
            missing.push(format!("its body `{body_shown}`"));
        }
        if !self.disk.is_file(&spec_path) {
            missing.push(format!("its spec `{spec_shown}`"));
        }
        if !missing.is_empty() {
            self.diags.push(
                Diagnostic::error(
                    "L0842",
                    at,
                    format!(
                        "module `{}` is missing {}",
                        shown(module),
                        missing.join(" and ")
                    ),
                )
                .with_help(match package {
                    None => format!(
                        "`use local {}` reads `{body_shown}` (the body) and `{spec_shown}` (the public signatures), from the project root, the folder holding `{BAKERY}`",
                        shown(module)
                    ),
                    Some(p) => format!(
                        "`use lib {p}::{}` reads `{body_shown}` (the body) and `{spec_shown}` (the public signatures), from the dependency's folder",
                        shown(path)
                    ),
                }),
            );
            self.modules.insert(module.to_string(), None);
            return Ok(None);
        }
        let mut read = |p: &Path| {
            self.disk
                .text(p)
                .map_err(|e| format!("cannot read `{}`: {e}", p.display()))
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
            path: spec_shown.clone(),
            source: spec_text.clone(),
        });
        self.stack.push(module.to_string());
        let mut parsed = parse_file_with(&body_text, body_id, &self.limits);
        (self.splice)(&mut parsed.program, body_id);
        let spec = parse_spec(&spec_text, spec_id, &self.limits, &mut self.diags);
        let spec = self.liner_types(spec, &spec_shown, &spec_path, &spec_text, Some(module))?;
        // R108 holds in a module's contracts too.
        self.diags.extend(crate::literals::check(&spec));
        let dir = canonical_dir(&mut self.disk, &dir)?;
        let recipes = self.recipes_for(&shown_dir, &dir, Some(&root))?;
        // LN-1340: a type renamed on a `use` line, mapped back to its own
        // name; the file is parsed again then, and spliced again.
        if let Some(renamed) =
            self.rename_types(&parsed.program.uses, &body_text, body_id, package, &recipes)
        {
            parsed = renamed;
            (self.splice)(&mut parsed.program, body_id);
        }
        let uses = parsed.program.uses.clone();
        let (imported, resolved, imported_types) = self.resolve(&uses, &recipes, package)?;
        self.match_spec(&spec, &parsed);
        // The spec's types and constants belong to the module: the body
        // uses them, and importers see them.
        let liner_types: Vec<Item> = spec
            .iter()
            .filter(|i| matches!(i, Item::Encoding(_)) || declaration_of(i).is_some())
            .cloned()
            .collect();
        let constants: Vec<Item> = spec
            .iter()
            .filter(|i| matches!(i, Item::Decl(_)))
            .cloned()
            .collect();
        let public_names: HashSet<String> = spec.iter().filter_map(item_norm).cloned().collect();
        let mut items = imported_types;
        items.extend(liner_types.iter().cloned());
        items.extend(constants);
        items.append(&mut parsed.program.items);
        parsed.program.items = items;
        parsed.program.public = Some(public_names.clone());
        let formats = self.formats(package);
        parsed.program.clock = self.clock();
        parsed.program.task_parts = self.parts.clone();
        parsed.program.devices = self.devices.clone();
        let (program, diags) = check_parsed_in(parsed, &recipes, imported, &self.limits, &formats);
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
        let mut public = crate::ranges::fold_signatures(&program, public);
        // A constant indexed by a choice keeps the choice as its dimension,
        // as the spec writes it, so an importer indexes it by the choice
        // too; checking replaced it with the number of members (LN-1101).
        restore_choice_dims(&mut public, &spec, &program.items);
        let mut declared = HashMap::new();
        for item in &program.items {
            let Some((name, file)) = declaration_of(item) else {
                continue;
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
                .filter(|r| !r.is_type)
                .map(|r| {
                    (
                        r.module.clone(),
                        r.original.norm.clone(),
                        r.name.norm.clone(),
                    )
                })
                .collect(),
            declared,
            types: liner_types,
        });
        self.modules.insert(module.to_string(), Some(m.clone()));
        self.order.push(module.to_string());
        Ok(Some(m))
    }

    /// The types and units a `.liner` declares (LN-664) take the `.liner`
    /// as their file, as a recipe's take the recipe: diagnostics in them
    /// name it, and the merged program holds each once. `module` is the
    /// module it belongs to, if it is imported. Returns the spec.
    fn liner_types(
        &mut self,
        mut spec: Vec<Item>,
        shown: &str,
        path: &Path,
        text: &str,
        module: Option<&str>,
    ) -> Result<Vec<Item>, String> {
        let mut any = false;
        for item in &mut spec {
            let file = match item {
                Item::Record(d) => &mut d.file,
                Item::Choice(d) => &mut d.file,
                Item::TextType(d) => &mut d.file,
                Item::Unit(d) => &mut d.file,
                Item::Outcome(d) => &mut d.file,
                Item::Encoding(d) => &mut d.file,
                _ => continue,
            };
            *file = Some(shown.to_string());
            any = true;
        }
        if !any {
            return Ok(spec);
        }
        let canonical = self
            .disk
            .canonical(path)
            .map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
        self.canonical.insert(shown.to_string(), canonical);
        if !self.sources.recipes.iter().any(|r| r.file == shown) {
            self.sources.recipes.push(Recipe {
                file: shown.to_string(),
                source: text.to_string(),
            });
        }
        if let Some(m) = module {
            self.liners.insert(shown.to_string(), m.to_string());
        }
        Ok(spec)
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
            // A fixed-point value's delta is part of its type (LN-108).
            let den = |d: &Option<Delta>| d.as_ref().map(crate::fixed::den);
            if params(f) == params(s)
                && (f
                    .params
                    .iter()
                    .zip(&s.params)
                    .any(|(a, b)| den(&a.delta) != den(&b.delta))
                    || den(&f.result_delta) != den(&s.result_delta))
            {
                problems.push("its deltas differ".to_string());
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
            let derives = |f: &Function| -> Vec<String> {
                f.derives
                    .iter()
                    .map(|d| {
                        let inputs: Vec<String> = d
                            .inputs
                            .iter()
                            .map(|p| p.show().to_ascii_lowercase())
                            .collect();
                        format!(
                            "{} {}",
                            d.output.show().to_ascii_lowercase(),
                            inputs.join(",")
                        )
                    })
                    .collect()
            };
            if derives(f) != derives(s) {
                problems.push("its `derives` lines differ".to_string());
            }
            let other = |f: &Function| {
                f.decreases
                    .iter()
                    .chain(&f.recursion)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            if !same_exprs(&other(f), &other(s)) {
                problems.push("its `decreases` and `recursion` lines differ".to_string());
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
    fn merge(
        &mut self,
        mut program: Program,
        root_imports: &HashMap<(String, String), String>,
    ) -> Program {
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
        // An item the program imports is named as the program names it,
        // its new name if its `use` line renames it (LN-668).
        let final_name = |module: &str, norm: &str, text: &str| -> String {
            match root_imports.get(&(module.to_string(), norm.to_string())) {
                Some(local) => local.clone(),
                None => format!("{module}:{text}"),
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
        let mut public_routines = std::collections::HashSet::new();
        for (name, m) in &modules {
            let mut renames: HashMap<String, String> = HashMap::new();
            for item in &m.program.items {
                if let Some(t) = item_text(item) {
                    let norm = t.to_ascii_lowercase();
                    renames.insert(norm.clone(), texts[&(name.clone(), norm)].clone());
                }
            }
            for (from, norm, local) in &m.imports {
                if let Some(t) = texts.get(&(from.clone(), norm.clone())) {
                    renames.insert(local.clone(), t.clone());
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
                        let public = m
                            .program
                            .public
                            .as_ref()
                            .is_some_and(|p| p.contains(&f.name.norm));
                        r.rename(&mut f.name);
                        if let Some(result) = &mut f.result {
                            r.rename(result);
                        }
                        walk::walk_function(&mut r, f);
                        if public {
                            public_routines.insert(f.name.norm.clone());
                        }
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
                    "`{}` from a recipe of `{}` is another type than the program's own `{}`",
                    tname.text,
                    shown(&module),
                    tname.text
                ),
            )
            .with_help("a module's internal types must not share a name with the program's; rename one, or declare it once in a recipe both read");
            d.file = file;
            self.diags.push(d);
        }
        items.append(&mut program.items);
        program.items = items;
        program.imported.clear();
        program.public_routines = public_routines;
        // Each module was analysed on its own: its proofs that checks
        // can't fail (R100) go with its items.
        for (_, m) in &modules {
            program.ranges.absorb(&m.program.ranges);
            // Its `range ?` locals held in 128 or 256 bits (LN-1753).
            program
                .wide_calculated
                .extend(m.program.wide_calculated.iter().map(|(s, w)| (*s, *w)));
            // An expression `lane debug` put in a module's routine
            // (LN-1720): its unit and delta, as the module's check found.
            if m.program.evaluated.is_some() {
                program.evaluated.clone_from(&m.program.evaluated);
            }
        }
        // The merged program is one program: its names and types again,
        // with every module's items (renamed) beside the program's own.
        program.typed = crate::typed::analyse(&mut program);
        program
    }
}

/// Parse a `.liner` as file number `file`.
pub(crate) fn parse_spec(
    source: &str,
    file: u16,
    limits: &Limits,
    diags: &mut Vec<Diagnostic>,
) -> Vec<Item> {
    // A spec declares types, so its declarations words are keywords (K11).
    let start = diags.len();
    let mut tokens = crate::lexer::lex_declarations(source, diags, &mut Vec::new());
    if file != 0 {
        for t in &mut tokens {
            t.span.file = file;
        }
        for d in &mut diags[start..] {
            d.span.file = file;
        }
    }
    let mut p = parser::Parser::new(&tokens)
        .with_source(source)
        .with_limits(limits);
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

/// A type or unit a recipe or `.liner` declares: its name and file.
fn declaration_of(item: &Item) -> Option<(&Name, &Option<String>)> {
    match item {
        Item::Unit(u) => Some((&u.name, &u.file)),
        Item::Outcome(o) => Some((&o.name, &o.file)),
        _ => type_of(item),
    }
}

/// The type and unit words an item relies on: a signature's result and
/// parameters, a constant's name, a record's fields, an outcome's
/// payloads, or the units a unit is defined from.
fn depends_on(item: &Item) -> Vec<String> {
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
        Item::Decl(d) => {
            words.extend(type_words(&d.name.norm));
            // `[heading]`: the choice that indexes it (R102, LN-1101).
            for dim in &d.dims {
                if let ExprKind::Name(n) = &dim.kind {
                    words.push(n.norm.clone());
                }
            }
        }
        Item::Record(r) => {
            for f in &r.fields {
                words.extend(type_words(&f.name.norm));
            }
        }
        Item::Outcome(o) => {
            for m in &o.members {
                for p in &m.payloads {
                    words.extend(type_words(&p.name.norm));
                }
            }
        }
        Item::Unit(u) => {
            let mut used = Used::default();
            for e in u.definition.iter().chain(&u.factor) {
                used.expr(&mut e.clone());
            }
            words.extend(used.names);
            if let Some(n) = &u.reading_of {
                words.push(n.norm.clone());
            }
        }
        _ => {}
    }
    words
}

/// Each public constant's dimensions that `spec` writes as a choice
/// (`[heading]`, R102) and checking replaced with its member count, as
/// the spec writes them (LN-1101).
fn restore_choice_dims(public: &mut [Item], spec: &[Item], items: &[Item]) {
    let is_choice = |norm: &str| {
        items
            .iter()
            .any(|i| matches!(i, Item::Choice(c) if c.name.norm == norm))
    };
    for item in public {
        let Item::Decl(d) = item else { continue };
        let Some(written) = spec.iter().find_map(|i| match i {
            Item::Decl(s) if s.name.norm == d.name.norm && s.dims.len() == d.dims.len() => Some(s),
            _ => None,
        }) else {
            continue;
        };
        for (dim, w) in d.dims.iter_mut().zip(&written.dims) {
            if matches!(&w.kind, ExprKind::Name(n) if is_choice(&n.norm)) {
                *dim = w.clone();
            }
        }
    }
}

/// How a file of `package` (the root project's for `None`) imports from
/// the module known as `module` (`geodesy::distance`, or `common.parsing`
/// for the root project's own).
fn use_line(module: &str, package: Option<&str>) -> String {
    match module.split_once("::") {
        Some((p, rest)) if Some(p) == package => format!("use local {}", shown(rest)),
        Some((p, rest)) => format!("use lib {p}::{}", shown(rest)),
        None => format!("use local {}", shown(module)),
    }
}

/// A module as a program writes it (R26, LN-006): its names joined by
/// `::`, `common::parsing` for the key `common.parsing` and
/// `geodesy::distance` for `geodesy::distance`. A module is known inside
/// the loader by a key whose package, if any, ends at its first `::`, so
/// a root folder and a dependency of one name stay two modules.
pub(crate) fn shown(module: &str) -> String {
    module.replace('.', "::")
}

/// The types and units `recipes` declare (lowercased), and in which file.
fn recipe_declarations(recipes: &[Recipe], limits: &Limits) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for r in recipes {
        let mut diags = Vec::new();
        let source = crate::command::blank(&r.source);
        let tokens = crate::lexer::lex_declarations(&source, &mut diags, &mut Vec::new());
        let mut p = parser::Parser::new(&tokens).with_limits(limits);
        for item in p.parse_recipe() {
            if let Some((name, _)) = declaration_of(&item) {
                out.entry(name.norm.clone())
                    .or_insert_with(|| r.file.clone());
            }
        }
    }
    out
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

/// L0845: every imported item is used. An imported type or unit is used
/// when a name in the file, or an item it imports or its recipes declare,
/// relies on it.
fn unused(program: &Program, resolved: &[Resolved]) -> Vec<Diagnostic> {
    if resolved.is_empty() {
        return Vec::new();
    }
    let mut used = Used::default();
    let mut items = program.items.clone();
    walk::walk_items(&mut used, &mut items);
    let mut types: HashSet<String> = HashSet::new();
    if resolved.iter().any(|r| r.is_type) {
        for n in used.names.iter().chain(&used.declared) {
            types.extend(type_words(n));
        }
        for item in program
            .items
            .iter()
            .chain(program.imported.iter().map(|i| &i.item))
        {
            types.extend(depends_on(item));
        }
    }
    resolved
        .iter()
        .filter(|r| {
            if r.is_type {
                !types.contains(&r.name.norm)
            } else {
                !used.names.contains(&r.name.norm)
            }
        })
        .map(|r| {
            Diagnostic::error(
                "L0845",
                r.name.span,
                format!(
                    "`{}` is imported from `{}` but never used",
                    r.name.text,
                    shown(&r.module)
                ),
            )
            .with_help("remove it from the `use` line (and the line, if it lists nothing else)")
        })
        .collect()
}

/// The names a program refers to, and the names it declares.
#[derive(Default)]
struct Used {
    names: HashSet<String>,
    declared: HashSet<String>,
}

impl VisitMut for Used {
    fn decl_name(&mut self, name: &mut Name, _module_level: bool) {
        self.declared.insert(name.norm.clone());
    }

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
pub(crate) fn same_range(a: &Option<RangeSpec>, b: &Option<RangeSpec>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(RangeSpec::Calculated { .. }), Some(RangeSpec::Calculated { .. })) => true,
        (
            Some(RangeSpec::Bounds {
                low: l1,
                high: h1,
                wrapping: w1,
                denominator: d1,
                ..
            }),
            Some(RangeSpec::Bounds {
                low: l2,
                high: h2,
                wrapping: w2,
                denominator: d2,
                ..
            }),
        ) => {
            shape(l1) == shape(l2)
                && shape(h1) == shape(h2)
                && w1.is_some() == w2.is_some()
                && d1.as_deref().map(shape) == d2.as_deref().map(shape)
        }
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

#[cfg(test)]
mod kept_tests {
    use super::*;

    /// LN-1721, LN-1722: a load given what an earlier one kept reads the
    /// files as that one read them, and takes the modules it checked when
    /// nothing changed them, to the same program.
    #[test]
    fn a_load_takes_the_modules_an_earlier_one_checked() {
        let dir = std::env::temp_dir().join(format!("lane-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("common")).unwrap();
        std::fs::write(dir.join(BAKERY), "").unwrap();
        std::fs::write(
            dir.join("common").join("twice.liner"),
            "function twice__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 18__count_i;\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("common").join("twice.lane"),
            "function twice__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 18__count_i {\n    return n__count_i * 2__count_i;\n} end twice__count_i;\n",
        )
        .unwrap();
        let source = "use local common::twice { twice__count_i };\n\nprocedure main(void) {\n    write_output(\"{twice__count_i(4__count_i)}\\n\");\n    return;\n} end main;\n";
        let path = dir.join("main.lane");
        std::fs::write(&path, source).unwrap();
        let first = load(&path, source).unwrap();
        assert!(first.diags.is_empty(), "{:#?}", first.diags);
        let kept = Kept::new(first.reads.clone());
        // Edited since: not read again.
        std::fs::write(dir.join("common").join("twice.lane"), "not Lane").unwrap();
        let options = Options::default();
        let names = |l: &Loaded| -> Vec<String> {
            l.program
                .items
                .iter()
                .filter_map(item_text)
                .map(str::to_string)
                .collect()
        };
        for same_modules in [true, true, false] {
            let earlier = Earlier {
                kept: &kept,
                same_modules,
            };
            let again =
                load_spliced(&path, source, &options, Some(earlier), &mut |_, _| {}).unwrap();
            assert!(again.diags.is_empty(), "{:#?}", again.diags);
            assert!(kept.modules.borrow().is_some());
            assert_eq!(names(&again), names(&first));
            let files = |l: &Loaded| -> Vec<(String, String)> { l.sources.file_table() };
            assert_eq!(files(&again), files(&first));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
