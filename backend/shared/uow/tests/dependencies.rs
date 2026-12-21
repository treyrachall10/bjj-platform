//! `bjj-uow` is what application code and contracts crates depend on, so it must stay free of
//! database and web framework types. (M1-10 generalises this into the architecture tests.)

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers are not `#[test]` fns

use std::collections::{BTreeSet, VecDeque};

use cargo_metadata::{MetadataCommand, Package};

#[test]
fn bjj_uow_depends_on_no_database_or_web_framework_crate() {
    let metadata = MetadataCommand::new().exec().unwrap();
    let resolve = metadata.resolve.as_ref().unwrap();
    let root = metadata
        .packages
        .iter()
        .find(|p| p.name.as_str() == "bjj-uow")
        .unwrap()
        .id
        .clone();

    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::from([root]);
    while let Some(id) = queue.pop_front() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let node = resolve.nodes.iter().find(|n| n.id == id).unwrap();
        // Normal dependencies only: dev-dependencies do not reach consumers.
        for dep in &node.deps {
            let is_normal = dep
                .dep_kinds
                .iter()
                .any(|k| k.kind == cargo_metadata::DependencyKind::Normal);
            if is_normal {
                queue.push_back(dep.pkg.clone());
            }
        }
    }

    let names: BTreeSet<&str> = metadata
        .packages
        .iter()
        .filter(|p: &&Package| seen.contains(&p.id))
        .map(|p| p.name.as_str())
        .collect();
    for forbidden in [
        "sqlx",
        "sqlx-core",
        "sqlx-postgres",
        "axum",
        "tokio-postgres",
    ] {
        assert!(
            !names.contains(forbidden),
            "bjj-uow depends on {forbidden}: {names:?}"
        );
    }
}
