//! Checks `match`: patterns, and that the cases cover everything exactly once.

use crate::checker::Definition;
use crate::names::Meaning;
use crate::program::*;
use crate::statements::FunctionChecker;
use crate::suggestions;
use crate::types::Ty;
use axiom_ast::{self as ast, ArmBody, BinaryOp, PatternKind};
use axiom_diagnostics::{Diagnostic, Span};

impl FunctionChecker<'_, '_> {
    /// Checks a `match`. With `used`, its cases must give a value. The second result says that no case reaches its end.
    pub fn match_value(&mut self, tree: &ast::Match, want: Option<&Ty>, span: Span, used: bool) -> (Value, bool) {
        let subject = self.value(&tree.subject, None);
        let subject = self.taken_apart(subject, tree.own);
        let own = subject.owned;
        let mut want = want.cloned();
        let mut arms: Vec<MatchArm> = Vec::new();
        let mut all_end = true;
        let mut good_patterns = true;
        for arm in &tree.arms {
            self.scopes.push(Vec::new());
            let errors = self.c.errors.len();
            let pattern = self.pattern(&arm.pattern, &subject.ty, own);
            good_patterns &= self.c.errors.len() == errors;
            let (body, value) = match &arm.body {
                ArmBody::Block(block) => {
                    let (body, ends) = self.block(block, false);
                    if used && !ends {
                        let wrong = "this case gives no value, but the `match` is used as one";
                        let fix = "write the value directly after `=>`; a block is only possible here when it ends in `return`, `break`, `continue` or a call that never returns";
                        self.error(Diagnostic::new("type-mismatch", block.span, wrong, fix));
                    }
                    all_end &= ends;
                    (body, None)
                }
                ArmBody::Value(tree) => {
                    let value = match (&want, &tree.kind) {
                        (_, ast::ExprKind::Match(inner)) if !used => {
                            let (value, ends) = self.match_value(inner, None, tree.span, false);
                            all_end &= ends;
                            self.scopes.pop();
                            arms.push(MatchArm { pattern, body: vec![Statement::Value(value)], value: None });
                            continue;
                        }
                        (Some(want), _) => self.expect(tree, want),
                        (None, _) => self.value(tree, None),
                    };
                    if value.ty == Ty::Never {
                        (vec![Statement::Value(value)], None)
                    } else if used {
                        all_end = false;
                        if want.is_none() && value.ty != Ty::Error {
                            want = Some(value.ty.clone());
                        }
                        (Vec::new(), Some(value))
                    } else {
                        all_end = false;
                        self.unused(&value);
                        (vec![Statement::Value(value)], None)
                    }
                }
            };
            self.scopes.pop();
            arms.push(MatchArm { pattern, body, value });
        }
        if !subject.ty.has_error() && good_patterns {
            self.check_coverage(tree, &subject.ty, &arms);
        }
        let ty = if !used {
            if all_end && !arms.is_empty() { Ty::Never } else { Ty::Unit }
        } else if all_end {
            Ty::Never
        } else {
            want.unwrap_or(Ty::Error)
        };
        // Either every case gives a new value, or the whole `match` counts as borrowed until someone owns it.
        let owned = used && arms.iter().filter_map(|a| a.value.as_ref()).all(|v| v.owned);
        let value = Value { kind: ValueKind::Match(Box::new(MatchValue { subject, own, arms })), ty, span, owned };
        let value = if owned { value } else if used { self.settle_match(value) } else { value };
        (value, all_end)
    }

    /// When some cases give new values and others borrowed ones, all of them have to be owned.
    fn settle_match(&mut self, value: Value) -> Value {
        let ValueKind::Match(matched) = &value.kind else { return value };
        let mixed = matched.arms.iter().filter_map(|a| a.value.as_ref()).any(|v| v.owned && !matches!(v.kind, ValueKind::Text(_)));
        // What a case took out of the subject would be freed with the case.
        let taken = matched.arms.iter().any(|a| {
            let root = a.value.as_ref().filter(|v| !v.owned && !self.c.program.is_copy(&v.ty)).and_then(Self::root);
            root.is_some_and(|id| self.locals[id].kind == LocalKind::Owned && binds(&a.pattern, id))
        });
        if mixed || taken { self.own(value) } else { value }
    }

