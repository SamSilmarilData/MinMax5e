//! `tolerance`: test code compares floats through `mm_testkit::tolerance`, never against a
//! bound written inline (`CODING_STANDARDS.md`, "Floats compare bit for bit or within a stated
//! bound").
//!
//! It fails on a comparison (`<`, `<=`, `>`, `>=`) where one side is an `abs` call, as
//! `x.abs()` or `f64::abs(x)`, perhaps in parentheses, and the other side holds a float literal
//! anywhere in it, such as #15's `(got - expected).abs() < 0.0005` or `x.abs() <= 2.0 * eps`.
//!
//! Test code is every tracked Rust file under the `tests/` directory of a crate in `crates/`,
//! and, in those crates' other Rust files, every item, in a module, impl or trait, marked
//! `#[test]` or `#[cfg(…)]` with `test` in its predicate other than inside `not(…)`.
//! `crates/mm-testkit/src/tolerance.rs`, where the stated bounds live, is not scanned.
//!
//! Files are parsed with `syn`. The arguments of `assert!`, `debug_assert!` and
//! `prop_assert!` are parsed as expressions; an assert whose arguments do not parse fails as
//! `parse`, as does a file that does not parse. In any other macro, each brace group that parses
//! as a block is read, so the body of a test in `proptest! { … }` is checked.
//!
//! What it does not catch, each shown by a `limit_` test in `xtask/tests/tolerance.rs`:
//! - A bound built in a helper the guard cannot see: a function outside test code, in this
//!   crate or another, that a test calls.
//! - Tokens of a macro other than the assert family outside a brace group that parses as a
//!   block, such as `vec![(a - b).abs() < 0.5]` or a `println!` argument.
//! - A bound held in a name: a `const` outside the tolerance module, or a `let`. A named
//!   `const` is a judgement call for review.
//! - A statement marked as test code inside a function that is not, such as a
//!   `#[cfg(test)] let`.
//! - A bound compared without `abs`, such as `d < 0.5 && d > -0.5` or `d * d < 0.5`.

use std::path::Path;

use anyhow::Result;
use syn::punctuated::Punctuated;
use syn::visit::Visit;

use crate::Outcome;
use crate::git::tracked_files;
use crate::report::{Check as _, Report, at_line};

/// The guard's name, as its subcommand and its report give it.
pub const NAME: &str = "tolerance";

#[derive(Debug, Clone, Copy)]
enum Check {
    /// A comparison of an `abs` call against a float literal.
    InlineBound,
    /// A Rust file the guard cannot parse, so cannot check.
    Parse,
}

impl crate::report::Check for Check {
    fn name(self) -> &'static str {
        match self {
            Check::InlineBound => "inline-bound",
            Check::Parse => "parse",
        }
    }
}

/// Checks the test code in every tracked Rust file of the repository at `root`.
pub fn run(root: &Path) -> Result<Outcome> {
    let mut report = Report::new(NAME);
    let (mut test_files, mut test_items) = (0, 0);
    for file in tracked_files(root)? {
        let Some(scope) = scope(&file.path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&file.contents);
        match syn::parse_file(&text) {
            Ok(parsed) => {
                let mut scan = Scan {
                    in_test: scope == Scope::TestFile,
                    ..Scan::default()
                };
                scan.visit_file(&parsed);
                match scope {
                    Scope::TestFile => test_files += 1,
                    Scope::TestItems => test_items += scan.test_items,
                }
                for line in scan.bounds {
                    report.push(Check::InlineBound.problem(
                        at_line(&file.path, line),
                        "an `abs` call is compared with a float literal",
                    ));
                }
                for (line, message) in scan.unreadable {
                    report.push(Check::Parse.problem(at_line(&file.path, line), message));
                }
            }
            Err(err) => report.push(Check::Parse.problem(
                at_line(&file.path, line_of(err.span())),
                format!("cannot parse the file: {err}"),
            )),
        }
    }
    Ok(report.finish(
        &format!(
            "{test_files} test file(s) and {test_items} test item(s) elsewhere hold no inline \
             float bound"
        ),
        "Compare through `mm_testkit::tolerance`, or add the bound there with its source.",
    ))
}

