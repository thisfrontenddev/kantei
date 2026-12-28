//! The TypeScript types of what the pages are sent, made from the Rust
//! types: `apps/desktop/src/lib/wire.ts`.
//!
//! The file is in the repository, so the pages are checked without building
//! the Rust side. [`the_pages_have_the_types_the_app_sends`] fails when the
//! two differ and names the fields; `bun run types` writes the file anew.
//!
//! A type sent by a command belongs in [`generate`]; the types it is made of
//! come along by themselves.

use std::any::TypeId;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use nte_engine::{
    FightDetail, FightList, PacketDetail, PollResult, PullReport, RereadReport, SessionRow, Status,
};
use ts_rs::{Config, TypeVisitor, TS};

use crate::commands::{AppInfo, OverlayView, ShownVideo};

const HEADER: &str = "\
// Made from the Rust types by `bun run types`: do not edit.
// See apps/desktop/src-tauri/src/wire_types.rs.
// Timestamps ending in `Us` are microseconds since the Unix epoch.
";

/// Every type found so far, by name, as TypeScript.
struct Types {
    config: Config,
    seen: HashSet<TypeId>,
    found: BTreeMap<String, String>,
}

impl TypeVisitor for Types {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        if !self.seen.insert(TypeId::of::<T>()) {
            return;
        }
        // Only the project's own types have a file they would go to; the
        // others are numbers, lists and the like, written in place.
        if T::output_path().is_some() {
            let name = T::ident(&self.config);
            let docs = T::docs().unwrap_or_default();
            let text = laid_out(&format!("{docs}export {}", T::decl(&self.config)));
            let other = self.found.insert(name.clone(), text);
            assert!(other.is_none(), "two Rust types are both named {name}");
        }
        T::visit_dependencies(self);
        T::visit_generics(self);
    }
}

fn generate() -> String {
    let mut types = Types {
        // JSON has one kind of number, and the pages read it as `number`.
        config: Config::new().with_large_int("number"),
        seen: HashSet::new(),
        found: BTreeMap::new(),
    };
    // What the commands in `commands.rs` return.
    types.visit::<AppInfo>();
    types.visit::<Status>();
    types.visit::<PollResult>();
    types.visit::<PacketDetail>();
    types.visit::<SessionRow>();
    types.visit::<PullReport>();
    types.visit::<FightList>();
    types.visit::<FightDetail>();
    types.visit::<RereadReport>();
    types.visit::<ShownVideo>();
    types.visit::<OverlayView>();
    let mut text = HEADER.to_owned();
    for one in types.found.values() {
        text.push('\n');
        text.push_str(one);
        text.push('\n');
    }
    text
}

/// One field to a line, so that a difference between two files is a line
/// with a field in it. Comments are kept as they are.
fn laid_out(code: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    let mut rest = code;
    let new_line = |out: &mut String, depth: usize| {
        out.truncate(out.trim_end().len());
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    while let Some(next) = rest.chars().next() {
        if rest.starts_with("/**") {
            let (comment, after) = rest.split_at(rest.find("*/").map_or(rest.len(), |at| at + 2));
            // Rust's words for it, in the pages' words.
            let comment = comment
                .replace("`None`", "null")
                .replace("[`", "`")
                .replace("`]", "`");
            let lines: Vec<&str> = comment.lines().map(str::trim).collect();
            if let [_, only, _] = lines[..] {
                out.push_str(&format!("/** {} */", only.trim_start_matches("* ")));
            } else {
                out.push_str(&lines.join(&format!("\n{} ", "  ".repeat(depth))));
            }
            new_line(&mut out, depth);
            rest = after.trim_start();
            continue;
        }
        if next == '"' {
            let end = rest[1..].find('"').map_or(rest.len(), |at| at + 2);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        rest = &rest[next.len_utf8()..];
        match next {
            '{' => {
                depth += 1;
                out.push('{');
                new_line(&mut out, depth);
                rest = rest.trim_start();
            }
            '}' => {
                depth -= 1;
                new_line(&mut out, depth);
                out.push('}');
            }
            ',' if depth > 0 => {
                out.push(',');
                new_line(&mut out, depth);
                rest = rest.trim_start();
            }
            _ if next.is_whitespace() => {
                if !out.ends_with(char::is_whitespace) {
                    out.push(' ');
                }
            }
            _ => out.push(next),
        }
    }
    out
}

/// The lines of each type, without comments.
fn by_type(text: &str) -> BTreeMap<&str, Vec<&str>> {
    let mut types: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut name = "";
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("//") || line.starts_with("/*") {
            continue;
        }
        if line.starts_with("* ") || line == "*" || line == "*/" {
            continue;
        }
        if let Some(declared) = line.strip_prefix("export type ") {
            name = declared.split([' ', '=']).next().unwrap_or_default();
        }
        types.entry(name).or_default().push(line);
    }
    types
}

/// Each line one text has and the other lacks, with its type.
fn differences(file: &str, rust: &str) -> Vec<String> {
    let (file, rust) = (by_type(file), by_type(rust));
    let names: std::collections::BTreeSet<_> = file.keys().chain(rust.keys()).collect();
    let mut found = Vec::new();
    for name in names {
        let none = Vec::new();
        let (theirs, ours) = (
            file.get(*name).unwrap_or(&none),
            rust.get(*name).unwrap_or(&none),
        );
        let mut only = |from: &[&str], not_in: &[&str], whose: &str| {
            let mut left = not_in.to_vec();
            for line in from {
                match left.iter().position(|other| other == line) {
                    Some(at) => drop(left.remove(at)),
                    None => found.push(format!("  {name}: only in {whose}: {line}")),
                }
            }
        };
        only(theirs, ours, "wire.ts");
        only(ours, theirs, "Rust");
    }
    found
}

fn wire_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/wire.ts")
}

