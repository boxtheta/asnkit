// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! Parse and compile ASN.1 specifications to the files `asnkit` loads,
//! for an application to do it itself; the command `asnkitcc` is one
//! that does (`packages/asnkitcc`).
//!
//! ```
//! use asnkit_compiler::{Input, compile_to_asni, parse_to_asnst};
//!
//! let input = Input::String(
//!     "Foo DEFINITIONS ::= BEGIN Number ::= INTEGER (0..9) END".to_string(),
//! );
//!
//! // What a runtime loads, and the syntax tree for plugins.
//! let asni = compile_to_asni(&input)?;
//! let asnst = parse_to_asnst(&input)?;
//!
//! assert!(asni.starts_with(b"ASNI"));
//! assert!(!asnst.is_empty());
//! # Ok::<(), asnkit_compiler::Error>(())
//! ```
//!
//! `parse()` and `compile()` give the syntax tree in its readable form
//! and the nodes of a compiled specification in their compact form, as
//! JSON values, which is what the golden tests in `tests/golden/` hold
//! the compiler to. `plugin` runs a plugin on a specification (but not
//! in WebAssembly, which runs no programs), and `container` signs and
//! encrypts the files it writes.

// The grammar follows that of the Python parser closely, to be compared with
// it. These are the lints about its style.
#![allow(
    clippy::collapsible_if,
    clippy::large_enum_variant,
    clippy::redundant_guards,
    clippy::redundant_pattern_matching
)]

pub mod ast;
pub mod compact;
mod compile;
pub use compile::any_defined_by::{AnyDefinedBy, CompileOptions};
pub mod container;
mod data;
mod grammar;
pub mod information;
mod lookup;
mod objects;
mod pragma;
// A plugin is a program that is run, which WebAssembly has no way to.
#[cfg(not(target_arch = "wasm32"))]
pub mod plugin;
mod source;
mod values;
mod weight;

use serde_json::Value;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use winnow::error::ErrMode;

/// What to parse or compile. A way of giving it may be added in a minor
/// release.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum Input {
    /// The text of one specification.
    String(String),
    /// Files to read, in the order they are given, in the text encoding
    /// `encoding`.
    Files {
        paths: Vec<PathBuf>,
        encoding: String,
    },
}

/// What went wrong, as the kind of the error and its message. The kind is
/// `ParseError`, `CompileError` or `PluginError`. A message of a parse or
/// compile error tells where in the specification, with the file, the
/// line and the column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: String,
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for Error {}

/// Something that is likely to cause trouble, as its kind and its
/// message, which tells where in the specification as that of an error
/// does. The kinds are:
///
/// - `RecursiveType`: types that refer to themselves, which is valid
///   ASN.1, but whose values nest as deep as the data has them, which
///   decoders limit.
/// - Of information objects, which no type uses as the runtimes do not
///   check table constraints: `UnknownObjectClass`, an object or a set
///   of a class that is not defined or imported; `ObjectNotOfSyntax`,
///   an object that does not follow the syntax of its class, or gives
///   a field twice; `UnknownType`, a type setting that names a type
///   that does not exist; `SettingOfWrongKind`, a setting that is not
///   of the kind of its field, or an object of another class;
///   `MissingSetting`, an object with no setting of a field that needs
///   one; and `UnknownObject`, a name in an object set or an object
///   setting that names nothing. A value setting that is not a value
///   of the type of its field is an error, as any value that is not of
///   its type is.
/// - `LimitReached`: an object or an object set that meets a limit of
///   the compiler (see [`information`]), which says what is therefore
///   not checked; or a constraint that no runtime enforces, a limit of
///   asnkit, as the `SIZE` of a `CHARACTER STRING`, which counts the
///   characters of its character abstract syntax (X.680 51.5.4).
/// - [`NOT_READ`]: what is valid ASN.1 in an information object, an
///   object set or a class that the compiler does not read, as a
///   parameterized object or `EXCEPT` in a set, which is not wrong; it
///   says what is therefore not checked. It is told once for each
///   assignment, and once for each module not given that names are
///   imported from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub kind: String,
    pub message: String,
}