/// The module whose bounds are the stated ones.
const TOLERANCE_MODULE: &str = "crates/mm-testkit/src/tolerance.rs";

/// Which of a Rust file's code is test code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// All of it: the file is under a crate's `tests/` directory.
    TestFile,
    /// The items, in a module, impl or trait, that [`marks_test`] marks, and what they hold.
    TestItems,
}

/// Which code of the file at `path` is scanned, if any: Rust files under `crates/` but the
/// tolerance module.
fn scope(path: &str) -> Option<Scope> {
    let rust = Path::new(path).extension().is_some_and(|e| e == "rs");
    if !rust || path == TOLERANCE_MODULE {
        return None;
    }
    let mut parts = path.split('/');
    if parts.next() != Some("crates") {
        return None;
    }
    let _crate = parts.next()?;
    Some(if parts.next() == Some("tests") {
        Scope::TestFile
    } else {
        Scope::TestItems
    })
}

/// The line index of a span's start.
fn line_of(at: proc_macro2::Span) -> usize {
    at.start().line.saturating_sub(1)
}

/// The macros whose arguments are parsed as comma-separated expressions.
const ASSERTS: [&str; 3] = ["assert", "debug_assert", "prop_assert"];

/// The inline bounds found in one file, and what could not be read.
#[derive(Debug, Default)]
struct Scan {
    /// Whether the code being visited is test code.
    in_test: bool,
    /// How many items marked as test code were entered from code that is not.
    test_items: usize,
    /// The line index of each bound, from 0.
    bounds: Vec<usize>,
    /// The line index and message of each assert whose arguments do not parse.
    unreadable: Vec<(usize, String)>,
}

impl<'ast> Visit<'ast> for Scan {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        self.enter(attrs(item), |scan| syn::visit::visit_item(scan, item));
    }

    fn visit_impl_item(&mut self, item: &'ast syn::ImplItem) {
        let attrs: &[syn::Attribute] = match item {
            syn::ImplItem::Const(i) => &i.attrs,
            syn::ImplItem::Fn(i) => &i.attrs,
            syn::ImplItem::Macro(i) => &i.attrs,
            syn::ImplItem::Type(i) => &i.attrs,
            _ => &[],
        };
        self.enter(attrs, |scan| syn::visit::visit_impl_item(scan, item));
    }

    fn visit_trait_item(&mut self, item: &'ast syn::TraitItem) {
        let attrs: &[syn::Attribute] = match item {
            syn::TraitItem::Const(i) => &i.attrs,
            syn::TraitItem::Fn(i) => &i.attrs,
            syn::TraitItem::Macro(i) => &i.attrs,
            syn::TraitItem::Type(i) => &i.attrs,
            _ => &[],
        };
        self.enter(attrs, |scan| syn::visit::visit_trait_item(scan, item));
    }

    fn visit_expr_binary(&mut self, expr: &'ast syn::ExprBinary) {
        if self.in_test && is_inline_bound(expr) {
            self.bounds.push(line_of(syn::spanned::Spanned::span(expr)));
        }
        syn::visit::visit_expr_binary(self, expr);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let Some(name) = mac.path.segments.last().map(|s| &s.ident) else {
            return;
        };
        if !self.in_test {
            return;
        }
        if ASSERTS.iter().any(|a| name == a) {
            match mac.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated) {
                Ok(args) => args.iter().for_each(|arg| self.visit_expr(arg)),
                Err(err) => self.unreadable.push((
                    line_of(err.span()),
                    format!("cannot parse the arguments of {name}!: {err}"),
                )),
            }
        } else {
            self.visit_blocks_in(mac.tokens.clone());
        }
    }
}

impl Scan {
    /// Visits an item with `attrs` through `visit`, as test code if `attrs` mark it so.
    fn enter(&mut self, attrs: &[syn::Attribute], visit: impl FnOnce(&mut Self)) {
        if self.in_test || !marks_test(attrs) {
            visit(self);
            return;
        }
        self.test_items += 1;
        self.in_test = true;
        visit(self);
        self.in_test = false;
    }

