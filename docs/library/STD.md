# The standard library

Everything the alpha has. The source is in `std/`, and that of the larger parts in `packages/`. `T` stands for any type.

## Without `use`

| | |
|---|---|
| Output | `print(str)`, `eprint(str)` (error output), both with a line break; `panic(str)` stops the program as a bug |
| Tests | `test "name" { ... }` outside of functions, `assert(condition)` in it; `axiom test <file.ax>` runs them |
| Interfaces | `Show` (can stand in `"{x}"`; needs `fn show(self) -> str`), `Order` (numbers and texts), `Hash` (keys of a map: whole numbers, `bool`, texts and everything made only of them) |
| `Option[T]` | `some(x)`, `none`; `.unwrap_or(x)`, `.expect(message)`, `.ok_or(error)` |
| `Result[T, E]` | `ok(x)`, `err(e)`; `.unwrap_or(x)`, `.expect(message)` (the message of the bug also says the error), `.map_err(function)`, `.ok()` (to an `Option`) |
| Numbers | `int(x)`, `float(x)`, `u8(x)` and so on convert |
| `int` | `.abs()`, `.min(n)`, `.max(n)`, `.pow(n)` |
| All whole numbers | `.wrapping_add(n)`, `.wrapping_sub(n)`, `.wrapping_mul(n)` go on at the other end when the result doesn't fit, instead of stopping the program |
| `float` | `.abs()`, `.min(x)`, `.max(x)`, `.pow(x)`, `.sqrt()`, `.floor()`, `.ceil()`, `.round()`, `.exp()`, `.ln()`, `.sin()`, `.cos()`, `.tan()`, `.atan2(x)`, `.is_nan()`, `.nearest_u8()` (from 0 to 255, never stops the program), `.fixed(digits)` (to a text) |
| `str` | `.len()` (bytes), `.contains(s)`, `.starts_with(s)`, `.ends_with(s)`, `.find(s) -> Option[int]`, `.trim()`, `.to_upper()`, `.to_lower()`, `.replace(old, new)`, `.repeat(n)`, `.split(s)`, `.lines()`, `.chars()`, `.bytes()`, `.parse_int()`, `.parse_float()` (errors: `ParseError`), `.to_c()`, `.to_c16()`, `.ptr()` (the address of its bytes, without a zero at the end) |
| `List[T]` | `List[T]()` or `[a, b]`; `xs[i]`, `xs[a..b]`, `.len()`, `.get(i) -> Option[T]`, `.contains(x)`, `.push(x)`, `.pop() -> Option[T]`, `.insert(i, x)`, `.remove(i) -> T`, `.clear()`, `.swap(i, j)`, `.reverse()`, `.sort()`, `.sort_by(key)`, `.join(separator)`, `.ptr()` |
| `Map[K, V]` | `Map[K, V]()`; `m[key]` (the key must be there), `.get(key) -> Option[V]`, `.set(key, value)` (adds or replaces), `.contains(key)`, `.remove(key) -> Option[V]`, `.keys() -> List[K]`, `.len()`, `.clear()`; `for entry in m` gives `entry.key` and `entry.value` in the order in which the keys were added |
| `Pool[T]` | `Pool[T]()`; `.add(x) -> Id[T]`, `pool[id]`, `.contains(id)`, `.remove(id) -> T`, `.ids()`, `.len()` |
| | `List[T].zeroed(count)` (numbers, `bool` and structs of them, all 0), `List[T].with_capacity(count)` (empty, with room for `count` items); `.copy_from(at, source, start, count)` replaces items with those of another list all at once (plain data) |
| `Array[T, n]` | `Array[T, n]()` (`n` zeros) or `Array[T, n]([a, b])`, for plain data; `a[i]`, `a[x..y]` (a `List[T]` that looks into it), `.len()`, `.ptr()`, `.copy_from(at, source, start, count)` |
| `Ptr[T]` | `.offset(items)`, `.address()`; with `unsafe`: `.read()`, `.write(x)`, `.read_volatile()`, `.write_volatile(x)`, `.copy_to(to, count)`, `.fill(byte, count)` for plain data, `.cast[U]() -> Ptr[U]`, `Ptr[T].from_address(address) -> Option[Ptr[T]]` |
| Sizes | `size_of[T]()` and, for an `extern struct`, `offset_of[T](field)` in bytes; both can stand in a `const` |
| Files | `embed("logo.png") -> List[u8]`: the content of a file, which becomes a part of the program when it is built. The path starts in the folder of the source file |
| The program itself | `about(name: "Notes", version: "1.2.0", company: "...", copyright: "...", icon: "notes.ico")` outside of functions: what Windows shows of the finished `.exe`, see [the language](../spec/SPEC.md#the-finished-program) |
| Statics | `static NAME = AtomicBool(false)` with `.get()`, `.set(x)`, `.swap(x)` (gives the old value); `static NAME = AtomicI64(0)` also with `.add(n)` (gives the new number) and `.replace(old, new) -> bool` (only when it is `old`) |
| Every type | `.clone()`, `==`, `!=` |

`key` in `sort_by` is a function that gives a number or text for each item: `users.sort_by(fn(u: User) -> int { return u.age })`; with `-u.age` the largest comes first. Equal items keep their order, and floats that are no number (`NaN`) come last.

## With `use`

| | |
|---|---|
| `use std.env` | `env.args() -> List[str]` (without the program's name), `env.exit(code)`, `env.variable(name) -> Option[str]` (such as `PATH`), `env.program() -> str` (the path of the program itself) |
| `use std.fs` | `fs.read_text(path) -> Result[str, fs.Error]`, `fs.write_text(path, text)`, `fs.append_text(path, text)`, both `-> Result[Unit, fs.Error]`, `fs.exists(path) -> bool`; for files that aren't text `fs.read_bytes(path) -> Result[List[u8], fs.Error]`, `fs.write_bytes(path, bytes)` |
| | `fs.list(folder) -> Result[List[str], fs.Error]` (the names in it, sorted), `fs.is_folder(path) -> bool`, `fs.full_path(path) -> str`; `fs.create_folder(path)` (with those above it), `fs.copy(from, to)`, `fs.move(from, to)` (both replace a file that is there), `fs.remove(path)` (a file or an empty folder), all `-> Result[Unit, fs.Error]` |
| `use std.bytes` | numbers in a `List[u8]`, lowest byte first: `bytes.read_u32(data, at)`, `bytes.write_u32(mut data, at, value)`, the same for `u16`, `u64`, `i16`, `i32`, `int`, `f32` and `float` |
| | texts that end with a 0: `bytes.read_c(data, at) -> str`, `bytes.write_c(mut data, at, text)` in UTF-8, `bytes.read_c16` and `bytes.write_c16` in UTF-16 |
| `use std.unicode` | `unicode.decode(bytes: List[u8]) -> Option[str]`, `unicode.decode16(units: List[u16]) -> str`, `unicode.codes(text) -> List[u32]` (the number of every character), `unicode.repair(bytes) -> str` (like `decode`, but what isn't a character becomes `U+FFFD`), `unicode.is_letter(code: u32) -> bool` and `unicode.is_number(code: u32) -> bool` in every script |
| `use std.thread` | `thread.start(own fn() -> T {...}) -> Thread[T]` with `.wait() -> T`; `thread.map(items, fn(x: T) -> R {...}) -> List[R]` on all processor cores; `thread.sleep(milliseconds)` |
| | `thread.Channel[T]()`: `.send(x)`, `.receive() -> Option[T]` (waits; `none` when closed and empty), `.close()`, `for x in channel` |
| | `channel.receive_within(milliseconds)` doesn't wait longer than this and gives `thread.Arrival.Message(x)`, `thread.Arrival.TimedOut` or `thread.Arrival.Closed` |
| | `thread.Shared(value)`: `.change(fn(mut x: T) -> R {...}) -> R`, `.get() -> T` (a copy) |
| `use std.time` | `time.now() -> int` (milliseconds since 1970, UTC), `time.text(moment) -> str` (`2027-01-01T18:41:00.123Z`), `time.steady() -> int` (milliseconds on a clock that nobody sets; the difference of two calls is how long something took) |
| `use std.random` | `random.below(limit) -> int` (from 0 to `limit` - 1), `random.bytes(count) -> List[u8]`; nobody can guess them, so they are also good for keys |
| `use std.ui` | windows with buttons, inputs and lists, see [User interfaces](UI.md) |
| `use std.canvas` | shapes, letters and pictures that a program paints itself, see [Painting](CANVAS.md) |
| `use std.http` | `http.get(address).send() -> Result[http.Response, net.Error]` and the other requests; `http.serve(host, port, answer)` is a web server; `http.get("wss://...").connect()` opens a WebSocket; see [The network](NET.md) |
| `use std.json` | `json.parse(text) -> Result[json.Value, json.Error]`; `value.get(name)?.text()?`; `json.object().with(name, value)` builds an object; `"{value}"` writes it; see [The network](NET.md#json) |
| `use std.net` | `net.connect(host, port)`, `net.connect_secure(host, port)`, `net.listen(host, port)`, `net.udp(host, port)`, see [The network](NET.md#plain-connections) |
| `use std.io` | `io.read_line() -> Option[str]` (`none` at the end of the input), `io.read_bytes() -> List[u8]` (everything that is left), `io.write(text)` (like `print`, without a line break) |
| `use std.process` | `process.command(program, args)` starts nothing yet; `.with_folder(path)`, `.with_input(text)`, `.with_variable(name, value)` and `.with_time_limit(milliseconds)` change it |
| | `.output() -> Result[process.Output, process.Error]` waits for the end and gives `.code`, `.text` and `.errors`; `.run() -> Result[int, process.Error]` lets the program print here and gives its exit code; `.start() -> Result[process.Running, process.Error]` doesn't wait: `.read_line() -> Option[str]`, `.wait() -> int`, `.stop()` |
