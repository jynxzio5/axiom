//! Follows every function from top to bottom and finds values that are used after they were given away,
//! and borrows that are used after their source changed.

use crate::program::*;
use crate::types::Ty;
use axiom_ast::Mode;
use axiom_diagnostics::{Diagnostic, SourceMap, Span};
use std::collections::BTreeMap;

pub fn check(program: &Program, sources: &SourceMap, errors: &mut Vec<Diagnostic>) {
    let functions = program.functions.iter().filter_map(|f| Some((f.body.as_ref()?, f.params.len(), &[][..], f.from)));
    let closures = program.closures.iter().map(|c| (&c.body, c.params.len(), &c.captures[..], None));
    for (body, params, captures, from) in functions.chain(closures).filter(|(body, ..)| body.sound) {
        let borrows = (0..body.locals.len()).map(|i| if i < params || captures.contains(&i) { vec![Place::whole(i)] } else { Vec::new() }).collect();
        let mut flow = Flow {
            program,
            sources,
            body,
            errors,
            from,
            borrows,
            first_values: BTreeMap::new(),
            state: State { alive: true, ..State::default() },
            into_closures: Vec::new(),
            changes: Vec::new(),
            loops: Vec::new(),
        };
        flow.statements(&body.block);
    }
}

/// A variable, or the field of it that its fields lead to, such as `self.items`.
#[derive(Clone, PartialEq, Debug)]
struct Place {
    id: LocalId,
    fields: Vec<usize>,
    /// Whether it is exactly this field. Otherwise it is something inside it, such as an item of a list.
    exact: bool,
}

impl Place {
    fn whole(id: LocalId) -> Place {
        Place { id, fields: Vec::new(), exact: true }
    }

    fn field(mut self, field: usize) -> Place {
        if self.exact {
            self.fields.push(field);
        }
        self
    }

    fn inside(self) -> Place {
        Place { exact: false, ..self }
    }

    /// Whether changing one changes the other. Two different fields of a value have nothing to do with each other.
    fn meets(&self, other: &Place) -> bool {
        self.id == other.id && self.fields.iter().zip(&other.fields).all(|(a, b)| a == b)
    }
}

#[derive(Clone)]
struct Change {
    place: Place,
    span: Span,
    /// Given away instead of changed.
    moved: bool,
}

/// What a borrowed value looks into.
#[derive(Clone, PartialEq, Debug)]
enum Root {
    Local(Place),
    /// A value without a name, freed at the end of its statement.
    Nameless,
    /// A closure that looks at variables: it ends with the function that created it.
    Closure,
}

#[derive(Clone, Default, PartialEq)]
struct State {
    /// Whether the current point can be reached.
    alive: bool,
    /// Variables that were given away, and where.
    moved: BTreeMap<LocalId, Span>,
    /// Borrows whose source changed: the source, and where.
    broken: BTreeMap<LocalId, (LocalId, Span)>,
}

impl State {
    fn merge(self, other: State) -> State {
        if !self.alive {
            return other;
        }
        if !other.alive {
            return self;
        }
        let mut merged = self;
        for (id, span) in other.moved {
            merged.moved.entry(id).or_insert(span);
        }
        for (id, change) in other.broken {
            merged.broken.entry(id).or_insert(change);
        }
        merged
    }
}

#[derive(Default)]
struct Exits {
    breaks: State,
    continues: State,
}

struct Flow<'p> {
    program: &'p Program,
    sources: &'p SourceMap,
    body: &'p Body,
    errors: &'p mut Vec<Diagnostic>,
    from: Option<LocalId>,
    /// The variables each borrowed variable looks into. Loops add entries of their own at the end.
    borrows: Vec<Vec<Place>>,
    /// The value each variable was declared with.
    first_values: BTreeMap<LocalId, Span>,
    state: State,
    /// Moves into a closure, by the place where the closure uses the variable first.
    into_closures: Vec<Span>,
    /// Every change and move so far, in order.
    changes: Vec<Change>,
    loops: Vec<Exits>,
}

