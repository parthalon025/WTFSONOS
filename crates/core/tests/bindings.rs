//! Writes the TypeScript side of the contract, and fails when the committed file is out of date.
//! To update it: `node scripts/check.mjs --update-bindings`.

#![allow(clippy::unwrap_used)]

use std::{
    any::TypeId,
    collections::{BTreeMap, HashSet},
    fmt::Write,
    path::Path,
};

use ts_rs::{Config, TS, TypeVisitor};
use wtfsonos_core::{ErrorReport, types::*, with_app_commands, with_events, with_speaker_commands};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/src/contract/bindings.ts");

#[derive(Default)]
struct Bindings {
    config: Config,
    seen: HashSet<TypeId>,
    /// Type name to declaration.
    types: BTreeMap<String, String>,
}

impl TypeVisitor for Bindings {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        if !self.seen.insert(TypeId::of::<T>()) {
            return;
        }
        // Only types with a file of their own need a declaration. Vec, Option and u8 do not.
        if T::output_path().is_some() {
            let docs = T::docs().unwrap_or_default();
            let declaration = format!("{docs}export {}\n", T::decl(&self.config));
            self.types.insert(T::ident(&self.config), declaration);
        }
        T::visit_dependencies(self);
        T::visit_generics(self);
    }
}

impl Bindings {
    fn name<T: TS + 'static + ?Sized>(&mut self) -> String {
        self.visit::<T>();
        // Rust's empty result arrives in JavaScript as null.
        if TypeId::of::<T>() == TypeId::of::<()>() { "null".into() } else { T::name(&self.config) }
    }
}

fn camel_case(name: &str) -> String {
    let mut words = name.split('_');
    let mut out = words.next().unwrap_or_default().to_owned();
    for word in words {
        out.push_str(&word[..1].to_uppercase());
        out.push_str(&word[1..]);
    }
    out
}

fn doc_comment(lines: &[&str]) -> String {
    match lines {
        [] => String::new(),
        [line] => format!("  /**{line} */\n"),
        _ => format!(
            "  /**\n{}   */\n",
            lines.iter().map(|l| format!("   *{l}\n")).collect::<String>()
        ),
    }
}

fn render() -> String {
    let mut bindings =
        Bindings { config: Config::new().with_large_int("number"), ..Default::default() };
    let mut commands = String::new();

    macro_rules! describe {
        ($($module:ident $(:: $inner:ident)? {
            $($(#[doc = $doc:literal])* $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*
        })*) => {$($(
            let args: Vec<String> = vec![$(
                format!("{}: {}", camel_case(stringify!($arg)), bindings.name::<$ty>())
            ),*];
            let args = if args.is_empty() {
                "Record<string, never>".to_owned()
            } else {
                format!("{{ {} }}", args.join("; "))
            };
            let result = bindings.name::<$ret>();
            commands.push_str(&doc_comment(&[$($doc),*]));
            let _ = writeln!(commands, "  {}: {{ args: {args}; result: {result} }};", stringify!($name));
        )*)*};
    }
    with_speaker_commands!(describe);
    with_app_commands!(describe);

    let mut events = String::new();
    macro_rules! describe_events {
        ($($name:literal: $payload:ty;)*) => {$(
            let _ = writeln!(events, "  '{}': {};", $name, bindings.name::<$payload>());
        )*};
    }
    with_events!(describe_events);
    // What a rejected command carries.
    bindings.visit::<ErrorReport>();

    let types: String = bindings.types.into_values().collect::<Vec<_>>().join("\n");
    format!(
        "// Generated from the Rust contract. Do not edit.\n\
         // Update with: node scripts/check.mjs --update-bindings\n\n\
         {types}\n\
         /** Every command: its arguments and what it resolves to. It rejects with an ErrorReport. */\n\
         export interface Commands {{\n{commands}}}\n\n\
         /** Every event and its payload. */\n\
         export interface Events {{\n{events}}}\n"
    )
}

#[test]
fn typescript_bindings_are_up_to_date() {
    let fresh = render();
    let path = Path::new(FILE);
    if std::env::var_os("WTFSONOS_UPDATE_BINDINGS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, &fresh).unwrap();
    }
    let committed = std::fs::read_to_string(path).unwrap_or_default().replace("\r\n", "\n");
    assert!(
        committed == fresh,
        "ui/src/contract/bindings.ts is out of date. Run: node scripts/check.mjs --update-bindings"
    );
}