#[test]
fn the_pages_have_the_types_the_app_sends() {
    let file = std::fs::read_to_string(wire_file())
        .unwrap_or_default()
        .replace("\r\n", "\n");
    let rust = generate();
    if file == rust {
        return;
    }
    let mut found = differences(&file, &rust);
    if found.is_empty() {
        found.push("  only comments or the layout differ".to_owned());
    }
    panic!(
        "apps/desktop/src/lib/wire.ts is not what the Rust types say:\n{}\n\
         Change the Rust type, run `bun run types`, then follow the type errors in the pages.",
        found.join("\n")
    );
}

/// Not a check: `bun run types` runs this to write the file.
#[test]
#[ignore = "writes apps/desktop/src/lib/wire.ts; run it with `bun run types`"]
fn write_the_types() {
    std::fs::write(wire_file(), generate()).unwrap();
}

/// What in a type's code makes serde send something else than ts-rs writes
/// down: it reads serde's attributes, but not these.
fn unlike_what_is_sent(code: &str) -> Vec<String> {
    let mut found = Vec::new();
    // A type, with its attributes, ends at the line that closes it.
    for block in code.split("\n}") {
        let Some(at) = block.find("#[derive(") else {
            continue;
        };
        // The first derive of several may be of an earlier type without a body.
        let start = block[..at].rfind("\n\n").map_or(0, |at| at + 2);
        let block = &block[start..];
        let derives = |name: &str| {
            block.split("#[derive(").skip(1).any(|rest| {
                let list = rest.split(")]").next().unwrap_or_default();
                list.split(',')
                    .any(|one| one.trim().rsplit("::").next() == Some(name))
            })
        };
        if !derives("TS") {
            continue;
        }
        let name = ["struct ", "enum "]
            .iter()
            .filter_map(|word| block.split(word).nth(1))
            .filter_map(|rest| rest.split([' ', '<', '(', '{']).next())
            .next()
            .unwrap_or("?");
        if !derives("Serialize") {
            found.push(format!("{name}: is not sent by serde's own derive"));
        }
        for (index, _) in block.match_indices("#[serde(") {
            let rest = &block[index + "#[serde(".len()..];
            let end = rest.find(")]").unwrap_or(rest.len());
            let words: Vec<&str> = rest[..end].split(',').map(str::trim).collect();
            for word in words {
                let word = word.split([' ', '=', '(']).next().unwrap_or_default();
                let after = rest[end..].trim_start_matches(")]").trim_start();
                let wrong = match word {
                    "skip_serializing_if" => !after.starts_with("#[ts(optional)]"),
                    "skip_serializing" | "serialize_with" | "with" | "into" | "remote"
                    | "getter" => true,
                    _ => false,
                };
                if wrong {
                    found.push(format!("{name}: {word}"));
                }
            }
        }
    }
    found
}

#[test]
fn no_type_is_sent_in_another_shape_than_written_down() {
    fn look(folder: &Path, found: &mut Vec<String>) {
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            if path.is_dir() {
                look(&path, found);
            } else if path.extension().is_some_and(|it| it == "rs")
                && !path.ends_with("wire_types.rs")
            {
                let code = std::fs::read_to_string(&path)
                    .unwrap()
                    .replace("\r\n", "\n");
                let of_file = unlike_what_is_sent(&code);
                found.extend(
                    of_file
                        .iter()
                        .map(|one| format!("{}: {one}", path.display())),
                );
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    look(&root.join("src"), &mut found);
    for one in std::fs::read_dir(root.join("../../../crates")).unwrap() {
        look(&one.unwrap().path().join("src"), &mut found);
    }
    assert!(
        found.is_empty(),
        "the pages would be told something else than is sent. `skip_serializing_if` needs \
         `#[ts(optional)]` right below it; the others are not understood by ts-rs:\n  {}",
        found.join("\n  ")
    );
}

#[test]
fn attributes_the_types_do_not_follow_are_found() {
    let code = r#"
#[derive(Debug, TS, Serialize)]
pub struct Order {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fine: Option<u8>,
    #[serde(skip_serializing)]
    pub gone: u8,
}

#[derive(
    Serialize,
    ts_rs::TS,
)]
#[serde(rename_all = "camelCase", into = "String")]
pub struct Lines {
    #[serde(deserialize_with = "fine")]
    pub one: u8,
    #[serde(
        serialize_with = "hex"
    )]
    pub two: u8,
}

#[derive(TS)]
pub enum ByHand {
    One,
}

#[derive(Serialize)]
pub struct NotForThePages {
    #[serde(skip_serializing)]
    pub gone: u8,
}
"#;
    assert_eq!(
        unlike_what_is_sent(code),
        [
            "Order: skip_serializing_if",
            "Order: skip_serializing",
            "Lines: into",
            "Lines: serialize_with",
            "ByHand: is not sent by serde's own derive"
        ]
    );
}

#[test]
fn a_difference_names_the_type_and_the_field() {
    let file = laid_out("export type A = { one: number, two: string, };\nexport type B = \"x\";");
    let rust = laid_out("export type A = { one: number, other: string, };\nexport type B = \"x\";");
    assert_eq!(
        differences(&file, &rust),
        [
            "  A: only in wire.ts: two: string,",
            "  A: only in Rust: other: string,"
        ]
    );
}
