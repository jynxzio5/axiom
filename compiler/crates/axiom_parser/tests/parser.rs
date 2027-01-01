use axiom_ast::*;
use axiom_diagnostics::{SourceMap, render_text};
use axiom_parser::parse;

fn tree(text: &str) -> File {
    let mut sources = SourceMap::new();
    let file = sources.add("test.ax", text);
    let (tree, errors) = parse(&sources, file, false);
    assert!(errors.is_empty(), "{}", render_text(&sources, &errors));
    tree
}

fn errors(text: &str) -> Vec<String> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.ax", text);
    parse(&sources, file, false).1.iter().map(|e| format!("{} {}", sources.start_of(e.span), e.wrong)).collect()
}

/// An expression with every pair of parentheses written out.
fn show(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Int(v) => v.to_string(),
        ExprKind::Name(n) => n.clone(),
        ExprKind::Member(of, name) => format!("{}.{}", show(of), name.text),
        ExprKind::Index(of, args) => format!("{}[{}]", show(of), args.iter().map(show).collect::<Vec<_>>().join(", ")),
        ExprKind::Call(of, args) => format!("{}({})", show(of), args.iter().map(|a| show(&a.value)).collect::<Vec<_>>().join(", ")),
        ExprKind::Try(of) => format!("{}?", show(of)),
        ExprKind::Unsafe(of) => format!("unsafe {}", show(of)),
        ExprKind::Range(a, b) => format!("{}..{}", show(a), show(b)),
        ExprKind::Unary(op, of) => format!("({} {})", if *op == UnaryOp::Not { "not" } else { "-" }, show(of)),
        ExprKind::Binary(op, a, b) => format!("({} {} {})", show(a), op.sign(), show(b)),
        other => format!("{other:?}"),
    }
}

fn expr(text: &str) -> String {
    let tree = tree(&format!("fn f() {{\n    return {text}\n}}"));
    let ItemKind::Function(f) = &tree.items[0].kind else { panic!() };
    let StmtKind::Return(Some(value)) = &f.body.as_ref().unwrap().statements[0].kind else { panic!() };
    show(value)
}

#[test]
fn operators_bind_in_the_usual_order() {
    assert_eq!(expr("a + b * c - d"), "((a + (b * c)) - d)");
    assert_eq!(expr("not a == b and c or d"), "(((not (a == b)) and c) or d)");
    assert_eq!(expr("-a.b[1](2)? + 1"), "((- a.b[1](2)?) + 1)");
    assert_eq!(expr("(a & b) == c"), "((a & b) == c)");
    assert_eq!(expr("a | b | c"), "((a | b) | c)");
    assert_eq!(expr("unsafe f(1) + 2"), "(unsafe f(1) + 2)");
    assert_eq!(expr("xs[1..n + 1]"), "xs[1..(n + 1)]");
}

#[test]
fn the_examples_of_the_spec_parse() {
    let spec = include_str!("../../../../docs/spec/SPEC.md").replace("\r\n", "\n");
    let examples: Vec<&str> = spec.split("```axiom\n").skip(1).map(|rest| rest.split("```").next().unwrap()).collect();
    assert_eq!(examples.len(), 11);
    for example in examples {
        assert!(!tree(example).items.is_empty());
    }
}

#[test]
fn one_run_reports_every_broken_statement() {
    let text = "fn main() {\n    let x: int = 1\n    let = 5\n    x = x + 1\n    foo(1 2)\n    let y = 2\n}\n\nfunc g() {\n}\n\nfn h( {\n}\n";
    assert_eq!(
        errors(text),
        [
            "2:10 the type of `x` is not written, it comes from the value",
            "3:9 expected the name of the variable, found `=`",
            "4:5 `x` is repeated; changing a value has one form",
            "5:11 expected `,` or `)`, found `2`",
            "9:1 Axiom has no `func`; it is written `fn`",
            "12:7 expected the name of a parameter, found `{`",
        ]
    );
}