    fn pattern(&mut self, tree: &ast::Pattern, ty: &Ty, own: bool) -> Pattern {
        let shown = self.a(ty);
        match &tree.kind {
            PatternKind::Any => Pattern::Any,
            PatternKind::Bind(name) if self.c.at_cursor(name) => {
                self.fit_patterns(ty);
                Pattern::Any
            }
            PatternKind::Bind(name) => {
                // A variant's name without its enum would silently match everything.
                if let Some((_, path)) = self.variant_path(ty, name) {
                    let wrong = format!("`{name}` is a new name here and matches everything; the variant is written `{path}`");
                    self.error(Diagnostic::with_edit("pattern", tree.span, wrong, tree.span, path));
                    return Pattern::Any;
                }
                let kind = if own || self.c.program.is_copy(ty) { LocalKind::Owned } else { LocalKind::Borrowed };
                Pattern::Bind(self.add_local(name, tree.span, ty.clone(), kind, None))
            }
            PatternKind::Int { value, negative } => {
                let value = if *negative { -(*value as i128) } else { *value as i128 };
                match ty {
                    Ty::Int(int) if value >= int.lowest() && value <= int.highest() => {}
                    Ty::Error => {}
                    _ => self.pattern_mismatch(tree.span, "a whole number", &shown),
                }
                Pattern::Int(value)
            }
            PatternKind::Bool(value) => {
                if !matches!(ty, Ty::Bool | Ty::Error) {
                    self.pattern_mismatch(tree.span, "a bool", &shown);
                }
                Pattern::Bool(*value)
            }
            PatternKind::Text(text) => {
                if !matches!(ty, Ty::Str | Ty::Error) {
                    self.pattern_mismatch(tree.span, "a text", &shown);
                }
                Pattern::Text(text.clone())
            }
            PatternKind::Variant { path, args } => self.variant_pattern(tree, path, args, ty, own),
        }
    }

    fn pattern_mismatch(&mut self, span: Span, found: &str, wanted: &str) {
        let wrong = format!("this is {found}, but the value is {wanted}");
        self.error(Diagnostic::new("type-mismatch", span, wrong, "write a pattern that fits the value, or `_`"));
    }

    /// Finds a variant by its name alone: its position, and how it is written in full.
    pub fn variant_path(&self, ty: &Ty, name: &str) -> Option<(usize, String)> {
        let Ty::Named(id, _) = ty else { return None };
        let def = self.c.program.type_def(*id);
        let Shape::Enum(variants) = &def.shape else { return None };
        let plain = |s: &str| s.replace('_', "").to_lowercase();
        let i = variants.iter().position(|v| plain(&v.name) == plain(name))?;
        let short = matches!(variants[i].name.as_str(), "some" | "none" | "ok" | "err") && def.module == 0;
        let module = self.c.modules[self.module].uses.iter().filter(|(_, m)| m.0 == def.module && def.module != self.module).min_by_key(|(_, m)| m.1.start).map(|(n, _)| format!("{n}."));
        Some((i, if short { variants[i].name.clone() } else { format!("{}{}.{}", module.unwrap_or_default(), def.name, variants[i].name) }))
    }

