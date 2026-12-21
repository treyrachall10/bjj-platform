//! Architecture tests for the backend workspace.
//!
//! Rules are data: later layer crates add a row instead of rewriting the checker. Dependency
//! rules use `cargo_metadata`. A path-based source rule covers module crates that are still a
//! single crate, where a dependency on `sqlx` would otherwise be legal for infrastructure.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

use cargo_metadata::{DependencyKind, Metadata, MetadataCommand, Package};

const COMPOSITION_ROOT: &str = "bjj-backend";

const MODULE_IMPLEMENTATIONS: &[&str] = &[
    "bjj-account",
    "bjj-gym",
    "bjj-class-footage",
    "bjj-personal-roll",
];

/// Crates whose consumers are application code: they must stay free of SQLx and Axum.
const APPLICATION_FACING: &[&str] = &["bjj-uow"];

const FORBIDDEN_IN_APPLICATION_FACING: &[&str] = &[
    "sqlx",
    "sqlx-core",
    "sqlx-postgres",
    "axum",
    "tokio-postgres",
];

const FORBIDDEN_MODULE_SOURCE_TOKENS: &[&str] = &["sqlx", "bjj_postgres"];

/// Source paths inside a module crate that may mention SQLx or `bjj-postgres`.
const MODULE_INFRASTRUCTURE_PREFIXES: &[&str] = &["src/infrastructure/", "src/infrastructure.rs"];

#[derive(Clone, Copy)]
enum Selector {
    Named(&'static [&'static str]),
    Modules,
    Contracts,
    Shared,
    ApplicationFacing,
    EveryoneExceptCompositionRoot,
}

struct DependencyRule {
    id: &'static str,
    from: Selector,
    forbidden: Selector,
    /// When true, walk the resolved graph. When false, only direct workspace edges.
    transitive_external: bool,
}

/// Later layer crates extend this table. `transitive_external` is for third-party crates that
/// never appear as workspace members (`sqlx`, `axum`).
const DEPENDENCY_RULES: &[DependencyRule] = &[
    DependencyRule {
        id: "modules-do-not-depend-on-other-module-implementations",
        from: Selector::Modules,
        forbidden: Selector::Modules,
        transitive_external: false,
    },
    DependencyRule {
        id: "shared-crates-do-not-depend-on-modules",
        from: Selector::Shared,
        forbidden: Selector::Modules,
        transitive_external: false,
    },
    DependencyRule {
        id: "shared-crates-do-not-depend-on-contracts",
        from: Selector::Shared,
        forbidden: Selector::Contracts,
        transitive_external: false,
    },
    DependencyRule {
        id: "only-the-composition-root-depends-on-module-implementations",
        from: Selector::EveryoneExceptCompositionRoot,
        forbidden: Selector::Modules,
        transitive_external: false,
    },
    DependencyRule {
        id: "application-facing-crates-do-not-depend-on-sqlx-or-axum",
        from: Selector::ApplicationFacing,
        forbidden: Selector::Named(FORBIDDEN_IN_APPLICATION_FACING),
        transitive_external: true,
    },
    DependencyRule {
        id: "contracts-may-depend-on-uow-but-not-on-sqlx-or-axum",
        from: Selector::Contracts,
        forbidden: Selector::Named(FORBIDDEN_IN_APPLICATION_FACING),
        transitive_external: true,
    },
];

struct SourceRule {
    id: &'static str,
    crates: Selector,
    forbidden_tokens: &'static [&'static str],
    allowed_prefixes: &'static [&'static str],
}

const SOURCE_RULES: &[SourceRule] = &[SourceRule {
    id: "module-application-code-cannot-use-sqlx-or-bjj-postgres",
    crates: Selector::Modules,
    forbidden_tokens: FORBIDDEN_MODULE_SOURCE_TOKENS,
    allowed_prefixes: MODULE_INFRASTRUCTURE_PREFIXES,
}];

struct Graph {
    metadata: Metadata,
    workspace: BTreeSet<String>,
    packages: BTreeMap<String, Package>,
}

