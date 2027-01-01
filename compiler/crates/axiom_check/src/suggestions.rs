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
    ("spawn", "start"), ("run", "start"), ("launch", "start"), ("join", "wait"), ("result", "wait"), ("parallel_map", "map"), ("par_map", "map"),
    ("Mutex", "Shared"), ("RwLock", "Shared"), ("Arc", "Shared"), ("Atomic", "Shared"), ("Lock", "Shared"), ("Queue", "Channel"), ("Sender", "Channel"), ("Receiver", "Channel"),
    ("recv", "receive"), ("try_recv", "receive"), ("put", "send"), ("push", "send"), ("load", "get"), ("read", "get"),
    ("label", "text"), ("heading", "title"), ("header", "title"), ("textbox", "input"), ("text_input", "input"), ("text_field", "input"), ("toggle", "switch"),
    ("tabs", "choice"), ("radio", "choice"), ("select", "choice"), ("dropdown", "choice"), ("spacer", "space"), ("separator", "divider"), ("progress_bar", "progress"),
    ("vstack", "column"), ("vbox", "column"), ("hstack", "row"), ("hbox", "row"), ("panel", "card"), ("scroll_view", "scroll"),
    ("flex", "grow"), ("fill", "grow"), ("expand", "grow"), ("font_size", "size"), ("bg", "background"), ("spacing", "gap"), ("center", "align"), ("corner_radius", "radius"),
    ("border_radius", "radius"), ("on_submit", "enter"), ("on_enter", "enter"), ("screenshot", "save_picture"), ("spawn", "start"), ("quit", "close"),
    ("loads", "parse"), ("decode", "parse"), ("from_str", "parse"), ("deserialize", "parse"), ("as_str", "text"), ("as_string", "text"), ("string", "text"), ("str", "text"),
    ("as_int", "int"), ("as_i64", "int"), ("integer", "int"), ("as_float", "float"), ("as_f64", "float"), ("as_bool", "bool"), ("as_list", "list"), ("as_array", "list"), ("array", "list"),
    ("items", "list"), ("String", "Text"), ("Str", "Text"), ("Map", "Object"), ("Dict", "Object"), ("Boolean", "Bool"), ("Integer", "Int"),
    ("fetch", "get"), ("listen", "serve"), ("run", "serve"), ("server", "serve"), ("start", "serve"), ("create_server", "serve"), ("status_code", "status"), ("code", "status"), ("content", "body"), ("data", "body"),
    ("timeout", "with_timeout"), ("set_header", "with_header"), ("add_header", "with_header"), ("headers", "with_header"), ("set_query", "with_query"), ("params", "with_query"),
    ("set_body", "with_body"), ("shutdown", "stop"), ("close", "stop"), ("shutdown", "close"), ("stop", "close"),
    ("socket", "connect"), ("TcpStream", "connect"), ("dial", "connect"), ("open", "connect"), ("create_connection", "connect"), ("bind", "listen"), ("TcpListener", "listen"), ("serve", "listen"), ("server", "listen"),
    ("UdpSocket", "udp"), ("connect_tls", "connect_secure"), ("incoming", "accept"), ("send", "write"), ("send_all", "write"), ("sendall", "write"), ("recv", "read"), ("receive", "read"),
    ("send_to", "send"), ("sendto", "send"), ("recv_from", "receive"), ("recvfrom", "receive"), ("resolve", "find"),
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