impl Flow<'_> {
    fn copy(&self, ty: &Ty) -> bool {
        self.program.is_copy(ty)
    }

    fn name(&self, id: LocalId) -> &str {
        &self.body.locals[id].name
    }

    fn statements(&mut self, statements: &[Statement]) {
        for statement in statements {
            self.statement(statement);
        }
    }

    fn statement(&mut self, statement: &Statement) {
        match statement {
            Statement::Let(id, value) => {
                let roots = self.value(value);
                self.declare(*id);
                self.first_values.insert(*id, value.span);
                if self.body.locals[*id].kind == LocalKind::Borrowed {
                    self.named(&roots, value.span);
                    self.borrows[*id] = looks_into(*id, &roots);
                }
            }
            Statement::Assign { target, op, value } => {
                self.value(value);
                if let (ValueKind::Local(id), None) = (&target.kind, op) {
                    self.change(Place::whole(*id), target.span);
                    self.state.moved.remove(id);
                } else {
                    self.value(target);
                    if let Some(place) = place(target) {
                        self.change(place, target.span);
                    }
                }
            }
            Statement::Return(value, _) => {
                if let Some(value) = value {
                    let roots = self.value(value);
                    self.returned(value, &roots);
                }
                self.state.alive = false;
            }
            Statement::If { condition, then, otherwise } => {
                self.value(condition);
                let before = self.state.clone();
                self.statements(then);
                let after = std::mem::replace(&mut self.state, before);
                self.statements(otherwise);
                self.state = std::mem::take(&mut self.state).merge(after);
            }
            Statement::While { condition, body } => {
                let forever = matches!(condition.kind, ValueKind::Bool(true));
                self.repeat(None, forever, |flow| {
                    flow.value(condition);
                    let after_condition = flow.state.clone();
                    flow.statements(body);
                    after_condition
                });
            }
            Statement::ForRange { local, start, end, body } => {
                self.sequence(&[start, end]);
                self.repeat(None, false, |flow| {
                    let before = flow.state.clone();
                    flow.declare(*local);
                    flow.statements(body);
                    before
                });
            }
            Statement::ForList { local, items, own, body } => {
                let roots = self.value(items);
                let sources = if *own { Vec::new() } else { looks_into(*local, &inside(roots)) };
                // The loop itself keeps looking into the list until it ends.
                let watcher = self.borrows.len();
                self.borrows.push(sources.clone());
                self.repeat(Some((watcher, items.span)), false, |flow| {
                    let before = flow.state.clone();
                    flow.declare(*local);
                    flow.borrows[*local] = if flow.copy(&flow.body.locals[*local].ty) { Vec::new() } else { sources.clone() };
                    flow.statements(body);
                    before
                });
                // Nothing may be left of it: a loop around this one goes on until a round finds nothing new.
                self.borrows.truncate(watcher);
                self.state.broken.remove(&watcher);
            }
            Statement::Break(_) => {
                let state = std::mem::take(&mut self.state);
                if let Some(exits) = self.loops.last_mut() {
                    exits.breaks = std::mem::take(&mut exits.breaks).merge(state);
                }
            }
            Statement::Continue(_) => {
                let state = std::mem::take(&mut self.state);
                if let Some(exits) = self.loops.last_mut() {
                    exits.continues = std::mem::take(&mut exits.continues).merge(state);
                }
            }
            Statement::Value(value) => {
                self.value(value);
                if value.ty == Ty::Never {
                    self.state.alive = false;
                }
            }
        }
    }

    /// Goes through a loop until nothing new is found. `round` returns the state in which the loop may end.
    fn repeat(&mut self, watcher: Option<(usize, Span)>, forever: bool, round: impl Fn(&mut Self) -> State) {
        let mut entry = self.state.clone();
        loop {
            self.state = entry.clone();
            self.loops.push(Exits::default());
            let end = round(self);
            let exits = self.loops.pop().expect("pushed above");
            let back = std::mem::take(&mut self.state).merge(exits.continues);
            if let Some((watcher, items)) = watcher
                && back.alive
                && let Some((source, span)) = back.broken.get(&watcher)
            {
                let list = self.sources.text(items).to_string();
                let wrong = format!("`{}` changes here while the loop still goes over it", self.name(*source));
                let fix = format!("collect the changes in a second list and make them after the loop, or count with `for i in 0..{list}.len()`");
                self.errors.push(Diagnostic::new("borrow", *span, wrong, fix));
            }
            let next = entry.clone().merge(back);
            let done = next == entry || !next.alive;
            if done {
                self.state = if forever { exits.breaks } else { end.merge(exits.breaks) };
                return;
            }
            entry = next;
        }
    }

    fn declare(&mut self, id: LocalId) {
        self.state.moved.remove(&id);
        self.state.broken.remove(&id);
    }

    /// Notes that a variable changed or was given away: borrows from it can't be used any more.
    fn change(&mut self, place: Place, span: Span) {
        for borrower in 0..self.borrows.len() {
            if borrower != place.id && self.borrows[borrower].iter().any(|b| b.meets(&place)) {
                self.state.broken.insert(borrower, (place.id, span));
            }
        }
        self.changes.push(Change { place, span, moved: false });
    }

    fn use_local(&mut self, id: LocalId, span: Span) {
        if !self.state.alive {
            return;
        }
        if let Some(&moved) = self.state.moved.get(&id) {
            let name = self.name(id);
            let wrong = if moved == span {
                format!("`{name}` is given away in the first round of the loop and is missing in the next one")
            } else {
                format!("`{name}` was given away at {}", self.sources.start_of(moved))
            };
            let error = if self.into_closures.contains(&moved) {
                let fix = format!("write `let {name}2 = {name}.clone()` before the closure there, and use `{name}2` inside it");
                Diagnostic::new("moved-value", span, wrong.replace("given away", "given to a closure"), fix)
            } else {
                Diagnostic::new("moved-value", span, wrong, "give away a copy there").edit(moved.after(), ".clone()")
            };
            self.errors.push(error);
            self.state.moved.remove(&id);
        } else if let Some(&(source, change)) = self.state.broken.get(&id) {
            let (name, source_name) = (self.name(id), self.name(source));
            let wrong = format!("`{name}` looks into `{source_name}`, which changes at {}", self.sources.start_of(change));
            let error = match self.first_values.get(&id) {
                Some(value) => Diagnostic::new("borrow", span, wrong, "keep a copy from the start").edit(value.after(), ".clone()"),
                None => Diagnostic::new("borrow", span, wrong, format!("use `{name}` before that change, or change `{source_name}` later")),
            };
            self.errors.push(error);
            self.state.broken.remove(&id);
        }
    }

    /// Reports a variable that would look into a value without a name.
    fn named(&mut self, roots: &[Root], span: Span) {
        if roots.contains(&Root::Nameless) {
            let wrong = "this looks into a value that has no name and is freed at the end of the line";
            let error = Diagnostic::new("borrow", span, wrong, "give that value a variable of its own first, or keep a copy").edit(span.after(), ".clone()");
            self.errors.push(error);
        }
    }

    fn returned(&mut self, value: &Value, roots: &[Root]) {
        let Some(from) = self.from else { return };
        for root in roots {
            let name = self.name(from).to_string();
            let (wrong, fix) = match root {
                Root::Local(place) if place.id == from => continue,
                Root::Local(place) if self.body.locals[place.id].kind != LocalKind::Owned => (
                    format!("this borrows from `{}`, but the signature says `from {name}`", self.name(place.id)),
                    format!("return a part of `{name}`, or remove `from {name}` from the signature and return a `.clone()`"),
                ),
                Root::Closure => (
                    "this closure looks at variables of the function, so it ends with it".to_string(),
                    format!("remove `from {name}` from the signature, copy what the closure uses with `.clone()` and start it with `own fn`"),
                ),
                _ => (
                    "this looks into a value that is freed when the function returns".to_string(),
                    format!("return a part of `{name}`, or remove `from {name}` from the signature and return the value itself"),
                ),
            };
            self.errors.push(Diagnostic::new("borrow", value.span, wrong, fix));
            return;
        }
    }

    /// Checks values that are needed at the same time and returns what each one looks into.
    fn sequence(&mut self, values: &[&Value]) -> Vec<Vec<Root>> {
        self.sequence_with(&values.iter().map(|&v| (v, Mode::Read)).collect::<Vec<_>>())
    }

    /// The same for arguments. What a `mut` argument looks into is needed until the end, even if it holds a number.
    /// But a variable or field itself stays where it is, so the arguments after it may still change it.
    fn sequence_with(&mut self, values: &[(&Value, Mode)]) -> Vec<Vec<Root>> {
        let mut found = Vec::new();
        for (value, _) in values {
            let roots = self.value(value);
            found.push((roots, self.changes.len()));
        }
        for ((roots, after), (value, mode)) in found.iter().zip(values) {
            let held = if *mode == Mode::Mut { place(value) } else { None };
            let needed = |change: &Change| match &held {
                Some(place) if place.exact => change.moved && place.meets(&change.place),
                Some(place) => place.meets(&change.place),
                None => looks_at(roots, &change.place),
            };
            let conflict = self.changes[*after..].iter().find(|c| needed(c)).map(|c| (c.place.id, c.span));
            if let Some((id, span)) = conflict {
                let text = self.sources.text(value.span).to_string();
                let wrong = format!("`{}` changes or is given away here, but `{text}` before it is still needed", self.name(id));
                self.errors.push(Diagnostic::new("borrow", span, wrong, "do this in a statement of its own, before or after"));
            }
        }
        found.into_iter().map(|(roots, _)| roots).collect()
    }

    /// What a part of `of` looks into.
    fn part(&self, of: &Value, roots: Vec<Root>, ty: &Ty) -> Vec<Root> {
        if self.copy(ty) || matches!(of.kind, ValueKind::Text(_)) {
            Vec::new()
        } else if of.owned {
            vec![Root::Nameless]
        } else {
            roots
        }
    }

    /// Goes through an expression and returns what its result looks into; nothing for new values and copies.
    fn value(&mut self, value: &Value) -> Vec<Root> {
        match &value.kind {
            ValueKind::Local(id) => {
                self.use_local(*id, value.span);
                if self.copy(&value.ty) {
                    return Vec::new();
                }
                match self.body.locals[*id].kind {
                    LocalKind::Borrowed => self.borrows[*id].iter().cloned().map(Root::Local).collect(),
                    _ => vec![Root::Local(Place::whole(*id))],
                }
            }
            ValueKind::Move(id) => {
                self.use_local(*id, value.span);
                if !self.copy(&value.ty) && self.state.alive {
                    self.state.moved.insert(*id, value.span);
                    self.change(Place::whole(*id), value.span);
                    self.changes.last_mut().expect("just added").moved = true;
                }
                Vec::new()
            }
            ValueKind::Field(of, field) => {
                let roots = self.value(of);
                let roots = roots.into_iter().map(|r| if let Root::Local(place) = r { Root::Local(place.field(*field)) } else { r }).collect();
                self.part(of, roots, &value.ty)
            }
            ValueKind::Index(of, at) => {
                let roots = self.sequence(&[of, at]).swap_remove(0);
                self.part(of, inside(roots), &value.ty)
            }
            ValueKind::Slice(of, start, end) => {
                let roots = self.sequence(&[of, start, end]).swap_remove(0);
                self.part(of, inside(roots), &value.ty)
            }
            ValueKind::Join(parts) | ValueKind::List(parts) => {
                self.sequence(&parts.iter().collect::<Vec<_>>());
                Vec::new()
            }
            ValueKind::Struct(fields) => {
                self.sequence(&fields.iter().map(|(_, v)| v).collect::<Vec<_>>());
                Vec::new()
            }
            ValueKind::Variant(_, parts) => {
                let roots = self.sequence(&parts.iter().collect::<Vec<_>>());
                if value.owned { Vec::new() } else { inside(union(roots)) }
            }
            ValueKind::Call(callee, args) => self.call(value, callee, args),
            ValueKind::Clone(of) | ValueKind::Not(of) | ValueKind::Negate(of) | ValueKind::Convert(of) => {
                self.value(of);
                Vec::new()
            }
            ValueKind::Binary(_, a, b) => {
                self.sequence(&[a, b]);
                Vec::new()
            }
            ValueKind::Try(of) => {
                let roots = self.value(of);
                if value.owned || self.copy(&value.ty) { Vec::new() } else { inside(roots) }
            }
            ValueKind::Match(matched) => self.match_value(value, matched),
            ValueKind::Closure(_, captures) => {
                let mut roots = self.sequence(&captures.iter().collect::<Vec<_>>());
                if value.owned {
                    self.into_closures.extend(captures.iter().map(|c| c.span));
                    return Vec::new();
                }
                // Numbers count too: the closure would go on with the old one.
                roots.extend(captures.iter().filter_map(place).filter(|p| self.copy(&self.body.locals[p.id].ty)).map(|p| vec![Root::Local(p)]));
                roots.push(vec![Root::Closure]);
                union(roots)
            }
            _ => Vec::new(),
        }
    }

    fn call(&mut self, value: &Value, callee: &Callee, args: &[Argument]) -> Vec<Root> {
        // A function that is called through a value is needed until the call ends, like the arguments.
        let function = if let Callee::Value(function) = callee { Some(&**function) } else { None };
        let arguments = args.iter().map(|a| (&a.value, a.mode));
        let mut roots = self.sequence_with(&function.into_iter().map(|f| (f, Mode::Read)).chain(arguments).collect::<Vec<_>>());
        let function = function.map(|f| (f, roots.remove(0)));
        for (i, arg) in args.iter().enumerate().filter(|(_, a)| a.mode == Mode::Mut) {
            let Some(changed) = place(&arg.value) else { continue };
            if let Some((function, roots)) = &function
                && looks_at(roots, &changed)
            {
                let text = self.sources.text(function.span).to_string();
                let wrong = format!("the call changes `{}`, which `{text}` itself looks into", self.name(changed.id));
                self.errors.push(Diagnostic::new("borrow", function.span, wrong, "call a copy").edit(function.span.after(), ".clone()"));
            }
            for (j, other) in args.iter().enumerate() {
                let both_change = other.mode == Mode::Mut && j < i && place(&other.value).is_some_and(|p| p.meets(&changed));
                let read_too = other.mode != Mode::Mut && looks_at(&roots[j], &changed);
                if both_change || read_too {
                    let text = self.sources.text(other.value.span).to_string();
                    let wrong = format!("the call changes `{}`, so it can't use `{text}` at the same time", self.name(changed.id));
                    self.errors.push(Diagnostic::new("borrow", other.value.span, wrong, "pass a copy").edit(other.value.span.after(), ".clone()"));
                }
            }
            self.change(changed, arg.value.span);
        }
        let Callee::Function(id, _) = callee else { return Vec::new() };
        match self.program.function(*id).from {
            Some(i) if !self.copy(&value.ty) => match args[i].mode {
                Mode::Mut => place(&args[i].value).map(|p| Root::Local(p.inside())).into_iter().collect(),
                _ => self.part(&args[i].value, inside(roots[i].clone()), &value.ty),
            },
            _ => Vec::new(),
        }
    }

    fn match_value(&mut self, value: &Value, matched: &MatchValue) -> Vec<Root> {
        let subject = inside(self.value(&matched.subject));
        let before = self.state.clone();
        let mut after = State::default();
        let mut found = Vec::new();
        for arm in &matched.arms {
            self.state = before.clone();
            let mut names = Vec::new();
            bound(&arm.pattern, &mut names);
            for &id in &names {
                self.declare(id);
                // Numbers are copied out, everything else looks into the subject.
                let copied = matched.own || self.copy(&self.body.locals[id].ty);
                self.borrows[id] = if copied { Vec::new() } else { looks_into(id, &subject) };
            }
            self.statements(&arm.body);
            if let Some(result) = &arm.value {
                let roots = self.value(result);
                // Parts that belong to the case are freed with it.
                let freed = roots.iter().any(|r| *r == Root::Nameless || matches!(r, Root::Local(place) if names.contains(&place.id)));
                if freed && !value.owned && !self.copy(&value.ty) {
                    self.named(&[Root::Nameless], result.span);
                }
                found.extend(roots.into_iter().filter(|r| *r != Root::Nameless));
            }
            after = after.merge(std::mem::take(&mut self.state));
        }
        self.state = after;
        if value.owned || self.copy(&value.ty) {
            return Vec::new();
        }
        if subject.contains(&Root::Nameless) {
            found.push(Root::Nameless);
        }
        found.dedup();
        found
    }
}

