use std::ops::Range;
use std::path::Path;
use std::process::Command;

use proc_macro2::{Span, TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, Visibility};

const MARKERS: [&str; 2] = ["EXTERNAL: ", "SAFETY: "];
const DERIVES_THAT_READ_DOCS: [&str; 5] = ["Parser", "Args", "Subcommand", "ValueEnum", "JsonSchema"];

const PLAIN: &str = "a comment must start with `EXTERNAL: ` or `SAFETY: `";
const DOC: &str = "a doc comment belongs on a library's public API only";

const ADVICE: &str =
    "Make the code say it: a better name, a smaller function, a type or a test. Then delete the comment.
Keep one only for what the code cannot say, because something outside this repository forces it:
  // EXTERNAL: Windows refuses to rename a folder while a file in it is open.
See \"Comments\" in docs/DEVELOPMENT.md.";

#[derive(Debug, PartialEq)]
struct Finding {
    line: usize,
    rule: &'static str,
}

pub fn run(root: &Path, paths: &[&str]) -> Result<(), String> {
    let mut report = String::new();
    let mut count = 0;
    for file in tracked_files(root, paths)? {
        let path = root.join(&file);
        if !path.exists() {
            continue;
        }
        let source = std::fs::read_to_string(&path).map_err(|e| format!("{file}: {e}"))?;
        let findings = if file.ends_with(".css") {
            check_css(&source)
        } else {
            check_rust(&source, in_library(root, &file)).map_err(|e| format!("{file}: {e}"))?
        };
        count += findings.len();
        for Finding { line, rule } in findings {
            report += &format!("{file}:{line}: {rule}\n");
        }
    }
    match count {
        0 => Ok(()),
        _ => Err(format!("{report}\n{count} comments to remove.\n{ADVICE}")),
    }
}

fn tracked_files(root: &Path, paths: &[&str]) -> Result<Vec<String>, String> {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "ls-files",
            "-z",
            "--deduplicate",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ])
        .args(paths)
        .output()
        .map_err(|e| format!("git ls-files: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .filter(|file| file.ends_with(".rs") || file.ends_with(".css"))
        .map(str::to_owned)
        .collect())
}

fn in_library(root: &Path, file: &str) -> bool {
    file.split_once("/src/")
        .is_some_and(|(krate, module)| !module.starts_with("bin/") && root.join(krate).join("src/lib.rs").exists())
}

fn check_css(source: &str) -> Vec<Finding> {
    source
        .match_indices("/*")
        .filter(|(at, _)| !is_marked(&source[*at..]))
        .map(|(at, _)| Finding {
            line: line_at(source, at),
            rule: PLAIN,
        })
        .collect()
}

fn check_rust(source: &str, library: bool) -> syn::Result<Vec<Finding>> {
    let tokens: TokenStream = source.parse()?;
    let mut findings = unmarked_plain_comments(source, tokens.clone());
    let mut docs = Docs {
        source,
        library,
        findings: Vec::new(),
    };
    docs.visit_file(&syn::parse2(tokens)?);
    findings.extend(docs.findings);
    findings.sort_by_key(|finding| finding.line);
    Ok(findings)
}

fn unmarked_plain_comments(source: &str, tokens: TokenStream) -> Vec<Finding> {
    let mut spans = Vec::new();
    collect_spans(tokens, &mut spans);
    spans.sort_by_key(|span| span.start);
    spans.push(source.len()..source.len());

    let mut findings = Vec::new();
    let mut end = 0;
    for span in spans {
        if span.start > end {
            findings.extend(unmarked_in_gap(source, end..span.start));
        }
        end = end.max(span.end);
    }
    findings
}

fn collect_spans(tokens: TokenStream, spans: &mut Vec<Range<usize>>) {
    for token in tokens {
        match token {
            TokenTree::Group(group) => {
                spans.push(group.span_open().byte_range());
                spans.push(group.span_close().byte_range());
                collect_spans(group.stream(), spans);
            }
            token => spans.push(token.span().byte_range()),
        }
    }
}