    fn variant_pattern(&mut self, tree: &ast::Pattern, path: &[ast::Name], args: &[ast::Pattern], ty: &Ty, own: bool) -> Pattern {
        let name = path.last().expect("a path has a name");
        let path_span = path[0].span.to(name.span);
        if args.is_empty()
            && !matches!(ty, Ty::Error)
            && self.variant_path(ty, &name.text).is_none()
            && let Some(index) = self.named_constant(path)
        {
            self.c.note(name.span, Meaning::Constant(index));
            self.note_module_of(path);
            return self.constant_pattern(index, path_span, ty);
        }
        let known = match ty {
            Ty::Named(id, type_args) => match &self.c.program.type_def(*id).shape {
                Shape::Enum(variants) => Some((variants.iter().map(|v| v.name.clone()).collect::<Vec<_>>(), type_args.clone(), *id)),
                _ => None,
            },
            _ => None,
        };
        let any = |checker: &mut Self| {
            for arg in args {
                checker.pattern(arg, &Ty::Error, own);
            }
            Pattern::Any
        };
        let Some((variants, type_args, id)) = known else {
            if !ty.has_error() {
                if args.is_empty() && name.text.chars().all(|c| !c.is_lowercase()) {
                    self.unknown_constant(name);
                    return any(self);
                }
                let shown = self.a(ty);
                self.pattern_mismatch(path_span, &format!("the variant `{}`", self.c.sources.text(path_span)), &shown);
            }
            return any(self);
        };
        if self.c.at_cursor(&name.text) {
            self.c.fit_variants(id, "");
            return any(self);
        }
        let written = self.c.sources.text(path_span).to_string();
        let Some((i, full)) = self.variant_path(ty, &name.text) else {
            let shown = self.show(ty);
            let wrong = format!("`{shown}` has no variant `{}`", name.text);
            let error = match suggestions::closest(&name.text, variants.iter().map(String::as_str)) {
                Some(found) => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, found),
                None => Diagnostic::new("unknown-name", name.span, wrong, format!("use one of its variants: {}", variants.join(", "))),
            };
            self.error(error);
            return any(self);
        };
        self.c.note(name.span, Meaning::Variant(id, i));
        if let [.., owner, _] = path {
            self.c.note(owner.span, Meaning::Type(id));
            self.note_module_of(&path[..path.len() - 1]);
        }
        if written != full {
            let wrong = format!("the variant is written `{full}`");
            self.error(Diagnostic::with_edit("pattern", path_span, wrong, path_span, full.clone()));
        }
        let Shape::Enum(variants) = &self.c.program.type_def(id).shape else { unreachable!() };
        let fields: Vec<Ty> = variants[i].fields.iter().map(|t| t.substitute(&type_args)).collect();
        // `ok` of a result without a value.
        if fields == [Ty::Unit] && args.is_empty() {
            return Pattern::Variant(i, vec![Pattern::Any]);
        }
        if fields.len() != args.len() {
            let wrong = format!("`{full}` holds {} value{}, but the pattern has {}", fields.len(), if fields.len() == 1 { "" } else { "s" }, args.len());
            let text = if fields.is_empty() { full.clone() } else { format!("{full}({})", vec!["_"; fields.len()].join(", ")) };
            self.error(Diagnostic::with_edit("pattern", tree.span, wrong, tree.span, text));
            return any(self);
        }
        Pattern::Variant(i, args.iter().zip(&fields).map(|(a, t)| self.pattern(a, t, own)).collect())
    }

    /// The constant that a pattern names, as in `LIMIT` or `module.LIMIT`.
    fn named_constant(&self, path: &[ast::Name]) -> Option<usize> {
        let definition = match path {
            [name] => self.c.lookup(self.module, &name.text)?,
            [module, name] => {
                let (target, _) = self.c.modules[self.module].uses.get(&module.text)?;
                self.c.modules[*target].names.get(&name.text).filter(|d| d.1 || self.c.modules[*target].library && self.c.modules[self.module].library)?.0
            }
            _ => return None,
        };
        if let Definition::Constant(index) = definition { Some(index) } else { None }
    }

    fn unknown_constant(&mut self, name: &ast::Name) {
        let wrong = format!("there is no constant `{}` here", name.text);
        let names = self.c.modules[self.module].names.iter().filter(|(_, d)| matches!(d.0, Definition::Constant(_)));
        let error = match suggestions::closest(&name.text, names.map(|(n, _)| n.as_str())) {
            Some(found) => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, found),
            None => Diagnostic::new("unknown-name", name.span, wrong, format!("declare it at the top of the file: `const {} = ...`", name.text)),
        };
        self.error(error);
    }

    fn constant_pattern(&mut self, index: usize, span: Span, ty: &Ty) -> Pattern {
        let value = self.c.constant(index);
        if value.ty.has_error() {
            return Pattern::Any;
        }
        if value.ty != *ty {
            let (found, wanted) = (self.a(&value.ty), self.a(ty));
            self.pattern_mismatch(span, &format!("the constant `{}`, {found}", self.c.sources.text(span)), &wanted);
            return Pattern::Any;
        }
        known(&value).unwrap_or_else(|| {
            let wrong = format!("the value of `{}` can't be a pattern", self.c.sources.text(span));
            self.error(Diagnostic::new("pattern", span, wrong, "compare with `==` and `if` instead"));
            Pattern::Any
        })
    }

    fn check_coverage(&mut self, tree: &ast::Match, ty: &Ty, arms: &[MatchArm]) {
        let types = std::slice::from_ref(ty);
        let mut rows: Vec<Vec<&Pattern>> = Vec::new();
        for (arm, written) in arms.iter().zip(&tree.arms) {
            if self.uncovered(types, &rows, Some(&[&arm.pattern])).is_none() {
                let wrong = "this case is never reached, the ones above cover everything it matches";
                self.error(Diagnostic::new("unreachable", written.pattern.span, wrong, "delete this case"));
            }
            rows.push(vec![&arm.pattern]);
        }
        if let Some(missing) = self.uncovered(types, &rows, None) {
            let wrong = format!("the case `{}` is missing", missing[0]);
            let fix = format!("add the line `{} => ...` before the `}}` at {}", missing[0], self.c.sources.start_of(tree.end));
            self.error(Diagnostic::new("missing-case", tree.head, wrong, fix));
        }
    }

    /// Finds values that no row matches, or that only `probe` matches, and describes them as patterns.
    fn uncovered(&self, types: &[Ty], rows: &[Vec<&Pattern>], probe: Option<&[&Pattern]>) -> Option<Vec<String>> {
        let Some((first, rest)) = types.split_first() else {
            return if rows.is_empty() { Some(Vec::new()) } else { None };
        };
        let open = |p: &Pattern| matches!(p, Pattern::Any | Pattern::Bind(_));
        let constructors: Vec<(Pattern, Vec<Ty>, String)> = match first {
            Ty::Bool => [true, false].iter().map(|b| (Pattern::Bool(*b), Vec::new(), b.to_string())).collect(),
            Ty::Named(id, args) => match &self.c.program.type_def(*id).shape {
                Shape::Enum(variants) => variants
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let name = self.variant_path(first, &v.name).map_or(v.name.clone(), |p| p.1);
                        (Pattern::Variant(i, Vec::new()), v.fields.iter().map(|t| t.substitute(args)).collect(), name)
                    })
                    .collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        let same = |a: &Pattern, b: &Pattern| match (a, b) {
            (Pattern::Variant(a, _), Pattern::Variant(b, _)) => a == b,
            (Pattern::Bool(a), Pattern::Bool(b)) => a == b,
            (Pattern::Int(a), Pattern::Int(b)) => a == b,
            (Pattern::Text(a), Pattern::Text(b)) => a == b,
            _ => false,
        };
        let specialise = |row: &[&'_ Pattern], constructor: &Pattern, count: usize| -> Option<Vec<Pattern>> {
            let head: Vec<Pattern> = match row[0] {
                p if open(p) => vec![Pattern::Any; count],
                p if same(p, constructor) => match p {
                    Pattern::Variant(_, parts) => parts.clone(),
                    _ => Vec::new(),
                },
                _ => return None,
            };
            Some(head.into_iter().chain(row[1..].iter().map(|p| (*p).clone())).collect())
        };
        let try_constructor = |constructor: &Pattern, fields: &[Ty]| -> Option<Vec<String>> {
            let probe_row = match probe {
                Some(p) => Some(specialise(p, constructor, fields.len())?),
                None => None,
            };
            let special: Vec<Vec<Pattern>> = rows.iter().filter_map(|r| specialise(r, constructor, fields.len())).collect();
            let special: Vec<Vec<&Pattern>> = special.iter().map(|r| r.iter().collect()).collect();
            let inner: Vec<Ty> = fields.iter().chain(rest).cloned().collect();
            let probe_refs: Option<Vec<&Pattern>> = probe_row.as_ref().map(|r| r.iter().collect());
            self.uncovered(&inner, &special, probe_refs.as_deref())
        };
        if !constructors.is_empty() {
            for (constructor, fields, name) in &constructors {
                if let Some(found) = try_constructor(constructor, fields) {
                    let (own, others) = found.split_at(fields.len());
                    let shown = if own.is_empty() || fields == &[Ty::Unit] { name.clone() } else { format!("{name}({})", own.join(", ")) };
                    return Some(std::iter::once(shown).chain(others.iter().cloned()).collect());
                }
            }
            return None;
        }
        // Numbers and texts: every literal that occurs, and everything else.
        let mut literals: Vec<Pattern> = rows.iter().map(|r| r[0].clone()).filter(|p| !open(p)).collect();
        if let Some(p) = probe
            && !open(p[0])
        {
            return try_constructor(p[0], &[]).map(|found| std::iter::once("_".to_string()).chain(found).collect());
        }
        let others: Vec<Vec<&Pattern>> = rows.iter().filter(|r| open(r[0])).map(|r| r[1..].to_vec()).collect();
        if let Some(found) = self.uncovered(rest, &others, probe.map(|p| &p[1..])) {
            return Some(std::iter::once("_".to_string()).chain(found).collect());
        }
        literals.dedup_by(|a, b| same(a, b));
        for literal in &literals {
            if let Some(found) = try_constructor(literal, &[]) {
                return Some(std::iter::once("_".to_string()).chain(found).collect());
            }
        }
        None
    }
}