/// The variables that `id` looks into when it gets a value with these roots. A closure that ends with the
/// function counts as its own source, so that it can't be returned.
fn looks_into(id: LocalId, roots: &[Root]) -> Vec<Place> {
    roots.iter().filter_map(|r| match r {
        Root::Local(source) => Some(source.clone()),
        Root::Closure => Some(Place::whole(id)),
        Root::Nameless => None,
    }).collect()
}

fn looks_at(roots: &[Root], place: &Place) -> bool {
    roots.iter().any(|r| matches!(r, Root::Local(p) if p.meets(place)))
}

/// The roots of something inside a value with these roots.
fn inside(roots: Vec<Root>) -> Vec<Root> {
    roots.into_iter().map(|r| if let Root::Local(place) = r { Root::Local(place.inside()) } else { r }).collect()
}

fn union(roots: Vec<Vec<Root>>) -> Vec<Root> {
    let mut all = Vec::new();
    for root in roots.into_iter().flatten() {
        if !all.contains(&root) {
            all.push(root);
        }
    }
    all
}

/// The variable or field that a value is a part of.
fn place(value: &Value) -> Option<Place> {
    match &value.kind {
        ValueKind::Local(id) => Some(Place::whole(*id)),
        ValueKind::Field(of, field) => place(of).map(|p| p.field(*field)),
        ValueKind::Index(of, _) => place(of).map(Place::inside),
        _ => None,
    }
}

fn bound(pattern: &Pattern, names: &mut Vec<LocalId>) {
    match pattern {
        Pattern::Bind(id) => names.push(*id),
        Pattern::Variant(_, parts) => parts.iter().for_each(|p| bound(p, names)),
        _ => {}
    }
}
