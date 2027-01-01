# The standard library

Everything the alpha has. The source is in `std/`. `T` stands for any type.

## Without `use`

| | |
|---|---|
| Output | `print(str)`, `eprint(str)` (error output), both with a line break; `panic(str)` stops the program as a bug |
| Interfaces | `Show` (can stand in `"{x}"`; needs `fn show(self) -> str`), `Order` (numbers and texts) |
| `Option[T]` | `some(x)`, `none`; `.unwrap_or(x)`, `.expect(message)`, `.ok_or(error)` |
| `Result[T, E]` | `ok(x)`, `err(e)`; `.unwrap_or(x)`, `.expect(message)`, `.map_err(function)`, `.ok()` (to an `Option`) |
| Numbers | `int(x)`, `float(x)`, `u8(x)` and so on convert |
| `int` | `.abs()`, `.min(n)`, `.max(n)`, `.pow(n)` |
| `float` | `.abs()`, `.min(x)`, `.max(x)`, `.pow(x)`, `.sqrt()`, `.floor()`, `.ceil()`, `.round()`, `.exp()`, `.ln()`, `.sin()`, `.cos()`, `.tan()`, `.atan2(x)`, `.is_nan()`, `.fixed(digits)` (to a text) |
| `str` | `.len()` (bytes), `.contains(s)`, `.starts_with(s)`, `.ends_with(s)`, `.find(s) -> Option[int]`, `.trim()`, `.to_upper()`, `.to_lower()`, `.replace(old, new)`, `.repeat(n)`, `.split(s)`, `.lines()`, `.chars()`, `.bytes()`, `.parse_int()`, `.parse_float()` (errors: `ParseError`), `.to_c()`, `.to_c16()` |
| `List[T]` | `List[T]()` or `[a, b]`; `xs[i]`, `xs[a..b]`, `.len()`, `.get(i) -> Option[T]`, `.contains(x)`, `.push(x)`, `.pop() -> Option[T]`, `.insert(i, x)`, `.remove(i) -> T`, `.clear()`, `.swap(i, j)`, `.reverse()`, `.sort()`, `.sort_by(key)`, `.join(separator)`, `.ptr()` |
| `Pool[T]` | `Pool[T]()`; `.add(x) -> Id[T]`, `pool[id]`, `.contains(id)`, `.remove(id) -> T`, `.ids()`, `.len()` |
| `Ptr[T]` | `.offset(items)`, `.address()`; with `unsafe`: `.read()`, `.write(x)` for plain data |
| Every type | `.clone()`, `==`, `!=` |

## With `use`

| | |
|---|---|
| `use std.env` | `env.args() -> List[str]` (without the program's name), `env.exit(code)` |
| `use std.fs` | `fs.read_text(path) -> Result[str, fs.Error]`, `fs.write_text(path, text)`, `fs.append_text(path, text)`, both `-> Result[Unit, fs.Error]`, `fs.exists(path) -> bool` |
| `use std.io` | `io.read_line() -> Option[str]` (`none` at the end of the input) |
