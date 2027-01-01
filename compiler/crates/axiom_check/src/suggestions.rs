//! Finds what an unknown name was probably meant to be.

/// Names from other languages and what they are called in Axiom.
const FOREIGN: &[(&str, &str)] = &[
    ("println", "print"), ("printf", "print"), ("echo", "print"), ("puts", "print"), ("eprintln", "eprint"),
    ("Some", "some"), ("None", "none"), ("Ok", "ok"), ("Err", "err"), ("null", "none"), ("nil", "none"), ("True", "true"), ("False", "false"), ("this", "self"),
    ("string", "str"), ("String", "str"), ("Int", "int"), ("i64", "int"), ("isize", "int"), ("usize", "int"), ("integer", "int"), ("long", "int"), ("number", "float"),
    ("Float", "float"), ("f64", "float"), ("double", "float"), ("Bool", "bool"), ("boolean", "bool"), ("char", "str"), ("byte", "u8"),
    ("Vec", "List"), ("list", "List"), ("Hashable", "Hash"), ("Eq", "Hash"), ("Array", "List"), ("vector", "List"), ("Optional", "Option"), ("void", "Unit"), ("Arena", "Pool"),
    ("length", "len"), ("size", "len"), ("count", "len"), ("append", "push"), ("push_back", "push"), ("add", "push"), ("extend", "push"),
    ("upper", "to_upper"), ("lower", "to_lower"), ("to_uppercase", "to_upper"), ("to_lowercase", "to_lower"), ("toUpperCase", "to_upper"), ("toLowerCase", "to_lower"),
    ("strip", "trim"), ("startswith", "starts_with"), ("startsWith", "starts_with"), ("endswith", "ends_with"), ("endsWith", "ends_with"), ("includes", "contains"), ("has", "contains"),
    ("index_of", "find"), ("indexOf", "find"), ("splitlines", "lines"), ("as_bytes", "bytes"), ("as_ptr", "ptr"), ("unwrap", "expect"), ("sorted", "sort"), ("toFixed", "fixed"),
    ("HashMap", "Map"), ("Dict", "Map"), ("dict", "Map"), ("Dictionary", "Map"), ("BTreeMap", "Map"), ("map", "Map"),
    ("insert", "set"), ("put", "set"), ("update", "set"), ("contains_key", "contains"), ("containsKey", "contains"), ("has_key", "contains"), ("erase", "remove"),
    ("powi", "pow"), ("powf", "pow"), ("log", "ln"), ("copy", "clone"), ("parse", "parse_int"), ("delete", "remove"), ("insert", "add"),
];

/// Number of single-character changes between two names.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &y) in b.iter().enumerate() {
            let change = diagonal + (x != y) as usize;
            diagonal = row[j + 1];
            row[j + 1] = change.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

pub fn closest<'a>(name: &str, known: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let known: Vec<&str> = known.into_iter().collect();
    for (foreign, own) in FOREIGN {
        if *foreign == name
            && let Some(found) = known.iter().find(|k| *k == own)
        {
            return Some(found);
        }
    }
    let plain = |text: &str| text.replace('_', "").to_lowercase();
    if let Some(found) = known.iter().find(|k| plain(k) == plain(name)) {
        return Some(found);
    }
    let allowed = (name.chars().count() / 3).clamp(1, 3);
    known.into_iter().map(|k| (distance(name, k), k)).filter(|(d, k)| *d <= allowed && *d < k.len()).min_by_key(|(d, _)| *d).map(|(_, k)| k)
}