    /// Visits each brace group in `tokens` that parses as a block, such as a `proptest!` test's
    /// body, and looks inside each group that does not.
    fn visit_blocks_in(&mut self, tokens: proc_macro2::TokenStream) {
        for token in tokens {
            let proc_macro2::TokenTree::Group(group) = token else {
                continue;
            };
            let block = (group.delimiter() == proc_macro2::Delimiter::Brace)
                .then(|| {
                    syn::parse2::<syn::Block>(proc_macro2::TokenTree::Group(group.clone()).into())
                })
                .and_then(Result::ok);
            match block {
                Some(block) => self.visit_block(&block),
                None => self.visit_blocks_in(group.stream()),
            }
        }
    }
}

/// An item's outer attributes.
fn attrs(item: &syn::Item) -> &[syn::Attribute] {
    use syn::Item;
    match item {
        Item::Const(i) => &i.attrs,
        Item::Enum(i) => &i.attrs,
        Item::ExternCrate(i) => &i.attrs,
        Item::Fn(i) => &i.attrs,
        Item::ForeignMod(i) => &i.attrs,
        Item::Impl(i) => &i.attrs,
        Item::Macro(i) => &i.attrs,
        Item::Mod(i) => &i.attrs,
        Item::Static(i) => &i.attrs,
        Item::Struct(i) => &i.attrs,
        Item::Trait(i) => &i.attrs,
        Item::TraitAlias(i) => &i.attrs,
        Item::Type(i) => &i.attrs,
        Item::Union(i) => &i.attrs,
        Item::Use(i) => &i.attrs,
        _ => &[],
    }
}

/// Whether `attrs` mark an item as test code: `#[test]`, or a `#[cfg(…)]` that names `test`
/// other than inside `not(…)`.
fn marks_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("test")
            || (attr.path().is_ident("cfg")
                && attr
                    .parse_args::<syn::Meta>()
                    .is_ok_and(|cfg| cfg_names_test(&cfg)))
    })
}

/// Whether a cfg predicate names `test` other than inside `not(…)`.
fn cfg_names_test(cfg: &syn::Meta) -> bool {
    match cfg {
        syn::Meta::Path(path) => path.is_ident("test"),
        syn::Meta::List(list) if !list.path.is_ident("not") => list
            .parse_args_with(Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated)
            .is_ok_and(|inner| inner.iter().any(cfg_names_test)),
        _ => false,
    }
}

/// Whether `expr` orders an `abs` call against an expression holding a float literal.
fn is_inline_bound(expr: &syn::ExprBinary) -> bool {
    use syn::BinOp::{Ge, Gt, Le, Lt};
    if !matches!(expr.op, Lt(_) | Le(_) | Gt(_) | Ge(_)) {
        return false;
    }
    (is_abs(&expr.left) && has_float_literal(&expr.right))
        || (is_abs(&expr.right) && has_float_literal(&expr.left))
}

/// Whether `expr` is a call of `abs`, as `x.abs()` or `f64::abs(x)`, perhaps in parentheses.
fn is_abs(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::Paren(inner) => is_abs(&inner.expr),
        syn::Expr::MethodCall(call) => call.method == "abs" && call.args.is_empty(),
        syn::Expr::Call(call) => {
            call.args.len() == 1
                && matches!(&*call.func, syn::Expr::Path(func)
                    if func.path.segments.last().is_some_and(|s| s.ident == "abs"))
        }
        _ => false,
    }
}

/// Whether a float literal appears anywhere in `expr`.
fn has_float_literal(expr: &syn::Expr) -> bool {
    #[derive(Default)]
    struct Finder(bool);
    impl<'ast> Visit<'ast> for Finder {
        fn visit_lit_float(&mut self, _: &'ast syn::LitFloat) {
            self.0 = true;
        }
    }
    let mut finder = Finder::default();
    finder.visit_expr(expr);
    finder.0
}