#[test]
fn habits_from_other_languages_get_the_exact_fix() {
    assert_eq!(errors("struct P {\n    x: int,\n    y: int\n}"), ["2:11 a field ends with the line, without `,`"]);
    assert_eq!(errors("fn f() {\n    if a {\n    }\n    else {\n    }\n}"), ["4:5 `else` stands on the same line as the `}` before it"]);
    assert_eq!(errors("fn f(x: List<int>) {\n}"), ["1:13 type arguments are written in `[ ]`"]);
    assert_eq!(errors("fn f() {\n    let ok = a < b < c\n}"), ["2:20 comparisons can't be chained"]);
    assert_eq!(errors("fn f() {\n    let b = a & 1 == 0\n}"), ["2:13 `&` and `==` are mixed without parentheses"]);
    assert_eq!(errors("fn f() {\n    let s = \"{x:.2}\"\n}"), ["2:16 `:` can't stand here; `{ }` holds one value and no format"]);
}

/// The fix of the only message, as text changes applied to the program.
fn repaired(text: &str) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.ax", text);
    let (_, errors) = parse(&sources, file, false);
    assert_eq!(errors.len(), 1, "in {text:?}: {errors:#?}");
    let mut edits = errors[0].edits.clone();
    edits.sort_by_key(|e| std::cmp::Reverse(e.span.start));
    let mut text = text.to_string();
    for edit in edits {
        text.replace_range(edit.span.start as usize..edit.span.end as usize, &edit.text);
    }
    text
}

#[test]
fn the_edits_of_a_fix_give_the_right_program() {
    let in_main = |line: &str| format!("fn main() {{\n    {line}\n}}\n");
    for (foreign, own) in [
        ("i++", "i += 1"),
        ("i--", "i -= 1"),
        ("let x: int = 5", "let x = 5"),
        ("var xs: List[int] = []", "var xs = List[int]()"),
        ("let mut x = 5", "var x = 5"),
        ("const X = 5", "let X = 5"),
        ("let u = new User(name: a)", "let u = User(name: a)"),
        ("let u = User { name: a, age: 3 }", "let u = User(name: a, age: 3)"),
        ("let t = f\"{x}\"", "let t = \"{x}\""),
        ("let t = `a ${x}`", "let t = \"a {x}\""),
        ("print('a')", "print(\"a\")"),
        ("let f = x as float", "let f = float(x)"),
        ("panic!(\"no\")", "panic(\"no\")"),
        ("let a = b;", "let a = b"),
        ("if a && b {\n    }", "if a and b {\n    }"),
        ("x = x * 2", "x *= 2"),
        ("match a {\n        1 -> f()\n    }", "match a {\n        1 => f()\n    }"),
        ("# note", "// note"),
        ("let f = fn(x: int) -> int => x + 1", "let f = fn(x: int) -> int { return x + 1 }"),
        ("let f = fn(x: int) -> int => { return x }", "let f = fn(x: int) -> int { return x }"),
        ("let f = fn(x: int): int { return x }", "let f = fn(x: int) -> int { return x }"),
        ("let f = fn(xs: T) -> U from xs { return xs }", "let f = fn(xs: T) -> U { return xs }"),
        ("fn inner(x: int) -> int {\n        return x\n    }", "let inner = fn(x: int) -> int {\n        return x\n    }"),
        ("let a = \"b\" in c and d", "let a = c.contains(\"b\") and d"),
        ("let a = d not in e.f", "let a = not e.f.contains(d)"),
    ] {
        assert_eq!(repaired(&in_main(foreign)), in_main(own));
    }
    assert_eq!(repaired("fn f() -> void {\n}\n"), "fn f() {\n}\n");
    assert_eq!(repaired("struct A {\n    x: int = 5\n}\n"), "struct A {\n    x: int\n}\n");
}

#[test]
fn forms_that_have_no_short_fix_are_explained_once() {
    for line in ["try {\n        f()\n    }", "let x = a ? 1 : 2", "for (i, x) in xs {\n    }", "for i, x in xs {\n    }", "while let some(x) = f() {\n    }", "if let some(x) = f() {\n    }", "let y = xs.map(|x| x)", "let y = xs.map(x => x)", "let y = xs.map((a, b) => a)", "let y = lambda a: a", "let y = {\"a\": 1}", "let y = [\"a\": 1]", "for k, v in m {\n    }"] {
        let found = errors(&format!("fn main() {{\n    {line}\n}}"));
        assert_eq!(found.len(), 1, "in {line:?}: {found:?}");
    }
}
