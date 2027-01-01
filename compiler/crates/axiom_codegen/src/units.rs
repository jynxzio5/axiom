//! Splits a large program into units, so that LLVM can work on them at the same time.
//!
//! A small program is a single unit, which LLVM can optimise best. In a larger one, every function belongs to one unit,
//! together with the functions that only it calls. Small functions are copied into every unit that calls them, because
//! they are worth being built into their callers; the linker keeps one copy of those that weren't.
//!
//! The split depends on the program only and not on the computer, so the same program always gives the same result.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

/// A program up to this many lines of LLVM IR stays in one piece.
const WHOLE: usize = 3000;
/// About how many lines a unit of a larger program gets.
const UNIT: usize = 1200;
/// Functions up to this many lines are copied ...
const SMALL: usize = 40;
/// ... and up to this many if their code depends on a type, such as the methods of `Map`.
const SMALL_GENERIC: usize = 60;

/// A function in LLVM IR.
pub struct Definition {
    pub symbol: String,
    pub result: String,
    pub params: String,
    pub body: String,
    /// Written for the types of this program.
    pub generic: bool,
}

/// Everything else in LLVM IR, each with its symbol.
#[derive(Default)]
pub struct Parts {
    pub functions: Vec<Definition>,
    pub globals: Vec<(String, String)>,
    pub declarations: Vec<(String, String)>,
}

/// What a symbol stands for, as positions in `Parts`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Item {
    Function(usize),
    Global(usize),
    Declaration(usize),
}

/// The symbols in a piece of LLVM IR: `@name` or `@"any name"`.
fn symbols(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices('@').filter_map(move |(at, _)| {
        let rest = &text[at + 1..];
        let end = match rest.strip_prefix('"') {
            Some(quoted) => quoted.find('"')? + 2,
            None => rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.').unwrap_or(rest.len()),
        };
        Some(&text[at..at + 1 + end])
    })
}

impl Definition {
    fn lines(&self) -> usize {
        self.body.bytes().filter(|&b| b == b'\n').count()
    }

    fn write(&self, ir: &mut String, kind: &str, comdat: bool) {
        let comdat = if comdat { " comdat" } else { "" };
        write!(ir, "\ndefine {kind}{} {}({}) #0{comdat} {{\n{}}}\n", self.result, self.symbol, self.params, self.body).expect("writing to a text never fails");
    }

    /// The same function in another unit.
    fn declaration(&self) -> String {
        let params: Vec<&str> = self.params.split(", ").filter(|p| !p.is_empty()).map(|p| p.rsplit_once(" %").map_or(p, |(ty, _)| ty)).collect();
        format!("declare hidden {} {}({}) #0", self.result, self.symbol, params.join(", "))
    }
}

/// Finds the group of a function. Groups are joined by pointing one to another.
fn group_of(groups: &mut [usize], mut function: usize) -> usize {
    while groups[function] != function {
        groups[function] = groups[groups[function]];
        function = groups[function];
    }
    function
}

struct Splitter<'a> {
    parts: &'a Parts,
    /// What each function needs.
    needs: Vec<BTreeSet<Item>>,
    /// What each global needs.
    global_needs: Vec<BTreeSet<Item>>,
    lines: Vec<usize>,
    copied: Vec<bool>,
}

/// Writes the units. `main` is the last function, the only one that others may call; `end` belongs into each.
pub fn split(parts: &Parts, end: &str) -> Vec<String> {
    let mut items: HashMap<&str, Item> = HashMap::new();
    items.extend(parts.functions.iter().enumerate().map(|(i, f)| (f.symbol.as_str(), Item::Function(i))));
    items.extend(parts.globals.iter().enumerate().map(|(i, (symbol, _))| (symbol.as_str(), Item::Global(i))));
    items.extend(parts.declarations.iter().enumerate().map(|(i, (symbol, _))| (symbol.as_str(), Item::Declaration(i))));
    let needs = |text: &str| symbols(text).filter_map(|symbol| items.get(symbol).copied()).collect::<BTreeSet<Item>>();
    let lines: Vec<usize> = parts.functions.iter().map(Definition::lines).collect();
    let whole = lines.iter().sum::<usize>() <= WHOLE;
    let last = parts.functions.len() - 1;
    let splitter = Splitter {
        parts,
        needs: parts.functions.iter().map(|f| needs(&f.body)).collect(),
        // The text itself starts with its own symbol.
        global_needs: parts.globals.iter().map(|(symbol, text)| needs(&text[symbol.len()..])).collect(),
        copied: parts.functions.iter().enumerate().map(|(i, f)| !whole && i != last && lines[i] <= if f.generic { SMALL_GENERIC } else { SMALL }).collect(),
        lines,
    };
    let owners = if whole { vec![0; parts.functions.len()] } else { splitter.owners() };
    splitter.write(&owners, end)
}

