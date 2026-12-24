//! The CLI's dependencies through methods and fields, described in
//! docs/architecture.md. A method of `Reader` can live in any sibling file, so
//! `self.save_task(..)` uses another module without importing it. rust-analyzer resolves
//! those calls, which makes this much slower than the source scan in the library tests.
#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};

use archrules::core::Fact;
use archrules::{Detail, Kind, Scope, Violation, Workspace, any_of, rule, rules};

fn child(unit: &[String]) -> Option<&str> {
    match unit {
        [krate, reader, child, ..] if krate == "readback_cli" && reader == "reader" => Some(child),
        _ => None,
    }
}

/// The modules on a shortest chain of dependencies from `from` to `to`.
fn chain<'a, T>(
    edges: &BTreeMap<(&'a str, &'a str), T>,
    from: &'a str,
    to: &str,
) -> Option<Vec<&'a str>> {
    let mut seen = BTreeSet::from([from]);
    let mut chains = vec![vec![from]];
    let mut next = 0;
    while next < chains.len() {
        let end = chains[next][chains[next].len() - 1];
        if end == to {
            return Some(chains.swap_remove(next));
        }
        for &(_, target) in edges.keys().filter(|(source, _)| *source == end) {
            if seen.insert(target) {
                let mut longer = chains[next].clone();
                longer.push(target);
                chains.push(longer);
            }
        }
        next += 1;
    }
    None
}

fn reader_cycles(scope: &Scope<'_>) -> Vec<Violation> {
    let facts = scope.facts();
    // The index files a method under its type, such as `reader::Reader::commit`. It
    // belongs to the module that holds its body, which its declaration records.
    let mut methods: BTreeMap<&[String], Vec<&[String]>> = BTreeMap::new();
    for declaration in &facts.declarations {
        if declaration.kind == "method" && !scope.ignores(&declaration.tags) {
            methods
                .entry(&declaration.path)
                .or_default()
                .push(&declaration.unit);
        }
    }

    // One example for each dependency between two children.
    let mut edges: BTreeMap<(&str, &str), (&Fact, String)> = BTreeMap::new();
    let mut library_calls = 0;
    let mut reader_calls = 0;
    for seen in scope.references().filter(|r| scope.selects(r.unit)) {
        let Some(from) = child(&seen.fact.unit) else {
            continue;
        };
        library_calls += usize::from(
            seen.reference.kind == "method-call"
                && ["std", "core", "alloc"].contains(&seen.reference.target[0].as_str()),
        );
        for (path, owner) in scope.owners(&seen) {
            // A field can share its name with a method. It belongs to its type's module.
            let bodies = methods
                .get(path.as_slice())
                .filter(|_| seen.reference.kind != "field");
            let targets = match bodies {
                Some(units) => units.clone(),
                None => owner
                    .map(|n| facts.units[n].as_slice())
                    .into_iter()
                    .collect(),
            };
            for to in targets.into_iter().filter_map(child) {
                if from != to {
                    reader_calls +=
                        usize::from(bodies.is_some() && seen.reference.kind == "method-call");
                    edges
                        .entry((from, to))
                        .or_insert_with(|| (seen.fact, path.join("::")));
                }
            }
        }
    }

    let reader = scope
        .unit(&["readback_cli".into(), "reader".into()])
        .expect("the terminal reader module");
    // Imports alone can look acyclic even if the index missed every cross-module call.
    if reader_calls == 0 || library_calls == 0 {
        return vec![scope.violation_of_unit(
            reader,
            Detail::custom(
                "missing method calls between reader modules or into the standard library. \
                 Check that rust-analyzer and rust-src are installed",
            ),
        )];
    }

    let mut violations = Vec::new();
    for (&(from, to), (fact, symbol)) in &edges {
        let Some(back) = chain(&edges, to, from) else {
            continue;
        };
        let cycle = back.join(" -> ");
        violations.push(scope.violation_at(
            fact,
            Detail::custom(format!(
                "uses {symbol}, creating the dependency {from} -> {to} in the cycle \
                 {from} -> {cycle}. Move the shared item below both modules or have the \
                 caller pass the value in"
            )),
        ));
    }
    violations
}

#[test]
fn reader_member_dependencies() {
    let code = Workspace::options(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .resolving_members()
        .load()
        .expect("read the Readback workspace with rust-analyzer (see rust-toolchain.toml)");

    let boundaries = [
        rule("CLI modules form no cycles through methods and fields")
            .modules(any_of(["readback_cli::**"]))
            .must_be_acyclic_between(any_of(["readback_cli::*"]))
            .because("keep target resolution independent of the terminal reader"),
        rule("only the reader builds a launch path with a heading")
            .modules(any_of(["readback_cli::**"]).except(["readback_cli::reader"]))
            .must_not_use(any_of(["readback_cli::target::Target::path_with_fragment"]))
            .because("use reader::launch_argument after checking for a live reader"),
        rule("terminal reader modules form no cycles through methods and fields")
            .modules(any_of(["readback_cli::reader::**"]))
            .must_satisfy(reader_cycles)
            .because("a method call is a dependency on the file that holds the method"),
        // The source scan cannot resolve `Self::new`, but rust-analyzer can. Neither
        // check catches `<Reader>::new`. Calls on an existing revision are its read
        // accessors.
        rule("terminal siblings cannot build a replacement revision through Self::new")
            .modules(
                any_of(["readback_cli::reader::**"])
                    .except(["readback_cli::reader", "readback_cli::reader::document"]),
            )
            .must_not_use(any_of([
                "readback_cli::reader::document::Revision",
                "readback_cli::reader::Reader::new",
            ]))
            .ignoring_kinds([Kind::MethodCall])
            .because("request changes through the document module"),
    ];
    rules(
        "Readback members",
        boundaries.map(|r| r.except_in_test_code()),
    )
    .check(&code);
}
