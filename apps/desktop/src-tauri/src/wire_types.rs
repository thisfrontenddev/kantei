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

/// ts-rs takes a field that is left out when empty for one that is always
/// there, unless told.
#[test]
fn a_field_that_can_be_left_out_is_marked_so() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folders = std::fs::read_dir(root.join("../../../crates"))
        .unwrap()
        .map(|one| one.unwrap().path().join("src"))
        .chain([root.join("src")]);
    for file in folders.flat_map(|folder| std::fs::read_dir(folder).unwrap()) {
        let path = file.unwrap().path();
        if !path.is_file() || path.ends_with("wire_types.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let mut sent = false;
        for (index, line) in lines.iter().enumerate() {
            if line.contains("#[derive(") {
                sent = line.contains("TS)");
            }
            assert!(
                !sent
                    || !line.contains("skip_serializing_if")
                    || lines
                        .get(index + 1)
                        .is_some_and(|next| next.contains("ts(optional)")),
                "{}:{}: write `#[ts(optional)]` below this line, or the pages are told the \
                 field is always there",
                path.display(),
                index + 1
            );
        }
    }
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
