use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

struct Allowed {
    internal: BTreeSet<String>,
    external: BTreeSet<String>,
}

struct Member {
    name: String,
    internal: BTreeSet<String>,
    external: BTreeSet<String>,
}

fn members() -> Vec<Member> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap_or_else(|error| panic!("cargo metadata を動かせません: {error}"));
    let json: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("cargo metadata の出力を読めません: {error}"));
    let packages = json["packages"].as_array().cloned().unwrap_or_default();
    let own: BTreeSet<String> = packages
        .iter()
        .filter_map(|package| package["name"].as_str().map(str::to_string))
        .collect();

    packages
        .iter()
        .map(|package| {
            let name = package["name"].as_str().unwrap_or_default().to_string();
            let deps: BTreeSet<String> = package["dependencies"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|dep| dep["name"].as_str().map(str::to_string))
                .collect();
            let (internal, external) = deps.into_iter().partition(|dep| own.contains(dep));

            Member {
                name,
                internal,
                external,
            }
        })
        .collect()
}

fn table() -> BTreeMap<String, Allowed> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deps-allowed.toml");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("許可表を読めません: {error}"));
    let mut table = BTreeMap::new();
    let mut current = String::new();

    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            current = name.to_string();
            table.insert(
                current.clone(),
                Allowed {
                    internal: BTreeSet::new(),
                    external: BTreeSet::new(),
                },
            );
        } else if let Some((key, list)) = line.split_once('=') {
            let items = list
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|item| item.trim().trim_matches('"').to_string())
                .filter(|item| !item.is_empty())
                .collect();
            let entry = table
                .get_mut(&current)
                .unwrap_or_else(|| panic!("見出しの前の行: {line}"));
            match key.trim() {
                "internal" => entry.internal = items,
                "external" => entry.external = items,
                other => panic!("知らないキー: {other}"),
            }
        } else {
            panic!("読めない行: {line}");
        }
    }

    table
}

fn violations(members: &[Member], table: &BTreeMap<String, Allowed>) -> Vec<String> {
    let mut found = Vec::new();

    for member in members {
        let Some(allowed) = table.get(&member.name) else {
            found.push(format!("{} が許可表にありません", member.name));
            continue;
        };
        for dep in member.internal.difference(&allowed.internal) {
            found.push(format!(
                "{} → {dep} は許可された向きではありません",
                member.name
            ));
        }
        for dep in member.external.difference(&allowed.external) {
            found.push(format!(
                "{} が許可表に無い外部クレート {dep} を使っています",
                member.name
            ));
        }
    }

    found
}

fn member(name: &str, internal: &[&str], external: &[&str]) -> Member {
    let set = |names: &[&str]| names.iter().map(ToString::to_string).collect();

    Member {
        name: name.to_string(),
        internal: set(internal),
        external: set(external),
    }
}

#[test]
fn 自作クレートの依存は許可表の向きだけ() {
    let found = violations(&members(), &table());
    let internal: Vec<&String> = found.iter().filter(|line| line.contains('→')).collect();

    assert!(internal.is_empty(), "{internal:#?}");
}

#[test]
fn 外部クレートは許可表に載っているものだけ() {
    let found = violations(&members(), &table());
    let external: Vec<&String> = found
        .iter()
        .filter(|line| line.contains("外部クレート"))
        .collect();

    assert!(external.is_empty(), "{external:#?}");
}

#[test]
fn paint_domain_の外部依存は許可表にあるものだけ() {
    let all = members();
    let domain: Vec<Member> = all
        .into_iter()
        .filter(|member| member.name == "paint-domain")
        .collect();

    let found = violations(&domain, &table());

    assert_eq!(domain.len(), 1);
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn 許可表と実際のクレートの一覧が一致する() {
    let actual: BTreeSet<String> = members().into_iter().map(|member| member.name).collect();
    let listed: BTreeSet<String> = table().into_keys().collect();

    assert_eq!(actual, listed);
}

#[test]
fn 許可表は逆向きと横向きの依存を許していない() {
    let table = table();
    let internal = |name: &str| {
        table
            .get(name)
            .map(|allowed| allowed.internal.clone())
            .unwrap_or_default()
    };

    assert!(!internal("paint-cli").contains("paint-domain"));
    assert!(!internal("paint-web").contains("paint-infra"));
    assert!(!internal("paint-infra").contains("paint-web"));
    assert!(!internal("paint-domain").contains("paint-usecase"));
    assert!(!internal("paint-usecase").contains("paint-cli"));
}

#[test]
fn 逆向きや横向きの依存と新しい外部クレートは違反として見つかる() {
    let table = table();
    let bad = [
        member("paint-cli", &["paint-domain"], &[]),
        member("paint-web", &["paint-infra"], &[]),
        member("paint-domain", &[], &["rand"]),
    ];

    let found = violations(&bad, &table);

    assert_eq!(found.len(), 3, "{found:#?}");
    assert!(found[0].contains("paint-cli → paint-domain"));
    assert!(found[1].contains("paint-web → paint-infra"));
    assert!(found[2].contains("paint-domain が許可表に無い外部クレート rand"));
}

#[test]
fn 許可表に無いクレートは違反として見つかる() {
    let found = violations(&[member("paint-new", &[], &[])], &table());

    assert_eq!(found, ["paint-new が許可表にありません"]);
}
