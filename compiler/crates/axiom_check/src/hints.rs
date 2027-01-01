//! Advice for things that don't exist in the standard library, where a similar name alone wouldn't help.

/// The type or module, what was tried with it, and what to do instead. `{}` is the value in front of the point.
const HINTS: &[(&str, &str, &str)] = &[
    ("Connection", "write_line", "write the line break yourself, such as `{}.write_text(\"...\\n\")`"),
    ("Connection", "send_text", "use `{}.write_text(...)`"),
    ("Listener", "for", "wait for each one in a `while true` loop with `match {}.accept()? { some(guest) => ...` and `none => break }`"),
    ("Request", "header()", "add it with `.with_header(name, value)`"),
    ("Request", "query()", "add it with `.with_query(name, value)`"),
    ("Request", "field()", "add it with `.with_field(name, value)`"),
    ("Request", "text", "the answer of a server comes from `{}.send()?`, and `{}.body_text()` is what belongs to the request itself"),
    ("Request", "json", "the answer of a server comes from `{}.send()?`, and `json.parse({}.body_text())` reads what belongs to the request itself"),
    ("Request", "status", "send the request first: `{}.send()?`"),
    ("Response", "json", "use `json.parse({}.text())` from `std.json`"),
    ("Response", "ok", "compare the status: `{}.status == 200`"),
    ("Value", "for", "go over `{}.list()?`"),
    ("Value", "[]", "take a field out with `{}.get(\"name\")?`, and items with `{}.list()?`"),
    ("Value", "set", "collect the fields in a `Map[str, json.Value]` and make the value from it at the end: `json.Value.Object(fields)`"),
    ("Value", "push", "collect the items in a `List[json.Value]` and make the value from it at the end: `json.Value.List(items)`"),
    ("Value", "len", "count the items with `{}.list()?.len()`"),
    ("std.http", "delete()", "add what you want to send with `.with_json(value)` or `.with_text(text)`, and headers with `.with_header(name, value)`"),
    ("std.http", "get()", "add what belongs to the address with `.with_query(name, value)`, and headers with `.with_header(name, value)`"),
    ("std.http", "patch()", "add what you want to send with `.with_json(value)` or `.with_text(text)`, and headers with `.with_header(name, value)`"),
    ("std.http", "post()", "add what you want to send with `.with_json(value)` or `.with_text(text)`, and headers with `.with_header(name, value)`"),
    ("std.http", "put()", "add what you want to send with `.with_json(value)` or `.with_text(text)`, and headers with `.with_header(name, value)`"),
    ("std.http", "Error", "requests fail with a `net.Error` from `std.net`"),
    ("std.http", "request", "start with `http.get(address)`, `http.post(address)`, `http.put(address)`, `http.patch(address)` or `http.delete(address)`"),
    ("std.http", "response", "make an answer with `http.text(200, text)`, `http.html(200, page)`, `http.json(200, value)` or `http.bytes(200, type, bytes)`"),
    ("std.http", "Client", "no client is needed: `http.get(address).send()?`"),
    ("std.http", "Session", "no session is needed: `http.get(address).send()?`"),
    ("std.json", "stringify", "a value that stands in a text is JSON: `\"{value}\"`"),
    ("std.json", "dumps", "a value that stands in a text is JSON: `\"{value}\"`"),
    ("std.json", "encode", "a value that stands in a text is JSON: `\"{value}\"`"),
    ("std.json", "serialize", "a value that stands in a text is JSON: `\"{value}\"`"),
    ("std.json", "to_string", "a value that stands in a text is JSON: `\"{value}\"`"),
];

/// `what` is a name, a name with `()` for a call with other arguments, `for` or `[]`.
pub fn advice(owner: &str, what: &str, value: &str) -> Option<String> {
    HINTS.iter().find(|(o, w, _)| *o == owner && *w == what).map(|(_, _, advice)| advice.replace("{}", value))
}