impl Graph {
    fn load() -> Self {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("bjj-backend lives in backend/app")
            .join("Cargo.toml");
        let metadata = MetadataCommand::new()
            .manifest_path(&manifest)
            .exec()
            .expect("cargo metadata");
        let workspace: BTreeSet<String> = metadata
            .workspace_packages()
            .into_iter()
            .map(|package| package.name.to_string())
            .collect();
        let packages = metadata
            .packages
            .iter()
            .cloned()
            .map(|package| (package.name.to_string(), package))
            .collect();
        Self {
            metadata,
            workspace,
            packages,
        }
    }

    fn matches(&self, selector: Selector, name: &str) -> bool {
        match selector {
            Selector::Named(names) => names.contains(&name),
            Selector::Modules => MODULE_IMPLEMENTATIONS.contains(&name),
            Selector::Contracts => is_contracts_crate(name),
            Selector::Shared => self.packages.get(name).is_some_and(is_shared_crate),
            Selector::ApplicationFacing => {
                APPLICATION_FACING.contains(&name) || is_contracts_crate(name)
            }
            Selector::EveryoneExceptCompositionRoot => {
                self.workspace.contains(name) && name != COMPOSITION_ROOT
            }
        }
    }

    fn direct_workspace_deps(&self, package_name: &str) -> BTreeSet<String> {
        let Some(package) = self.packages.get(package_name) else {
            return BTreeSet::new();
        };
        package
            .dependencies
            .iter()
            .filter(|dep| {
                dep.kind == DependencyKind::Normal || dep.kind == DependencyKind::Development
            })
            .map(|dep| dep.name.clone())
            .filter(|name| self.workspace.contains(name))
            .collect()
    }

    fn transitive_normal_dep_names(&self, package_name: &str) -> BTreeSet<String> {
        let resolve = self.metadata.resolve.as_ref().expect("resolve graph");
        let root = self.packages[package_name].id.clone();
        let mut seen = BTreeSet::new();
        let mut queue = VecDeque::from([root]);
        while let Some(id) = queue.pop_front() {
            if !seen.insert(id.clone()) {
                continue;
            }
            let node = resolve
                .nodes
                .iter()
                .find(|node| node.id == id)
                .expect("resolved node");
            for dep in &node.deps {
                let normal = dep
                    .dep_kinds
                    .iter()
                    .any(|kind| kind.kind == DependencyKind::Normal);
                if normal {
                    queue.push_back(dep.pkg.clone());
                }
            }
        }
        self.metadata
            .packages
            .iter()
            .filter(|package| seen.contains(&package.id))
            .map(|package| package.name.to_string())
            .collect()
    }
}

fn is_contracts_crate(name: &str) -> bool {
    name.ends_with("-contracts") || name.ends_with("_contracts")
}

fn is_shared_crate(package: &Package) -> bool {
    package
        .manifest_path
        .as_str()
        .replace('\\', "/")
        .contains("/shared/")
}

fn crate_root(package: &Package) -> PathBuf {
    PathBuf::from(package.manifest_path.as_std_path())
        .parent()
        .expect("manifest has a parent")
        .to_path_buf()
}