/// The kind of the warnings of what is valid ASN.1 that the compiler
/// does not read (see [`Warning`]), which `asnkitcc --quiet` does not
/// print.
pub const NOT_READ: &str = information::NOT_READ;

/// The kind of the warnings of what meets a limit of the compiler (see
/// [`Warning`]).
pub const LIMIT_REACHED: &str = information::LIMIT_REACHED;

/// The kind of a warning, to match without comparing its text: that of
/// [`Warning::kind`], as [`Warning::kind_of()`] tells it. A kind may be
/// added in a minor release.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WarningKind {
    RecursiveType,
    UnknownObjectClass,
    ObjectNotOfSyntax,
    UnknownType,
    SettingOfWrongKind,
    MissingSetting,
    UnknownObject,
    LimitReached,
    NotRead,
}

impl WarningKind {
    /// The text of the kind, as [`Warning::kind`] has it.
    pub fn as_str(self) -> &'static str {
        match self {
            WarningKind::RecursiveType => "RecursiveType",
            WarningKind::UnknownObjectClass => "UnknownObjectClass",
            WarningKind::ObjectNotOfSyntax => "ObjectNotOfSyntax",
            WarningKind::UnknownType => "UnknownType",
            WarningKind::SettingOfWrongKind => "SettingOfWrongKind",
            WarningKind::MissingSetting => "MissingSetting",
            WarningKind::UnknownObject => "UnknownObject",
            WarningKind::LimitReached => LIMIT_REACHED,
            WarningKind::NotRead => NOT_READ,
        }
    }

    const ALL: [WarningKind; 9] = [
        WarningKind::RecursiveType,
        WarningKind::UnknownObjectClass,
        WarningKind::ObjectNotOfSyntax,
        WarningKind::UnknownType,
        WarningKind::SettingOfWrongKind,
        WarningKind::MissingSetting,
        WarningKind::UnknownObject,
        WarningKind::LimitReached,
        WarningKind::NotRead,
    ];
}

impl Warning {
    /// The kind of the warning, or `None` if its text is of no kind of
    /// [`WarningKind`], as of a warning made outside the crate.
    pub fn kind_of(&self) -> Option<WarningKind> {
        WarningKind::ALL
            .into_iter()
            .find(|kind| kind.as_str() == self.kind)
    }
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

fn parse_error(message: String) -> Error {
    Error {
        kind: "ParseError".to_string(),
        message,
    }
}

/// The contents of the sources, and their names if they are files.
fn read_sources(input: &Input) -> Result<(Vec<String>, Option<Vec<String>>), Error> {
    match input {
        Input::String(text) => Ok((vec![text.clone()], None)),
        Input::Files { paths, encoding } => {
            let mut sources = Vec::new();
            let mut names = Vec::new();

            for path in paths {
                let bytes = std::fs::read(path).map_err(|e| Error {
                    kind: "OSError".to_string(),
                    message: format!("{}: {e}", path.display()),
                })?;

                // Only UTF-8 is read for now. Characters that are not are
                // replaced, as the Python compiler does.
                let _ = encoding;
                let text = String::from_utf8_lossy(&bytes);

                // A text file is read with every kind of line break as
                // one.
                sources.push(text.replace("\r\n", "\n").replace('\r', "\n"));
                names.push(path.display().to_string());
            }

            Ok((sources, Some(names)))
        }
    }
}

/// The metadata of the files made from an input: where the specifications
/// come from, and what made the file.
fn metadata_of(input: &Input, include_text: bool) -> Result<container::Metadata, Error> {
    let (sources, names) = read_sources(input)?;
    let sources = sources
        .into_iter()
        .enumerate()
        .map(|(index, text)| container::Source {
            name: names.as_ref().map(|names| {
                std::path::Path::new(&names[index])
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            }),
            text: Some(text),
            include_text,
        })
        .collect();

    Ok(container::Metadata {
        generator: Some(format!(
            "asnkit-compiler {} (Rust)",
            env!("CARGO_PKG_VERSION")
        )),
        sources,
    })
}

/// What a compiled module has, for those who want to tell of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSummary {
    pub name: String,
    pub types: usize,
    pub object_classes: usize,
}