impl Splitter<'_> {
    /// The functions that a function calls or passes on, also through tables.
    fn called(&self, function: usize) -> Vec<usize> {
        let mut found = Vec::new();
        for item in &self.needs[function] {
            match item {
                Item::Function(f) => found.push(*f),
                Item::Global(g) => found.extend(self.global_needs[*g].iter().filter_map(|item| if let Item::Function(f) = item { Some(*f) } else { None })),
                Item::Declaration(_) => {}
            }
        }
        found
    }

    /// The unit of every function that isn't copied.
    fn owners(&self) -> Vec<usize> {
        let count = self.lines.len();
        let mut callers = vec![Vec::new(); count];
        for function in 0..count {
            for called in self.called(function) {
                if called != function {
                    callers[called].push(function);
                }
            }
        }
        // A function with a single caller is worth being built into it.
        let mut groups: Vec<usize> = (0..count).collect();
        let mut sizes = self.lines.clone();
        for (function, callers) in callers.iter().enumerate() {
            if let [caller] = callers[..]
                && !self.copied[function]
                && !self.copied[caller]
            {
                let (a, b) = (group_of(&mut groups, caller), group_of(&mut groups, function));
                if a != b && sizes[a] + sizes[b] <= UNIT {
                    groups[b] = a;
                    sizes[a] += sizes[b];
                }
            }
        }
        // In the order in which the program reaches them, so that functions stay close to their callers.
        let mut order = Vec::new();
        let mut seen = vec![false; count];
        let mut left = vec![count - 1];
        while let Some(function) = left.pop() {
            if !std::mem::replace(&mut seen[function], true) {
                order.push(function);
                left.extend(self.called(function).into_iter().rev());
            }
        }
        let total: usize = (0..count).filter(|&f| !self.copied[f]).map(|f| self.lines[f]).sum();
        let size = total / total.div_ceil(UNIT).max(1);
        let mut units = vec![usize::MAX; count];
        let (mut unit, mut filled) = (0, 0);
        for function in order {
            let group = group_of(&mut groups, function);
            if self.copied[function] || units[group] != usize::MAX {
                continue;
            }
            if filled > 0 && filled + sizes[group] / 2 > size {
                (unit, filled) = (unit + 1, 0);
            }
            units[group] = unit;
            filled += sizes[group];
        }
        (0..count).map(|f| units[group_of(&mut groups, f)]).collect()
    }

    fn write(&self, owners: &[usize], end: &str) -> Vec<String> {
        let units = (0..owners.len()).filter(|&f| !self.copied[f]).map(|f| owners[f] + 1).max().unwrap_or(1);
        // Everything that each unit contains or names.
        let contents: Vec<BTreeSet<Item>> = (0..units)
            .map(|unit| {
                let mut items: BTreeSet<Item> = BTreeSet::new();
                let mut left: Vec<Item> = (0..owners.len()).filter(|&f| !self.copied[f] && owners[f] == unit).map(Item::Function).collect();
                while let Some(item) = left.pop() {
                    if !items.insert(item) {
                        continue;
                    }
                    match item {
                        Item::Function(f) if self.copied[f] || owners[f] == unit => left.extend(&self.needs[f]),
                        Item::Global(g) => left.extend(&self.global_needs[g]),
                        _ => {}
                    }
                }
                items
            })
            .collect();
        let mut users = vec![0; owners.len()];
        for items in &contents {
            for item in items {
                if let Item::Function(f) = item {
                    users[*f] += 1;
                }
            }
        }
        let last = owners.len() - 1;
        contents.iter().enumerate().map(|(unit, items)| self.write_unit(unit, items, owners, &users, last, end)).collect()
    }

    fn write_unit(&self, unit: usize, items: &BTreeSet<Item>, owners: &[usize], users: &[usize], main: usize, end: &str) -> String {
        let mut ir = String::from("target triple = \"x86_64-pc-windows-msvc\"\n\n");
        let mut functions = String::new();
        for item in items {
            match *item {
                Item::Global(g) => ir += &self.parts.globals[g].1,
                Item::Declaration(d) => ir += &self.parts.declarations[d].1,
                Item::Function(f) => {
                    let function = &self.parts.functions[f];
                    if f == main {
                        function.write(&mut functions, "", false);
                    } else if self.copied[f] && users[f] > 1 {
                        writeln!(ir, "${} = comdat any", &function.symbol[1..]).expect("writing to a text never fails");
                        function.write(&mut functions, "linkonce_odr hidden ", true);
                    } else if self.copied[f] || owners[f] == unit {
                        function.write(&mut functions, if users[f] > 1 { "hidden " } else { "internal " }, false);
                    } else {
                        ir += &function.declaration();
                        ir.push('\n');
                    }
                    continue;
                }
            }
            ir.push('\n');
        }
        ir + &functions + end
    }
}
