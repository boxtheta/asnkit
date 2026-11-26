// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! Where a name is, as seen from a module: defined in it, or imported,
//! through as many modules as import it from one another. The reading of
//! objects once all modules are parsed (`objects.rs`) and the view of the
//! information objects (`information.rs`) look names up with it.
//!
//! The compiler has a lookup of its own (`Compiler::lookup()`), which
//! follows imports the same way but over modules that resolving changes,
//! and fails with the messages of the errors of the Python compiler.

use crate::ast::Module;
use std::collections::HashMap;

/// What a name is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Section {
    Type,
    Value,
    Object,
    ObjectSet,
    Class,
}

impl Section {
    const ALL: [Section; 5] = [
        Section::Type,
        Section::Value,
        Section::Object,
        Section::ObjectSet,
        Section::Class,
    ];

    fn index(self) -> usize {
        self as usize
    }

    /// What a name of it is, in a message.
    pub(crate) fn what(self) -> &'static str {
        match self {
            Section::Type => "a type",
            Section::Value => "a value",
            Section::Object => "an object",
            Section::ObjectSet => "an object set",
            Section::Class => "a class",
        }
    }
}

/// Where a name is found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Found {
    /// In module `.0`, at index `.1` of the assignments of its section.
    At(usize, usize),
    /// Imported from a module that is not in the input, which may well
    /// have it.
    Elsewhere(String),
    /// Not defined, and not imported or imported from a module of the
    /// input that does not have it.
    Nowhere,
}

/// Where an import of a name leads.
#[derive(Debug, Clone)]
enum From {
    Module(usize),
    Missing(String),
}

/// The names of the assignments of each module, by section, and the
/// names each imports, to look a name up in time that does not grow with
/// the number of assignments.
pub(crate) struct Lookup {
    modules: HashMap<String, usize>,
    /// For each module, for each section, the first assignment of each
    /// name.
    defined: Vec<[HashMap<String, usize>; 5]>,
    /// For each module, the first import of each name.
    imported: Vec<HashMap<String, From>>,
}

impl Lookup {
    pub(crate) fn new(modules: &[Module]) -> Lookup {
        let mut names = HashMap::new();

        for (index, module) in modules.iter().enumerate() {
            names.entry(module.name.clone()).or_insert(index);
        }

        let defined = modules
            .iter()
            .map(|module| {
                let mut sections: [HashMap<String, usize>; 5] = Default::default();

                for section in Section::ALL {
                    let found = &mut sections[section.index()];
                    let mut add = |position: usize, name: &str| {
                        found.entry(name.to_string()).or_insert(position);
                    };

                    match section {
                        Section::Type => module
                            .types
                            .iter()
                            .enumerate()
                            .for_each(|(p, a)| add(p, &a.name)),
                        Section::Value => module
                            .values
                            .iter()
                            .enumerate()
                            .for_each(|(p, a)| add(p, &a.name)),
                        Section::Object => module
                            .objects
                            .iter()
                            .enumerate()
                            .for_each(|(p, a)| add(p, &a.name)),
                        Section::ObjectSet => module
                            .object_sets
                            .iter()
                            .enumerate()
                            .for_each(|(p, a)| add(p, &a.name)),
                        Section::Class => module
                            .object_classes
                            .iter()
                            .enumerate()
                            .for_each(|(p, a)| add(p, &a.name)),
                    }
                }

                sections
            })
            .collect();
        let imported = modules
            .iter()
            .map(|module| {
                let mut imported = HashMap::new();

                for import in &module.imports {
                    let from = match names.get(&import.module) {
                        Some(index) => From::Module(*index),
                        None => From::Missing(import.module.clone()),
                    };

                    for symbol in &import.symbols {
                        imported
                            .entry(symbol.clone())
                            .or_insert_with(|| from.clone());
                    }
                }

                imported
            })
            .collect();

        Lookup {
            modules: names,
            defined,
            imported,
        }
    }

    /// The index of the module `name`.
    pub(crate) fn module(&self, name: &str) -> Option<usize> {
        self.modules.get(name).copied()
    }

    /// The assignment `name` of `section` defined in `module`, not
    /// looking at its imports.
    pub(crate) fn defined(&self, module: usize, section: Section, name: &str) -> Option<usize> {
        self.defined[module][section.index()].get(name).copied()
    }

    /// Where `name` is, as seen from `module`: defined in it, or
    /// imported, from a module that defines it or imports it in turn. A
    /// name imported in a circle is nowhere.
    pub(crate) fn find(&self, module: usize, section: Section, name: &str) -> Found {
        let mut module = module;
        let mut through: Vec<usize> = Vec::new();

        loop {
            if let Some(index) = self.defined(module, section, name) {
                return Found::At(module, index);
            }

            if through.contains(&module) {
                return Found::Nowhere;
            }

            through.push(module);

            match self.imported[module].get(name) {
                Some(From::Module(from)) => module = *from,
                Some(From::Missing(from)) => return Found::Elsewhere(from.clone()),
                None => return Found::Nowhere,
            }
        }
    }

    /// `find()`, if it is found in the input.
    pub(crate) fn at(&self, module: usize, section: Section, name: &str) -> Option<(usize, usize)> {
        match self.find(module, section, name) {
            Found::At(m, index) => Some((m, index)),
            _ => None,
        }
    }
}
