# The standard library

Everything the alpha has. The source is in `std/`, and that of the larger parts in `packages/`. `T` stands for any type.

## Without `use`

| | |
|---|---|
| Output | `print(str)`, `eprint(str)` (error output), both with a line break; `panic(str)` stops the program as a bug |
| Interfaces | `Show` (can stand in `"{x}"`; needs `fn show(self) -> str`), `Order` (numbers and texts), `Hash` (keys of a map: whole numbers, `bool`, texts and everything made only of them) |
| `Option[T]` | `some(x)`, `none`; `.unwrap_or(x)`, `.expect(message)`, `.ok_or(error)` |
| `Result[T, E]` | `ok(x)`, `err(e)`; `.unwrap_or(x)`, `.expect(message)` (the message of the bug also says the error), `.map_err(function)`, `.ok()` (to an `Option`) |
| Numbers | `int(x)`, `float(x)`, `u8(x)` and so on convert |
| `int` | `.abs()`, `.min(n)`, `.max(n)`, `.pow(n)` |
| `float` | `.abs()`, `.min(x)`, `.max(x)`, `.pow(x)`, `.sqrt()`, `.floor()`, `.ceil()`, `.round()`, `.exp()`, `.ln()`, `.sin()`, `.cos()`, `.tan()`, `.atan2(x)`, `.is_nan()`, `.fixed(digits)` (to a text) |
| `str` | `.len()` (bytes), `.contains(s)`, `.starts_with(s)`, `.ends_with(s)`, `.find(s) -> Option[int]`, `.trim()`, `.to_upper()`, `.to_lower()`, `.replace(old, new)`, `.repeat(n)`, `.split(s)`, `.lines()`, `.chars()`, `.bytes()`, `.parse_int()`, `.parse_float()` (errors: `ParseError`), `.to_c()`, `.to_c16()` |
| `List[T]` | `List[T]()` or `[a, b]`; `xs[i]`, `xs[a..b]`, `.len()`, `.get(i) -> Option[T]`, `.contains(x)`, `.push(x)`, `.pop() -> Option[T]`, `.insert(i, x)`, `.remove(i) -> T`, `.clear()`, `.swap(i, j)`, `.reverse()`, `.sort()`, `.sort_by(key)`, `.join(separator)`, `.ptr()` |
| `Map[K, V]` | `Map[K, V]()`; `m[key]` (the key must be there), `.get(key) -> Option[V]`, `.set(key, value)` (adds or replaces), `.contains(key)`, `.remove(key) -> Option[V]`, `.keys() -> List[K]`, `.len()`, `.clear()`; `for entry in m` gives `entry.key` and `entry.value` in the order in which the keys were added |
| `Pool[T]` | `Pool[T]()`; `.add(x) -> Id[T]`, `pool[id]`, `.contains(id)`, `.remove(id) -> T`, `.ids()`, `.len()` |
| `Ptr[T]` | `.offset(items)`, `.address()`; with `unsafe`: `.read()`, `.write(x)` for plain data |
| Every type | `.clone()`, `==`, `!=` |

`key` in `sort_by` is a function that gives a number or text for each item: `users.sort_by(fn(u: User) -> int { return u.age })`; with `-u.age` the largest comes first. Equal items keep their order, and floats that are no number (`NaN`) come last.

## With `use`

| | |
|---|---|
| `use std.env` | `env.args() -> List[str]` (without the program's name), `env.exit(code)` |
| `use std.fs` | `fs.read_text(path) -> Result[str, fs.Error]`, `fs.write_text(path, text)`, `fs.append_text(path, text)`, both `-> Result[Unit, fs.Error]`, `fs.exists(path) -> bool`; for files that aren't text `fs.read_bytes(path) -> Result[List[u8], fs.Error]`, `fs.write_bytes(path, bytes)` |
| `use std.unicode` | `unicode.decode(bytes: List[u8]) -> Option[str]`, `unicode.decode16(units: List[u16]) -> str`, `unicode.codes(text) -> List[u32]` (the number of every character), `unicode.repair(bytes) -> str` (like `decode`, but what isn't a character becomes `U+FFFD`), `unicode.is_letter(code: u32) -> bool` and `unicode.is_number(code: u32) -> bool` in every script |
| `use std.thread` | `thread.start(own fn() -> T {...}) -> Thread[T]` with `.wait() -> T`; `thread.map(items, fn(x: T) -> R {...}) -> List[R]` on all processor cores; `thread.sleep(milliseconds)` |
| | `thread.Channel[T]()`: `.send(x)`, `.receive() -> Option[T]` (waits; `none` when closed and empty), `.close()`, `for x in channel` |
| | `thread.Shared(value)`: `.change(fn(mut x: T) -> R {...}) -> R`, `.get() -> T` (a copy) |
| `use std.ui` | windows with buttons, inputs and lists, see [User interfaces](UI.md) |
| `use std.http` | `http.get(address).send() -> Result[http.Response, net.Error]` and the other requests; `http.serve(host, port, answer)` is a web server; see [The network](NET.md) |
| `use std.json` | `json.parse(text) -> Result[json.Value, json.Error]`; `value.get(name)?.text()?`; `"{value}"` writes it; see [The network](NET.md#json) |
| `use std.net` | `net.connect(host, port)`, `net.connect_secure(host, port)`, `net.listen(host, port)`, `net.udp(host, port)`, see [The network](NET.md#plain-connections) |
| `use std.io` | `io.read_line() -> Option[str]` (`none` at the end of the input) |