/// The modules of the nodes of a compiled specification.
fn summarize(nodes: &Value) -> Vec<ModuleSummary> {
    // [1, [0, [2, name, [0, types...], [0, object classes...]], ...]]
    let count = |list: Option<&Value>| {
        list.and_then(Value::as_array)
            .map_or(0, |items| items.len().saturating_sub(1))
    };

    nodes
        .get(1)
        .and_then(Value::as_array)
        .map(|modules| {
            modules
                .iter()
                .skip(1)
                .map(|module| ModuleSummary {
                    name: module
                        .get(1)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    types: count(module.get(2)),
                    object_classes: count(module.get(3)),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What compiling an input to an `.asni` file makes, and tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compiled {
    /// The contents of the `.asni` file.
    pub asni: Vec<u8>,
    /// What each module has.
    pub modules: Vec<ModuleSummary>,
    /// What is likely to cause trouble: of the types, in their order,
    /// and then of the information objects, in the order of their
    /// assignments.
    pub warnings: Vec<Warning>,
}

/// The contents of the `.asni` file of an input.
pub fn compile_to_asni(input: &Input) -> Result<Vec<u8>, Error> {
    compile_to_asni_with_summary(input).map(|(data, _)| data)
}

/// Same as `compile_to_asni()`, and tells what the modules have.
pub fn compile_to_asni_with_summary(input: &Input) -> Result<(Vec<u8>, Vec<ModuleSummary>), Error> {
    compile_to_asni_with_summary_and_options(input, &CompileOptions::default())
}

/// Compiles a container with explicit ANY DEFINED BY mappings.
pub fn compile_to_asni_with_options(
    input: &Input,
    options: &CompileOptions,
) -> Result<Vec<u8>, Error> {
    compile_to_asni_with_summary_and_options(input, options).map(|(data, _)| data)
}

/// Compiles a container and summary with explicit ANY DEFINED BY mappings.
pub fn compile_to_asni_with_summary_and_options(
    input: &Input,
    options: &CompileOptions,
) -> Result<(Vec<u8>, Vec<ModuleSummary>), Error> {
    compile_to_asni_with_warnings(input, options).map(|compiled| (compiled.asni, compiled.modules))
}

/// Compiles an input to the contents of an `.asni` file, and tells what
/// its modules have and what in it is likely to cause trouble.
pub fn compile_to_asni_with_warnings(
    input: &Input,
    options: &CompileOptions,
) -> Result<Compiled, Error> {
    let (nodes, warnings) = compile_and_check(input, options)?;
    let modules = summarize(&nodes);
    let metadata = metadata_of(input, false)?;

    Ok(Compiled {
        asni: container::write_asni(&metadata, &nodes),
        modules,
        warnings,
    })
}

/// The contents of the `.asnst` file of an input, which has the text of
/// the specifications.
pub fn parse_to_asnst(input: &Input) -> Result<Vec<u8>, Error> {
    let tree = parse(input)?;
    let metadata = metadata_of(input, true)?;

    Ok(container::write_asnst(&metadata, &tree))
}

/// Parses an input to its syntax tree, in the readable form of a node
/// (see `docs/file_formats.md`).
pub fn parse(input: &Input) -> Result<Value, Error> {
    Ok(parse_tree(input)?.0.to_tree())
}

/// The syntax tree of an input, and the names of its files, if it is
/// files.
fn parse_tree(input: &Input) -> Result<(ast::SyntaxTree, Option<Vec<String>>), Error> {
    with_stack(|| parse_tree_here(input)).map(|(tree, names, ..)| (tree, names))
}

/// The syntax tree of an input, the names of its files, the warnings of
/// the real numbers that ask for a precision a double does not have, and
/// the bits of their doubles.
type Parsed = (
    ast::SyntaxTree,
    Option<Vec<String>>,
    Vec<Warning>,
    std::collections::HashSet<u64>,
);

/// How many of the warnings of a limit are told, before how many more
/// there are.
const SHOWN: usize = 5;

/// Warnings of `LimitReached` of real numbers, the first `SHOWN` of
/// them, and how many more there are.
pub(crate) fn limited_reals(messages: Vec<String>) -> Vec<Warning> {
    let count = messages.len();
    let mut warnings: Vec<Warning> = messages
        .into_iter()
        .take(SHOWN)
        .map(|message| Warning {
            kind: LIMIT_REACHED.to_string(),
            message,
        })
        .collect();

    if count > SHOWN {
        warnings.push(Warning {
            kind: LIMIT_REACHED.to_string(),
            message: format!(
                "{} more real numbers are held as doubles that have fewer digits than they are \
                 written with, which are not told: asnkit holds a REAL as a double of IEEE 754.",
                count - SHOWN
            ),
        });
    }

    warnings
}

/// How much stack the work of the compiler has, on a thread of its own:
/// what it reads in one another is bounded by its limits (see
/// [`information`] and `DEPTH`), and needs more than a caller may have
/// given its own thread, as 2 MiB. The thread is made for each call.
#[cfg(not(target_arch = "wasm32"))]
const STACK: usize = 64 << 20;

/// Runs `work` on a thread of its own, with a stack of `STACK`, and gives
/// what it gives, or panics as it does.
#[cfg(not(target_arch = "wasm32"))]
fn with_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("asnkit-compiler".to_string())
            .stack_size(STACK)
            .spawn_scoped(scope, work)
            .expect("a thread for the compiler")
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// WebAssembly has no threads: the work is done on the stack it has.
#[cfg(target_arch = "wasm32")]
fn with_stack<T>(work: impl FnOnce() -> T) -> T {
    work()
}

fn parse_tree_here(input: &Input) -> Result<Parsed, Error> {
    let (sources, names) = read_sources(input)?;
    let string = sources.join("\n");
    let sizes: Vec<usize> = sources.iter().map(|s| s.len() + 1).collect();
    let locator = Rc::new(source::Locator::new(&string, &sizes));

    let where_ = |source: usize| match &names {
        Some(names) => format!("in '{}' ", names[source]),
        None => String::new(),
    };

    let (stripped, pragmas) = match source::ignore_comments(&string) {
        Ok(stripped) => stripped,
        Err(error) => {
            let (source, line, column, marked) = locator.locate_error(error.offset);

            return Err(parse_error(format!(
                "Invalid ASN.1 syntax {}at line {line}, column {column}: '{marked}': {}.",
                where_(source),
                error.message
            )));
        }
    };

    if let Some((offset, number, real)) = source::number_with_zeros(&stripped) {
        let (source, line, column, _) = locator.locate_error(offset);
        let (what, clause) = match real {
            true => ("the integer part of a real number does", "X.680 12.9"),
            false => ("a number does", "X.680 12.8"),
        };

        return Err(parse_error(format!(
            "The number '{number}' has a zero before its other digits, which {what} not have \
             ({clause}), {}at line {line}, column {column}.",
            where_(source)
        )));
    }

    if let Some((offset, number, limit)) = source::real_beyond_double(&stripped) {
        let (source, line, column, _) = locator.locate_error(offset);
        let why = match limit {
            source::RealLimit::Infinite => "has no finite double of IEEE 754",
            source::RealLimit::Zero => "is not zero, and the double of IEEE 754 nearest it is",
        };

        let number = source::shown_number(number);

        return Err(parse_error(format!(
            "The real number {number} {why}, as which asnkit holds a REAL, a limit of asnkit: \
             a double is at most 1.7976931348623157e308, and at least 5e-324 but for zero, {}at \
             line {line}, column {column}.",
            where_(source)
        )));
    }

    // What asks for a precision a double does not have is told, the first
    // of them, and how many more.
    let mut reals = Vec::new();
    let mut imprecise = std::collections::HashSet::new();

    for (offset, number, double) in source::imprecise_reals(&stripped) {
        let (source, line, column, _) = locator.locate_error(offset);

        imprecise.insert(double.abs().to_bits());

        let number = source::shown_number(number);

        reals.push(format!(
            "The real number {number} is held as {double:e}, the double of IEEE 754 nearest \
             it, which has fewer digits than it is written with: asnkit holds a REAL as such a \
             double, a limit of asnkit, {}at line {line}, column {column}.",
            where_(source)
        ));
    }

    let warnings = limited_reals(reals);

    let mut grammar_input = grammar::make_input(&stripped, locator.clone());
    grammar::reset_failures();

    match grammar::parse_all(&mut grammar_input) {
        Ok(mut tree) => match pragma::attach(&mut tree, &pragmas, &stripped, &locator) {
            Ok(()) => Ok((tree, names, warnings, imprecise)),
            Err(error) => {
                let (source, line, column, marked) = locator.locate_error(error.offset);

                Err(parse_error(format!(
                    "Invalid pragma {}at line {line}, column {column}: '{marked}': {}.",
                    where_(source),
                    error.message
                )))
            }
        },
        Err(_) if grammar_input.state.conversion_error.is_some() => {
            let message = grammar_input.state.conversion_error.take().unwrap();

            match grammar_input.state.conversion_offset {
                Some(offset) => {
                    let (source, line, column, _) = locator.locate_error(offset);

                    Err(parse_error(format!(
                        "{message}, {}at line {line}, column {column}.",
                        where_(source)
                    )))
                }
                None => Err(parse_error(message)),
            }
        }
        Err(ErrMode::Backtrack(_) | ErrMode::Cut(_) | ErrMode::Incomplete(_)) => {
            let state = &grammar_input.state;
            let (source, line, column, marked) =
                locator.locate_error(grammar::error_offset(state.farthest));
            let expected = if state.expected.is_empty() {
                "Expected end of text".to_string()
            } else {
                format!("Expected {}", state.expected.join(" or "))
            };

            Err(parse_error(format!(
                "Invalid ASN.1 syntax {}at line {line}, column {column}: '{marked}': {expected}.",
                where_(source)
            )))
        }
    }
}

/// Compiles an input to the nodes of a compiled specification, in the
/// compact form of a node.
pub fn compile(input: &Input) -> Result<Value, Error> {
    compile_with_options(input, &CompileOptions::default())
}

/// Compiles nodes with explicit ANY DEFINED BY mappings.
pub fn compile_with_options(input: &Input, options: &CompileOptions) -> Result<Value, Error> {
    compile_and_check(input, options).map(|(nodes, _)| nodes)
}

/// The classes, the objects and the object sets of a specification,
/// with the work of reading them done: names followed through imports,
/// sets in sets opened, defaults applied, and values converted by the
/// types of their fields (see [`information`]). The specification is
/// compiled, and an error of it is that of `compile()`.
///
/// What could not be resolved is told in the `unresolved` of each object
/// and each set. The warnings of the specification are those of
/// `compile_to_asni_with_warnings()`.
///
/// **Not yet stable**: this function and the types of [`information`]
/// may change in a minor release, until the packages for RPC that use
/// them are stable.
///
/// ```
/// use asnkit_compiler::information::{Setting, SettingValue};
/// use asnkit_compiler::{Input, information_objects};
///
/// let input = Input::String(
///     "M DEFINITIONS ::= BEGIN
///      OP ::= CLASS { &Argument OPTIONAL, &code INTEGER UNIQUE }
///          WITH SYNTAX { [ARGUMENT &Argument] CODE &code }
///      Request ::= SEQUENCE { name UTF8String }
///      get OP ::= { ARGUMENT Request CODE 1 }
///      Ops OP ::= { get, ... }
///      END"
///         .to_string(),
/// );
/// let objects = information_objects(&input)?;
/// let ops = objects.object_set("M", "Ops").unwrap();
///
/// assert!(ops.is_resolved() && ops.extensible);
/// // A set names its objects, each held once in the view.
/// assert_eq!(
///     objects.setting(&objects[ops.objects[0]], "&code"),
///     Some(&Setting::Value(SettingValue::Integer(1)))
/// );
/// # Ok::<(), asnkit_compiler::Error>(())
/// ```
pub fn information_objects(input: &Input) -> Result<information::InformationObjects, Error> {
    compile_all(input, &CompileOptions::default()).map(|(_, _, objects)| objects)
}

/// The nodes of a compiled specification, and the warnings of it.
fn compile_and_check(
    input: &Input,
    options: &CompileOptions,
) -> Result<(Value, Vec<Warning>), Error> {
    compile_all(input, options).map(|(nodes, warnings, _)| (nodes, warnings))
}

/// The nodes of a compiled specification, its warnings, and its
/// information objects.
fn compile_all(
    input: &Input,
    options: &CompileOptions,
) -> Result<(Value, Vec<Warning>, information::InformationObjects), Error> {
    with_stack(|| compile_all_here(input, options))
}

fn compile_all_here(
    input: &Input,
    options: &CompileOptions,
) -> Result<(Value, Vec<Warning>, information::InformationObjects), Error> {
    let compile_error = |message| Error {
        kind: "CompileError".to_string(),
        message,
    };
    let (tree, files, real_warnings, imprecise) = parse_tree_here(input)?;
    // What the objects are read from, as resolving leaves them out.
    let parsed = tree.modules.clone();
    let mut compiler = compile::Compiler {
        modules: tree.modules,
        files,
        dropped_fields: Vec::new(),
        ends: Default::default(),
        written_defaults: std::cell::Cell::new(Some(crate::compile::WRITTEN_DEFAULTS)),
        taken_in: std::cell::Cell::new(0),
        copy_limit: crate::compile::TAKEN_IN_BYTES,
        shared_values: Default::default(),
        imprecise,
    };

    // What is written is checked: a value that is not of its type; and
    // what the types given actual parameters are with them, which the type
    // assignments that give them are told in. They are checked once the
    // parameterized types are what they are with their actual parameters,
    // in the modules as they are then, of which no copy is held, and told
    // once what the errors of the resolver are, as if they were checked
    // after it.
    let written = values::Values::new(&parsed);
    let mut checked = None;

    compiler
        .resolve_checking(&mut |modules, files, given| {
            checked = Some(written.check_written(files).and_then(|()| match given {
                true => values::Values::new(modules).check_instances(
                    files,
                    &values::instances(&parsed, files),
                    &written,
                ),
                false => Ok(written.told()),
            }));
        })
        .map_err(compile_error)?;
    compiler
        .apply_any_defined_by(options)
        .map_err(compile_error)?;

    let value_warnings = checked
        .unwrap_or_else(|| Ok(written.told()))
        .map_err(compile_error)?;

    let mut warnings = compiler.warnings();

    warnings.extend(real_warnings);
    warnings.extend(value_warnings);
    // What no runtime reads as a value is not written as one.
    warnings.extend(compiler.leave_out_unread_defaults());
    let (objects, object_warnings) =
        information::build(&parsed, &compiler).map_err(compile_error)?;

    warnings.extend(object_warnings);

    // What the checks read and kept is not held while the compiled
    // specification is written: the copy of the syntax tree and what the
    // checks of values found.
    drop(written);
    drop(parsed);
    compiler.ends.take();

    Ok((
        compile::compiled_compact(compiler.modules),
        warnings,
        objects,
    ))
}