fn unmarked_in_gap(source: &str, gap: Range<usize>) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut at = gap.start;
    let mut continues_a_comment = false;
    for line in source[gap].split_inclusive('\n') {
        let text = line.trim_start();
        if text.is_empty() {
            continues_a_comment = false;
        } else {
            if !continues_a_comment && !is_marked(text) {
                findings.push(Finding {
                    line: line_at(source, at),
                    rule: PLAIN,
                });
            }
            continues_a_comment = true;
        }
        at += line.len();
    }
    findings
}

fn is_marked(comment: &str) -> bool {
    let text = comment.trim_start_matches(['/', '*']).trim_start();
    MARKERS.iter().any(|marker| text.starts_with(marker))
}

fn line_at(source: &str, at: usize) -> usize {
    source[..at].matches('\n').count() + 1
}

struct Docs<'a> {
    source: &'a str,
    library: bool,
    findings: Vec<Finding>,
}

impl Docs<'_> {
    fn check(&mut self, attrs: &[Attribute], allowed: bool) {
        let first = attrs.iter().find(|attr| self.is_doc_comment(attr.span()));
        if let Some(attr) = first.filter(|_| !allowed) {
            self.findings.push(Finding {
                line: attr.span().start().line,
                rule: DOC,
            });
        }
    }

    fn is_doc_comment(&self, span: Span) -> bool {
        let text = &self.source[span.byte_range()];
        text.starts_with("//") || text.starts_with("/*")
    }

    fn is_public_api(&self, vis: &Visibility) -> bool {
        self.library && matches!(vis, Visibility::Public(_))
    }

    fn check_fields(&mut self, fields: &syn::Fields, owner_allowed: bool, in_enum: bool) {
        for field in fields {
            let public = in_enum || matches!(field.vis, Visibility::Public(_));
            self.check(&field.attrs, owner_allowed && public);
        }
    }
}

fn docs_are_read_by_a_derive(attrs: &[Attribute]) -> bool {
    let mut found = false;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("derive")) {
        let _ = attr.parse_nested_meta(|meta| {
            found |= meta
                .path
                .segments
                .last()
                .is_some_and(|name| DERIVES_THAT_READ_DOCS.iter().any(|derive| name.ident == derive));
            Ok(())
        });
    }
    found
}