/// Whether a pattern gives this variable its value.
fn binds(pattern: &Pattern, id: LocalId) -> bool {
    match pattern {
        Pattern::Bind(bound) => *bound == id,
        Pattern::Variant(_, parts) => parts.iter().any(|p| binds(p, id)),
        _ => false,
    }
}

/// What a constant is worth, as a pattern. Nothing for a `float`, and when the calculation would stop the program.
fn known(value: &Value) -> Option<Pattern> {
    let number = |v: &Value| if let Some(Pattern::Int(n)) = known(v) { Some(n) } else { None };
    let result = match &value.kind {
        ValueKind::Int(n) => Pattern::Int(*n),
        ValueKind::Bool(b) => Pattern::Bool(*b),
        ValueKind::Text(t) => Pattern::Text(t.clone()),
        ValueKind::Negate(of) => Pattern::Int(-number(of)?),
        ValueKind::Convert(of) => Pattern::Int(number(of)?),
        ValueKind::Not(of) => match known(of)? {
            Pattern::Bool(b) => Pattern::Bool(!b),
            _ => return None,
        },
        ValueKind::Binary(op, a, b) => {
            let (a, b) = (number(a)?, number(b)?);
            Pattern::Int(match op {
                BinaryOp::Add => a + b,
                BinaryOp::Subtract => a - b,
                BinaryOp::Multiply => a.checked_mul(b)?,
                BinaryOp::Divide => a.checked_div(b)?,
                BinaryOp::Remainder => a.checked_rem(b)?,
                BinaryOp::BitAnd => a & b,
                BinaryOp::BitOr => a | b,
                BinaryOp::BitXor => a ^ b,
                _ => return None,
            })
        }
        _ => return None,
    };
    match (&result, &value.ty) {
        (Pattern::Int(n), Ty::Int(int)) if *n < int.lowest() || *n > int.highest() => None,
        _ => Some(result),
    }
}
