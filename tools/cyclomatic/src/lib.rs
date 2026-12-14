//! McCabe cyclomatic complexity for Rust, over `syn`.
//!
//! CC(fn) = 1 + `if` (each `else if` is its own `if`) + `while` / `while let` + `for`
//! + (match arms - 1) + match guards + `&&` + `||` + `?` + `let ... else`.
//!
//! Closures and nested blocks count toward the enclosing fn; nested `fn` items are
//! counted separately. `loop`, `break`, `return` and `if let` without `&&` add nothing
//! beyond the `if`. Test code (`#[cfg(test)]` items, `#[test]` fns) and `tests/` dirs are skipped.

use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};
use syn::{BinOp, ExprBinary, ExprForLoop, ExprIf, ExprMatch, ExprTry, ExprWhile, Local};

pub struct FnCc {
    pub name: String,
    pub line: usize,
    pub cc: usize,
}

#[derive(Default)]
struct Walker {
    stack: Vec<usize>,
    out: Vec<FnCc>,
}

impl Walker {
    fn bump(&mut self, n: usize) {
        if let Some(top) = self.stack.last_mut() {
            *top += n;
        }
    }

    fn function<F: FnOnce(&mut Self)>(&mut self, name: &syn::Ident, f: F) {
        self.stack.push(1);
        f(self);
        let cc = self.stack.pop().unwrap_or(1);
        self.out.push(FnCc {
            name: name.to_string(),
            line: name.span().start().line,
            cc,
        });
    }
}

fn is_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("test")
            || matches!(&a.meta, syn::Meta::List(l) if a.path().is_ident("cfg") && l.tokens.to_string().contains("test"))
    })
}

impl<'a> Visit<'a> for Walker {
    fn visit_item_fn(&mut self, i: &'a syn::ItemFn) {
        if !is_test(&i.attrs) {
            self.function(&i.sig.ident, |w| visit::visit_item_fn(w, i));
        }
    }
    fn visit_impl_item_fn(&mut self, i: &'a syn::ImplItemFn) {
        if !is_test(&i.attrs) {
            self.function(&i.sig.ident, |w| visit::visit_impl_item_fn(w, i));
        }
    }
    fn visit_trait_item_fn(&mut self, i: &'a syn::TraitItemFn) {
        if i.default.is_some() {
            self.function(&i.sig.ident, |w| visit::visit_trait_item_fn(w, i));
        }
    }
    fn visit_item_mod(&mut self, i: &'a syn::ItemMod) {
        if !is_test(&i.attrs) {
            visit::visit_item_mod(self, i);
        }
    }
    fn visit_expr_if(&mut self, i: &'a ExprIf) {
        self.bump(1);
        visit::visit_expr_if(self, i);
    }
    fn visit_expr_while(&mut self, i: &'a ExprWhile) {
        self.bump(1);
        visit::visit_expr_while(self, i);
    }
    fn visit_expr_for_loop(&mut self, i: &'a ExprForLoop) {
        self.bump(1);
        visit::visit_expr_for_loop(self, i);
    }
    fn visit_expr_match(&mut self, i: &'a ExprMatch) {
        let guards = i.arms.iter().filter(|a| a.guard.is_some()).count();
        self.bump(i.arms.len().saturating_sub(1) + guards);
        visit::visit_expr_match(self, i);
    }
    fn visit_expr_binary(&mut self, i: &'a ExprBinary) {
        if matches!(i.op, BinOp::And(_) | BinOp::Or(_)) {
            self.bump(1);
        }
        visit::visit_expr_binary(self, i);
    }
    fn visit_expr_try(&mut self, i: &'a ExprTry) {
        self.bump(1);
        visit::visit_expr_try(self, i);
    }
    fn visit_local(&mut self, i: &'a Local) {
        if i.init.as_ref().is_some_and(|init| init.diverge.is_some()) {
            self.bump(1);
        }
        visit::visit_local(self, i);
    }
}

pub fn analyze_source(src: &str) -> Result<Vec<FnCc>, syn::Error> {
    let file = syn::parse_file(src)?;
    let mut w = Walker::default();
    w.visit_file(&file);
    w.out.sort_by_key(|f| f.line);
    Ok(w.out)
}

/// All `.rs` files under `root`, skipping `target`, hidden dirs and `tests` dirs below `root`.
pub fn rust_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if p.is_dir() && !matches!(name.as_str(), "target" | "tests") && !name.starts_with('.')
            {
                todo.push(p);
            } else if p.extension().is_some_and(|e| e == "rs") {
                files.push(p);
            }
        }
    }
    files.sort();
    files
}

/// `entry` is `path::fn`; it matches when the reported `path::fn` ends with it.
pub fn allowed(allow: &[String], path: &str, name: &str) -> bool {
    let key = format!("{path}::{name}");
    allow.iter().any(|e| key.ends_with(e.as_str()))
}

pub fn parse_allow(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}