fn relative_unix(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn path_is_allowed(relative: &str, allowed_prefixes: &[&str]) -> bool {
    allowed_prefixes
        .iter()
        .any(|prefix| relative == prefix.trim_end_matches('/') || relative.starts_with(prefix))
        || relative.starts_with("tests/")
}

fn strip_comments(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut index = 0;
    while index < chars.len() {
        if let Some(next) = skip_comment(&chars, index) {
            index = next;
            continue;
        }
        if let Some(end) = literal_end(&chars, index) {
            out.extend(chars[index..end].iter());
            index = end;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn skip_comment(chars: &[char], index: usize) -> Option<usize> {
    if chars.get(index) != Some(&'/') {
        return None;
    }
    match chars.get(index + 1) {
        Some('/') => {
            let mut end = index + 2;
            while end < chars.len() && chars[end] != '\n' {
                end += 1;
            }
            Some(end)
        }
        Some('*') => {
            let mut end = index + 2;
            let mut depth = 1;
            while end < chars.len() && depth > 0 {
                if chars[end] == '/' && chars.get(end + 1) == Some(&'*') {
                    depth += 1;
                    end += 2;
                } else if chars[end] == '*' && chars.get(end + 1) == Some(&'/') {
                    depth -= 1;
                    end += 2;
                } else {
                    end += 1;
                }
            }
            Some(end)
        }
        _ => None,
    }
}

fn previous_is_ident(chars: &[char], index: usize) -> bool {
    index > 0 && is_ident_char(chars[index - 1])
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// End index (exclusive) of a string, raw string, byte string, C string, or char literal
/// that starts at `index`. Lifetimes are not char literals.
fn literal_end(chars: &[char], index: usize) -> Option<usize> {
    if previous_is_ident(chars, index) {
        return None;
    }
    if let Some(end) = raw_string_end(chars, index) {
        return Some(end);
    }
    let quote_at = match chars.get(index) {
        Some('"' | '\'') => index,
        Some('b' | 'c') if chars.get(index + 1) == Some(&'"') => index + 1,
        _ => return None,
    };
    let quote = chars[quote_at];
    if quote == '\'' {
        return char_literal_end(chars, quote_at);
    }
    let mut end = quote_at + 1;
    while end < chars.len() {
        match chars[end] {
            '\\' => end = (end + 2).min(chars.len()),
            '"' => return Some(end + 1),
            _ => end += 1,
        }
    }
    Some(chars.len())
}

fn raw_string_end(chars: &[char], index: usize) -> Option<usize> {
    let mut cursor = index;
    if matches!(chars.get(cursor), Some('b' | 'c')) {
        cursor += 1;
    }
    if chars.get(cursor) != Some(&'r') {
        return None;
    }
    cursor += 1;
    let mut hashes = 0;
    while chars.get(cursor) == Some(&'#') {
        hashes += 1;
        cursor += 1;
    }
    if chars.get(cursor) != Some(&'"') {
        return None;
    }
    cursor += 1;
    while cursor < chars.len() {
        if chars[cursor] == '"'
            && (0..hashes).all(|offset| chars.get(cursor + 1 + offset) == Some(&'#'))
        {
            return Some(cursor + 1 + hashes);
        }
        cursor += 1;
    }
    Some(chars.len())
}

fn char_literal_end(chars: &[char], quote_at: usize) -> Option<usize> {
    let next = *chars.get(quote_at + 1)?;
    if next == '\\' {
        let mut end = quote_at + 2;
        if chars.get(end) == Some(&'u') && chars.get(end + 1) == Some(&'{') {
            end += 2;
            while end < chars.len() && chars[end] != '}' {
                end += 1;
            }
            end += 1;
        } else if end < chars.len() {
            end += 1;
        }
        return (chars.get(end) == Some(&'\'')).then_some(end + 1);
    }
    if chars.get(quote_at + 2) == Some(&'\'') {
        return Some(quote_at + 3);
    }
    None
}

fn contains_ident(source: &str, ident: &str) -> bool {
    let bytes = source.as_bytes();
    let needle = ident.as_bytes();
    let mut start = 0;
    while let Some(offset) = source[start..].find(ident) {
        let at = start + offset;
        let before_ok = at == 0 || !is_ident_byte(bytes[at - 1]);
        let after = at + needle.len();
        let after_ok = after == bytes.len() || !is_ident_byte(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        start = at + 1;
    }
    false
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn check_dependency_rules(graph: &Graph) -> Vec<String> {
    let mut violations = Vec::new();
    for rule in DEPENDENCY_RULES {
        for from in &graph.workspace {
            if !graph.matches(rule.from, from) {
                continue;
            }
            if rule.transitive_external {
                let names = graph.transitive_normal_dep_names(from);
                for banned in names {
                    if graph.matches(rule.forbidden, &banned) && banned != *from {
                        violations.push(format!("{}: {from} depends on {banned}", rule.id));
                    }
                }
            } else {
                for to in graph.direct_workspace_deps(from) {
                    if from == &to {
                        continue;
                    }
                    if graph.matches(rule.forbidden, &to) {
                        violations.push(format!("{}: {from} -> {to}", rule.id));
                    }
                }
            }
        }
    }
    violations
}

fn check_source_rules(graph: &Graph) -> Vec<String> {
    let mut violations = Vec::new();
    for rule in SOURCE_RULES {
        for name in &graph.workspace {
            if !graph.matches(rule.crates, name) {
                continue;
            }
            let package = &graph.packages[name];
            let root = crate_root(package);
            let mut files = Vec::new();
            rust_files(&root.join("src"), &mut files);
            for file in files {
                let relative = relative_unix(&root, &file);
                if path_is_allowed(&relative, rule.allowed_prefixes) {
                    continue;
                }
                let source = strip_comments(&fs::read_to_string(&file).unwrap());
                for token in rule.forbidden_tokens {
                    if contains_ident(&source, token) {
                        violations
                            .push(format!("{}: {name} uses `{token}` in {relative}", rule.id));
                    }
                }
            }
        }
    }
    violations
}

fn check_cycles(graph: &Graph) -> Vec<String> {
    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut stack = Vec::new();
    let mut cycles = Vec::new();

    fn walk(
        graph: &Graph,
        node: &str,
        visiting: &mut BTreeSet<String>,
        visited: &mut BTreeSet<String>,
        stack: &mut Vec<String>,
        cycles: &mut Vec<String>,
    ) {
        if visited.contains(node) {
            return;
        }
        if !visiting.insert(node.to_owned()) {
            if let Some(start) = stack.iter().position(|entry| entry == node) {
                let mut cycle = stack[start..].to_vec();
                cycle.push(node.to_owned());
                cycles.push(format!("dependency cycle: {}", cycle.join(" -> ")));
            }
            return;
        }
        stack.push(node.to_owned());
        for dep in graph.direct_workspace_deps(node) {
            walk(graph, &dep, visiting, visited, stack, cycles);
        }
        stack.pop();
        visiting.remove(node);
        visited.insert(node.to_owned());
    }

    for name in &graph.workspace {
        walk(
            graph,
            name,
            &mut visiting,
            &mut visited,
            &mut stack,
            &mut cycles,
        );
    }
    cycles
}

fn assert_no_violations(violations: Vec<String>) {
    assert!(
        violations.is_empty(),
        "architecture rules failed:\n{}",
        violations.join("\n")
    );
}

#[test]
fn workspace_dependency_rules_hold() {
    let graph = Graph::load();
    assert_no_violations(check_dependency_rules(&graph));
}

#[test]
fn module_application_code_does_not_use_sqlx_or_bjj_postgres() {
    let graph = Graph::load();
    assert_no_violations(check_source_rules(&graph));
}

#[test]
fn workspace_has_no_dependency_cycles() {
    let graph = Graph::load();
    assert_no_violations(check_cycles(&graph));
}

#[test]
fn contracts_crates_are_allowed_to_depend_on_bjj_uow() {
    // A `*_contracts` crate may depend on `bjj-uow`. No contracts crate exists yet; the
    // allowance is that no rule forbids that edge.
    for rule in DEPENDENCY_RULES {
        if matches!(rule.from, Selector::Contracts | Selector::ApplicationFacing)
            && matches!(rule.forbidden, Selector::Named(names) if names.contains(&"bjj-uow"))
        {
            panic!("{} forbids contracts depending on bjj-uow", rule.id);
        }
    }
}

#[test]
fn rule_tables_are_populated() {
    assert!(!DEPENDENCY_RULES.is_empty());
    assert!(!SOURCE_RULES.is_empty());
}

#[test]
fn path_scan_sees_sqlx_after_slashes_inside_a_string() {
    let source = r#"fn _probe() { let _ = "http://example.com"; let sqlx = 1; let _ = sqlx; }"#;
    let scanned = strip_comments(source);
    assert!(
        contains_ident(&scanned, "sqlx"),
        "slashes inside a string must not hide later code: {scanned}"
    );
}

#[test]
fn path_scan_sees_bjj_postgres_after_slashes_inside_a_raw_string() {
    let source = r##"fn _probe() { let _ = r#"http://example.com"#; let bjj_postgres = 1; let _ = bjj_postgres; }"##;
    let scanned = strip_comments(source);
    assert!(
        contains_ident(&scanned, "bjj_postgres"),
        "slashes inside a raw string must not hide later code: {scanned}"
    );
}

#[test]
fn path_scan_ignores_sqlx_that_appears_only_in_a_comment() {
    let source = "fn ok() {}\n// use sqlx;\n/* bjj_postgres */\n";
    let scanned = strip_comments(source);
    assert!(!contains_ident(&scanned, "sqlx"), "{scanned}");
    assert!(!contains_ident(&scanned, "bjj_postgres"), "{scanned}");
}