impl<'ast> Visit<'ast> for Docs<'_> {
    fn visit_file(&mut self, file: &'ast syn::File) {
        self.check(&file.attrs, false);
        for item in &file.items {
            self.visit_item(item);
        }
    }

    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        let read = docs_are_read_by_a_derive(&item.attrs);
        let allowed = read || self.is_public_api(&item.vis);
        self.check(&item.attrs, allowed);
        self.check_fields(&item.fields, allowed, read);
    }

    fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
        let allowed = docs_are_read_by_a_derive(&item.attrs) || self.is_public_api(&item.vis);
        self.check(&item.attrs, allowed);
        for variant in &item.variants {
            self.check(&variant.attrs, allowed);
            self.check_fields(&variant.fields, allowed, true);
        }
    }

    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        let allowed = self.is_public_api(&item.vis);
        self.check(&item.attrs, allowed);
        for member in &item.items {
            match member {
                syn::TraitItem::Fn(method) => {
                    self.check(&method.attrs, allowed);
                    if let Some(body) = &method.default {
                        self.visit_block(body);
                    }
                }
                syn::TraitItem::Const(constant) => self.check(&constant.attrs, allowed),
                syn::TraitItem::Type(ty) => self.check(&ty.attrs, allowed),
                other => visit::visit_trait_item(self, other),
            }
        }
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        self.check(&item.attrs, self.is_public_api(&item.vis));
        for inner in item.content.iter().flat_map(|(_, items)| items) {
            self.visit_item(inner);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.check(&item.attrs, self.is_public_api(&item.vis));
        self.visit_block(&item.block);
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.check(&item.attrs, self.is_public_api(&item.vis));
        self.visit_block(&item.block);
    }

    fn visit_impl_item_const(&mut self, item: &'ast syn::ImplItemConst) {
        self.check(&item.attrs, self.is_public_api(&item.vis));
        self.visit_expr(&item.expr);
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        self.check(&item.attrs, self.is_public_api(&item.vis));
        self.visit_expr(&item.expr);
    }

    fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
        self.check(&item.attrs, self.is_public_api(&item.vis));
        self.visit_expr(&item.expr);
    }

    fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
        self.check(&item.attrs, self.is_public_api(&item.vis));
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.check(&item.attrs, self.is_public_api(&item.vis));
    }

    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        self.check(std::slice::from_ref(attr), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(source: &str, library: bool) -> Vec<usize> {
        check_rust(source, library).unwrap().iter().map(|f| f.line).collect()
    }

    #[test]
    fn plain_comments_need_a_marker() {
        assert_eq!(lines("// Adds one.\nfn a() {}", true), [1]);
        assert_eq!(lines("fn a() {\n    b(); // Calls b.\n}", true), [2]);
        assert_eq!(lines("fn a() {}\n/* gone */", true), [2]);
        assert!(lines("// EXTERNAL: Windows locks it.\nfn a() {}", false).is_empty());
        assert!(lines("fn a() {\n    // SAFETY: checked above.\n    b();\n}", false).is_empty());
    }

    #[test]
    fn a_marker_covers_its_own_block_only() {
        assert!(lines("// EXTERNAL: Windows\n// locks it.\nfn a() {}", false).is_empty());
        assert_eq!(lines("// EXTERNAL: Windows.\n\n// Adds one.\nfn a() {}", false), [3]);
    }

    #[test]
    fn text_that_looks_like_a_comment_is_not_one() {
        assert!(
            lines(
                r##"const A: &str = "https://a.b /* c */"; const B: &str = r#"// d"#;"##,
                false
            )
            .is_empty()
        );
    }

    #[test]
    fn doc_comments_stay_on_the_public_api_of_a_library() {
        assert!(lines("/// Doc.\npub fn a() {}", true).is_empty());
        assert_eq!(lines("/// Doc.\npub fn a() {}", false), [1]);
        assert_eq!(lines("/// Doc.\npub(crate) fn a() {}", true), [1]);
        assert_eq!(lines("/// Doc.\nfn a() {}", true), [1]);
        assert_eq!(lines("//! Doc.\npub fn a() {}", true), [1]);
    }

    #[test]
    fn members_follow_their_owner() {
        assert!(
            lines(
                "pub enum A {\n    /// Doc.\n    B {\n        /// Doc.\n        c: u8 },\n}",
                true
            )
            .is_empty()
        );
        assert_eq!(lines("enum A {\n    /// Doc.\n    B,\n}", true), [2]);
        assert_eq!(
            lines(
                "pub struct A {\n    /// Doc.\n    b: u8,\n    /// Doc.\n    pub c: u8,\n}",
                true
            ),
            [2]
        );
        assert_eq!(lines("struct A;\nimpl A {\n    /// Doc.\n    fn b() {}\n}", true), [3]);
        assert_eq!(lines("fn a() {\n    /// Doc.\n    const B: u8 = 1;\n}", true), [2]);
    }

    #[test]
    fn a_derive_that_reads_docs_keeps_them() {
        assert!(
            lines(
                "#[derive(Debug, clap::Parser)]\n/// Help.\nstruct A {\n    /// Help.\n    b: u8,\n}",
                false
            )
            .is_empty()
        );
        assert!(lines("#[derive(Subcommand)]\nenum A {\n    /// Help.\n    B,\n}", false).is_empty());
    }

    #[test]
    fn css_comments_need_a_marker() {
        assert_eq!(check_css("a {}\n/* Buttons */\nb {}")[0].line, 2);
        assert!(check_css("/* EXTERNAL: Firefox paints a frame early. */\na {}").is_empty());
    }
}
