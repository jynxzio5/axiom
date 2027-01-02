# Axiom: language spec, alpha

A general-purpose language for AI agents to write. The goal is the fewest total tokens to working code, so every choice below aims to prevent a mistake or a retry. Files end in `.ax`. The compiler is Axiom's own: source → tokens → syntax tree → type check → LLVM → native program.

## Syntax

| Choice | Why |
|---|---|
| Braces for blocks, one statement per line, no semicolons | An edit with wrong indentation can't change what the program does. |
| A line that starts with `.` goes on with the one above | A long row of calls stays readable, and no statement could start like that. |
| `let` never changes, `var` can; a name can't be declared again while it is visible | The reader always knows which value a name means. |
| `return` is always written | A value never leaves a function by accident. |
| `if`, `while` and `for` are statements; only `match` can produce a value | There is one way to pick a value, and it must cover every case. |
| `and`, `or`, `not`; `x += 1` is the only form (`x = x + 1` is rejected) | One spelling each, and a long target is never typed twice. |
| `"{name}"` is the only way to build text; `+` is only for numbers | No mix of joining, formatting and converting to choose from. |
| Inside text, `{x}` needs a type with `Show`, and `{{` and `}}` are plain braces | Nothing prints as a meaningless address, and there is one escape rule. |
| `//` is the only comment form | Nothing to choose, and no unclosed comment can swallow code. |
| Structs are built with named fields, functions are called by position | Swapped fields can't slip through, and calls stay short. |

## Types

| Choice | Why |
|---|---|
| `int` and `float` (64-bit), `bool`, `str`, plus `i8 i16 i32 u8 u16 u32 u64 f32` | The common types are one short word; the others state their size. |
| Function signatures and fields state their types; `let` and `var` never do | Signatures work as documentation, and nothing is written twice. |
| An empty list or map names its type: `List[int]()`, `Map[str, int]()` | There are no elements to infer it from, and `[]` alone would be a guess. |
| Numbers convert only when written: `float(n)`, `u8(n)`; a literal like `0` takes the integer type needed there, otherwise `int` | No silent rounding or cut-off values, and no `u32(0)` clutter. |
| A result that doesn't fit stops the program. Where a number is meant to wrap around, as in a hash, that is written: `hash.wrapping_mul(31).wrapping_add(7)`, also `.wrapping_sub(n)` | Overflow stays a bug everywhere else, and no second set of types exists just for wrapping. |
| `struct` for data, `enum` for "one of these", methods inside the type's braces | Everything about a type is in one place. |
| No null: a value that may be missing is `Option[T]`, either `some(x)` or `none` | The compiler makes you handle the missing case. |
| `Array[T, n]` holds exactly `n` plain values right where it stands, in a variable or a struct: `Array[u8, 16]()` is 16 zeros, `Array[u8, 3]([1, 2, 3])` names them | No memory is asked for, and C's `T name[n]` has a counterpart. Everything else uses a `List`, which grows. |
| Generics `List[T]`, limited by interfaces: `fn show_all[T: Show](xs: List[T])` | A wrong type is reported at the call, not deep inside a library. |
| Type arguments stand after the name of a function only when nothing else says them: `size_of[Header]()` | The usual call stays short, and there is a way to write the rare one. |
| `interface Show { fn show(self) -> str }` lists methods; a type names what it supports: `struct User: Show { ... }` | A type never fits an interface by coincidence. |

## Memory

| Choice | Why |
|---|---|
| Every value has one owner and is freed when that owner's block ends | No garbage collector, and you can see when memory is freed. |
| Storing, assigning or returning a value moves it, except a return marked `from`; an extra copy is written `.clone()` | Expensive copies are visible, and using a moved value is a compile error. |
| Numbers, `bool` and structs and arrays made only of them are copied | Moving them would only cause pointless errors. |
| Parameters are `x: T` (read), `mut x: T` (change in place) or `own x: T` (take over) | The signature says everything a function can do to its input. |
| Calls repeat it for arguments: `sort(mut xs)`; a `mut self` method needs a `var`: `account.deposit(50)` | You can see which argument changes, and a `let` can never be changed by a method. |
| `user.name`, `xs[0]` and `xs[1..4]` (items 1, 2, 3) borrow part of a value | Looking at data never copies it, however long the list is. |
| A function may return a borrow if it names the one input it comes from: `fn top(xs: List[int]) -> List[int] from xs` | The signature shows whose data it is, without Rust's lifetime annotations. |
| If the result could come from two inputs, return a `.clone()` | One input per result keeps the rule and its errors simple. |
| A `let` can name a borrow; until its last use, the source can't be changed or moved | Borrowed data never changes or disappears while it is in use. |
| Two fields of a value are independent: while `page.title` is borrowed, `page.lines.push(x)` is fine | The compiler only complains when the same data is really at risk. |
| Borrows can't be stored in a field, a list or a `var`, and returned ones are read-only | No borrow can outlive the value it came from. |
| A struct with a method `fn free(self)` runs it by itself when a value ends, then its fields are freed | A file or memory from C is always given back, also after a `?` or an early `return`, and nobody can forget it. |
| Such a value is never copied, not even if it only consists of numbers: it has no `.clone()`, and nobody calls `free` | `free` runs exactly once. Where several parts of a program need the value, it is in a `thread.Shared`. |
| Shared or circular data lives in a `Pool[T]`, and links are `Id[T]` numbers | Graphs and trees work without pointers; an outdated `Id` is caught. |

```axiom
fn find_user(users: List[User], name: str) -> Option[User] from users {
    for user in users {
        if user.name == name {
            return some(user)
        }
    }
    return none
}
```

```axiom
extern "kernel32" {
    fn CloseHandle(handle: u64) -> i32
}

struct Handle {
    number: u64

    fn free(self) {
        unsafe CloseHandle(self.number)
    }
}
```

`free` doesn't run when a bug or `env.exit` ends the program, because Windows takes back everything then.

## Closures

| Choice | Why |
|---|---|
| A closure is a function without a name: `fn(u: User) -> int { return u.age }` | It is written like every other function, so there is no second form to choose or to mix up. |
| It states the types of its parameters and its result; the compiler fills in missing ones in its message | You see what it takes and gives without looking up the function it is passed to. |
| Its type is `fn(User) -> int`, the same as for a function with a name, which is passed by that name | Whoever calls it doesn't have to know which of the two it is. |
| It can read the variables around it, but never change them; what it should change is a `mut` parameter | No call changes a variable that isn't written in the call. |
| A plain closure borrows what it reads: it can be passed on or named with `let`, and until its last use those variables can't change, numbers included | It costs no memory, and it never works with an old value. |
| `own fn(...) ...` takes over what it reads (numbers are copied) and can be stored and returned | You can see where a value moves into a closure, and a stored closure can't outlive its data. |
| A number is copied in any case, so a function with the parameter `n: int` also fits where `own n: int` is needed | Two ways to write the same thing never stand in the way of each other. |
| `return` and `?` leave the closure, `break` and `continue` can't; a closure can't call itself | It behaves like the function it is. |
| Functions can't be compared with `==`; `.clone()` copies one with everything it owns | They have no content that could be equal. |
| Lists have no `map` or `filter`; that is a `for` loop | One way to go over many values. |

```axiom
fn at_least(limit: int) -> fn(User) -> bool {
    return own fn(u: User) -> bool { return u.age >= limit }
}

fn show_adults(mut users: List[User]) {
    let adult = at_least(18)
    users.sort_by(fn(u: User) -> int { return u.age })
    for user in users {
        if adult(user) {
            print(user.name)
        }
    }
}
```

## Maps

| Choice | Why |
|---|---|
| `Map[K, V]` finds a value by its key; `ages.set("Ada", 36)` adds or replaces it | One word, whether the key is new or not. |
| `ages["Ada"]` is for a key that is there; a missing one is a bug that stops the program and names the key. `ages.get("Ada")` gives an `Option` | The same two ways as for lists. |
| `ages["Ada"] += 1` and `groups["a"].push(x)` change a value in place, but `ages["Ada"] = 1` is rejected in favour of `set` | A misspelled key never adds an entry by accident. |
| `for entry in ages` gives `entry.key` and `entry.value`, always in the order in which the keys were added | A program prints the same in every run. |
| A key is a whole number, `bool`, text, or anything made only of these; generic code asks for it with `[K: Hash]` | No type has to define a hash, and a `float` that is almost equal can't get lost. |
| There is no form with content such as `{"a": 1}`, and no set type; a set is a `Map[T, bool]` | One way to fill a map. |

```axiom
fn count_words(text: str) -> Map[str, int] {
    var counts = Map[str, int]()
    for word in text.split(" ") {
        let before = counts.get(word).unwrap_or(0)
        counts.set(word.clone(), before + 1)
    }
    return counts
}
```

## Threads

| Choice | Why |
|---|---|
| `thread.start(own fn() -> int { ... })` runs a closure on a new thread, and `.wait()` gives its result | A thread owns what it uses, so two threads can never change the same data. That is checked before the program runs, without any special types. |
| When a `Thread` is freed, the program waits until it has ended | No thread is lost, and none works with data that is gone. |
| `thread.map(files, fn(path: str) -> int { ... })` spreads a list over all processor cores and returns the results in the same order | The most common use of threads needs no thread at all. The closure may look at the variables around it, because the call ends after it. |
| `thread.Channel[T]()` carries messages: `.send(x)`, `.close()`, and `for message in channel` until it is closed and empty | Work can wait for work without asking again and again. |
| `thread.Shared(0)` is a value that several threads change: `hits.change(fn(mut n: int) { n += 1 })`; `.get()` gives a copy | The value can't be reached without its lock, and the lock can't be forgotten or kept. |
| `.clone()` of a `Channel` or `Shared` is the same channel or value, not a second one | That is what they are for; each thread takes its own over. |
| When all threads wait for each other, the program stops and lists who waits where | A program that stands still without a word is the hardest bug to find. |
| A bug in any thread stops the whole program | A missing result never goes unnoticed. |

```axiom
use std.thread

fn resize(image: str) -> int {
    return image.len()
}

fn resize_all(images: List[str]) -> int {
    var bytes = 0
    for size in thread.map(images, resize) {
        bytes += size
    }
    return bytes
}
```

```axiom
use std.thread

fn main() {
    let jobs = thread.Channel[str]()
    var workers = List[thread.Thread[Unit]]()
    for number in 0..4 {
        let mine = jobs.clone()
        workers.push(thread.start(own fn() {
            for job in mine {
                print("worker {number} does {job}")
            }
        }))
    }
    for job in ["sweep", "cook", "wash"] {
        jobs.send(job.clone())
    }
    jobs.close()
}
```

## Errors

| Choice | Why |
|---|---|
| A function that can fail returns `Result[T, E]`, either `ok(x)` or `err(e)` | Failure is visible in the signature; there are no exceptions. |
| `?` passes an error up only if the error types match; otherwise use `.map_err(...)` | No hidden conversion between error types. |
| Ignoring a `Result` is a compile error, and `match` must cover every case | No failure is forgotten. |
| `.expect("why this can't fail")` takes the value out and stops the program if there is none, with the reason and the error | Where a failure would be a bug, the message still says what really happened. |
| Bugs (overflow, bad index, divide by zero, `panic("...")`) stop the program and name the line | A wrong number never travels on, and bugs aren't confused with expected failures. |

Compiler messages always have the same parts: place, what is wrong, exact fix. One run reports every independent error, and `--json` gives the same data to tools.

```text
error[type-mismatch] main.ax:4:17-4:29
    let total = count + price
                ^^^^^^^^^^^^^
wrong: `+` needs two values of the same type, but `count` is int and `price` is float
fix: replace 4:17-4:21 with `float(count)`
```

## Modules

| Choice | Why |
|---|---|
| One file is one module, named by its path: `net/http.ax` is `net.http` | A name tells you which file to open. |
| `use net.http`, then `http.get(...)`; no wildcards; `as` only when two names clash | Every outside name shows where it comes from. |
| Everything is private unless marked `pub` | The public part of a module is always deliberate. |
| `embed("logo.png")` is the content of a file as `List[u8]`. The path is a fixed text, starts in the folder of the source file, and is read when the program is built | Fonts and pictures travel inside the program, and a missing file is a message of the compiler instead of a surprise for the user. |
| Top level holds only `use`, `const`, `static`, `extern`, types, functions, tests and [`about`](#the-finished-program); programs start at `fn main()` | Nothing runs on import, so import order never matters. |

## Tests

| Choice | Why |
|---|---|
| `test "what should be true" { ... }` stands outside of functions, next to the code it tests, and may use everything in its file | Nothing has to be made `pub` for a test, and a change shows both at once. |
| `assert(found == expected)` ends the test if that isn't so, and shows both values as they are written in Axiom, also lists and structs | One form for every comparison, and no message to write. |
| `assert` stands only in a `test` | In the program itself, what can fail is a `Result`, and a bug is a `panic`. |
| A test also fails with every bug that stops a program, such as a bad index or `.expect("...")` on an error | What can't go on needs no `assert`. |
| `axiom test main.ax` runs all tests of a program, also those in its modules. `axiom test net/parser.ax` runs those of a module and of what it uses, and needs no `main` | One command finds them all; there is no list to keep. |
| Every test is a process of its own, and several run at the same time. After a minute it is stopped | A test that fails or never ends doesn't hide the others, and none depends on what another one did. |
| A test that has passed is run again only when something it uses has changed. One that asks for files, the clock, the input or threads, or calls C, is run each time | The result would be the same, so there is nothing to wait for. |
| Only tests that failed are shown, with what they printed. The exit code is 0 if all passed, otherwise 1 | There is nothing to read when all is well. |
| `check`, `build` and `run` find the mistakes in tests too, but leave them out of the program | A test never makes the finished program larger or slower. |

```axiom
fn with_tax(price: int) -> int {
    return price + price * 19 / 100
}

test "a tax of 19 percent" {
    assert(with_tax(100) == 119)
    assert(with_tax(0) == 0)
}
```

With `18` in the function, `axiom test shop.ax` says:

```text
failed: a tax of 19 percent
shop.ax:6:5: assert(with_tax(100) == 119)
expected: 119
found: 118

1 of 1 tests failed
```

## The finished program

| Choice | Why |
|---|---|
| `about(name: "Notes", version: "1.2.0", company: "Me & Co", copyright: "© 2027 Me & Co", icon: "notes.ico")` says what Windows shows of the program: in its properties, in the task manager, in the taskbar and as the picture of the file | It stands in the program itself, so there is no second file to keep in step. |
| It stands at most once, outside of functions, in the file with `fn main()`. Only `name` has to be there. The texts are fixed, or the name of a `const` | Everything is known when the program is built, and a mistake in it is a message of the compiler. |
| `version` has one to four numbers, such as `"1.2"` | Windows compares versions number by number. |
| `icon` is an `.ico` file, and its path starts in the folder of the source file. A window of `std.ui` shows it too | The same rule as for `embed`. |
| `axiom build --private` builds a program that says nothing about its source | Otherwise, the messages for bugs tell everybody the names of files and functions. |

```axiom
const VERSION = "1.2.0"

about(name: "Notes", version: VERSION, company: "Me & Co", copyright: "© 2027 Me & Co")

fn main() {
    print("Notes {VERSION}")
}
```

With `--private`, a bug stops the program with a code in place of the line and the message:

```text
error 1FED28-AA8642
```

What it means is in `build/shop.places`, which the build writes next to the program and which stays with the programmer:

```text
> axiom where shop.ax 1FED28-AA8642
shop.ax:6:13: index {index} is outside the list, which has {items(len)}
```

The first half is the place, the second one the message. Texts that the program itself gives to `panic` and `expect` stay as they are, because they are written for its users. The same source always gives the same codes. After a change they are all different, so keep the `.places` file of every version that you pass on.

## Calling C

| Choice | Why |
|---|---|
| `extern "user32" { ... }` lists C functions and names their library, found in the project's `lib` folder, then the system's | No build flags, headers or C compiler; the program calls the C function directly. |
| Every C call is marked: `unsafe MessageBoxW(...)`, and the mark covers the calls behind it, as in `unsafe GetDC(window).expect("no screen")` | The compiler can't check C code, so a search for `unsafe` finds every place a memory bug can start. |
| Numbers state their exact size: C's `int` is `i32`, `size_t` is `u64` | A number can't be passed in the wrong size by accident. |
| `mut x: T` gives C a `T*` to write to; an `extern struct` has C's memory layout | C's usual output parameters need no pointer code. |
| Other pointers are `Ptr[T]`; one that may be null is `Option[Ptr[T]]`, and null is `none` | A missing handle must be dealt with; an undeclared null from C stops the program. |
| A `Ptr` is not a borrow: it can be stored, but reading or writing through it needs `unsafe` | Handles from C have to live in structs, and the compiler can't track them. |
| `text.to_c()` and `text.to_c16()` give zero-ended `List[u8]` and `List[u16]` copies, passed with `.ptr()` | The copy is visible, and Windows' UTF-16 text works. |
| `text.ptr()` is the address of the text itself, without a zero at the end: `"hello\0".ptr()` is a C text without a copy | Functions that take a length, such as `WriteFile`, need no copy. |
| `extern fn` with a body can be called by C; `extern fn(i32) -> i32` is the type of a C function pointer | Windows, Steam and graphics libraries rely on callbacks and function pointers. |
| The program's own libraries and their `.dll` files lie in `lib/` next to `main.ax`; `extern "c"` is the C standard library | Every program finds its C code in the same place. |
| C may call an `extern fn` on any thread | It only gets its parameters, constants and `static` values, which every thread can change safely. |
| `static STOPPED = AtomicBool(false)` and `static HITS = AtomicI64(0)` are the only values outside of functions that change. They are used only through their methods: `.get()`, `.set(x)`, `.swap(x)`, and for numbers `.add(n)` and `.replace(old, new)` | A callback without a pointer to data of its own, such as a console handler, can tell `main` something, and no other global state can appear. |
| `packed extern struct` has no gaps between its fields | File formats, network packets and the tables of hardware are read and written as they are. |
| `Array[T, n]` in an `extern struct` is C's `T name[n]`. A C function that takes an array gets its address: `.ptr()` | C never copies an array into a call, so the signature says what really happens. |
| `size_of[T]()` is the size of a value in bytes, `offset_of[T](field)` the place of a field in an `extern struct`. Both can stand in a `const` | They are known before the program runs, and a size written by hand is wrong after the next change. |

```axiom
extern struct Window {}  // only C knows what is inside

extern "user32" {
    fn MessageBoxW(owner: Option[Ptr[Window]], text: Ptr[u16], title: Ptr[u16], kind: u32) -> i32
}

fn show_message(text: str) -> bool {
    let c_text = text.to_c16()
    let c_title = "Axiom".to_c16()
    let button = unsafe MessageBoxW(none, c_text.ptr(), c_title.ptr(), 0)
    return button != 0
}
```

The compiler can't compare a declaration with the C header, so a wrong declaration is a bug it won't report.

```axiom
static STOPPED = AtomicBool(false)

extern "kernel32" {
    fn SetConsoleCtrlHandler(handler: extern fn(u32) -> i32, add: i32) -> i32
}

extern fn on_signal(_: u32) -> i32 {
    STOPPED.set(true)
    return 1
}

fn run_until_stopped() {
    unsafe SetConsoleCtrlHandler(on_signal, 1)
    while not STOPPED.get() {
        print("working")
    }
}
```

## Bytes and addresses

| Choice | Why |
|---|---|
| `List[u8].zeroed(n)` is a list of `n` zeros, `List[T].with_capacity(n)` an empty one with room for `n` items | One allocation instead of many, and the size is visible. |
| `to.copy_from(at, source, start, count)` copies items in one go, and `==` compares two lists of numbers or parts of them in one go: `data[0..2] == [77, 90]` | They are as fast as C's `memcpy` and `memcmp`, and both ranges are checked. |
| `Array[T, n]` has `a[i]`, `for x in a`, `==`, `.len()`, `.ptr()` and `.copy_from(...)`. Its length is a number or a `const`, and a part `a[x..y]` is a `List[T]` that looks into it | Every function that takes a `List[T]` also takes an array: `sum(a[0..a.len()])`. So there are no functions for just one length. |
| The items of an array are plain data, without a `str` or `List` in them, and at most 1048576 | An array is copied like a number, and the stack has 8 MB. |
| `std.bytes` reads and writes numbers in a `List[u8]`, lowest byte first: `bytes.read_u32(data, at)`, `bytes.write_u32(mut data, at, value)` | The order of bytes is the same on every computer, and a place outside of the list is a bug that stops the program. |
| `ptr.cast[U]()` sees the same address as another type; `Ptr[T].from_address(n)` gives an `Option`, which is `none` for 0 | Nothing is converted, and a null address can't be used by accident. |
| `ptr.copy_to(to, count)` and `ptr.fill(byte, count)` work on `count` items, and the ranges may overlap | There is one way to copy memory, and it is always right. |
| `ptr.read_volatile()` and `ptr.write_volatile(x)` always happen, in the order in which they are written | Registers of hardware do something when they are read, so no access may be left out. |
| A `Ptr` may point anywhere: reading and writing never ask for an address that fits the type | Data from files and the network rarely lies at an even address. |
| Everything here that the compiler can't check needs `unsafe`: all of `Ptr` except `.offset(n)` and `.address()` | One word finds every place where memory can break. |

```axiom
use std.bytes

packed extern struct Header {
    magic: u16
    size: u32
}

const HEADER_SIZE = size_of[Header]()

fn header(size: u32) -> List[u8] {
    var data = List[u8].zeroed(HEADER_SIZE)
    bytes.write_u16(mut data, 0, 0x4d42)
    bytes.write_u32(mut data, offset_of[Header](size), size)
    return data
}

fn read_header(data: List[u8]) -> Header {
    return unsafe data[0..HEADER_SIZE].ptr().cast[Header]().read()
}
```

```axiom
const NAME_SIZE = 8

packed extern struct Section {
    name: Array[u8, NAME_SIZE]
    size: u32
}

fn section(name: str, size: u32) -> Section {
    var made = Section(name: Array[u8, NAME_SIZE](), size: size)
    made.name.copy_from(0, name.bytes(), 0, name.len().min(NAME_SIZE))
    return made
}

fn is_code(section: Section) -> bool {
    return section.name[0..5] == ".text".bytes()
}
```

## Without the runtime

`axiom build --freestanding` builds a program that consists only of its own code: no runtime, no C library, and no library of Windows that it doesn't name. That is what drivers, boot code and the smallest tools need.

| Choice | Why |
|---|---|
| It is an option of the command, not a second language: the same file may also be built with the runtime | There is nothing else to learn, and the same checks count. |
| What needs the runtime is a mistake with its place: lists, maps and texts that are made while the program runs, `print`, threads | Nothing asks for memory in secret. Arrays, structs, enums, `Option`, pointers, closures that aren't `own`, `static` values and C calls all work. |
| A closure that reads variables lies on the stack there, so it can be passed on and named with `let`. Copying one with `.clone()` stops the program as a bug | The copy would need memory, and only the running program knows whether a function value has variables. |
| `pub extern fn Name(...)` keeps its name in the program file, and may be written in capitals | The linker and C code find it. C has no modules, so each name is there once. |
| The program starts at `fn main()`, or at the function named with `--entry Name` | A boot loader or Windows decides how it calls the program. |
| A bug calls `pub extern fn axiom_trap(message: Ptr[u8], place: Ptr[u8]) -> Never` if the program has it. Both texts end with a zero. Without it the processor stops the program with an invalid instruction | Only the program knows where a message can go. No check is left out. |
| Only the libraries named in `extern "..."` and with `--lib` are linked. `extern "c"` doesn't exist here | Every dependency stands in the program or in the command. |
| A driver uses only the processor's registers for whole numbers. `float` and `f32` can stand in its memory, but reading or calculating one is a mistake with its place | The other registers belong to the program that Windows has interrupted. |

| Option | Meaning |
|---|---|
| `--entry <function>` | where the program starts; `main`, or `DriverEntry` for a driver |
| `--subsystem <console, windows or native>` | what Windows prepares for it; `console`, or `native` for a driver |
| `--driver` | a driver for Windows: `build/<name>.sys`, linked with `/driver /kernel` and a checksum, movable in memory, without settings that only programs have |
| `--output <file>` | where the finished program is written; missing folders are made. Also there without `--freestanding` |
| `--libpath <folder>`, `--lib <name>` | another folder with libraries, another library; both can be there several times |

```axiom
extern "kernel32" {
    fn GetStdHandle(number: i32) -> u64
    fn WriteFile(file: u64, bytes: Ptr[u8], count: u32, mut written: u32, overlapped: u64) -> i32
    fn ExitProcess(code: u32) -> Never
}

pub extern fn axiom_trap(message: Ptr[u8], place: Ptr[u8]) -> Never {
    unsafe ExitProcess(101)
}

pub extern fn Start() -> i32 {
    let text = "hello\n"
    let output = unsafe GetStdHandle(-11)
    var written = u32(0)
    unsafe WriteFile(output, text.ptr(), u32(text.len()), mut written, 0)
    return 0
}
```

`axiom build --freestanding --entry Start hello.ax` writes a program of 2.5 KB.

**Not in version 1:** macros, operator overloading, and from C: C++ classes, C macros and `printf`-style functions. Each can be added later without breaking existing programs.

## Details

These were settled while building the alpha. Each one is checked by the compiler, with the fix in its message.

| Choice | Why |
|---|---|
| Types start with a capital letter, everything else with a small one (`int`, `str` and the other built-in types are the exception) | `Name(...)` always creates a value and `name(...)` always calls a function. |
| `for i in 0..n` counts from 0 to n - 1; `for _ in 0..n` when the number isn't needed | One form of counting, and it fits `xs[i]`. |
| `==` compares two values of the same type by content; `<` and `sort()` work on numbers and texts, other lists use `sort_by(key)` | No type has to define what equal means, and the order of structs is never guessed. |
| `&`, <code>&#124;</code>, `^`, `<<` and `>>` need parentheses next to other operators | Languages disagree on their order, so a habit could be silently wrong. |
| `%` keeps the sign of its left side: `-7 % 3` is `-1` | The same as in C and Rust. |
| `str` counts in bytes: `len()`, `text[0..4]`; cutting inside a character stops the program; `chars()` gives the characters | Positions are fast and match files and C, and a broken text can't exist. |
| A case can name a constant: `LIMIT => ...` fits when the value equals it | Numbers from C and file formats get names, and it can't be mistaken for a new name, because constants are written in capitals. |
| `match x` only looks at `x`; `match own x` and `for item in own items` take it apart | Looking is the normal case, and giving a value up is visible. |
| A function without a result has no `->`; where a type is needed, as in `Result[Unit, E]`, it is `Unit`, and its value is `ok()` | There is no second way to write "nothing". |
| `Never` is the result of a function that doesn't come back, such as `panic` and `env.exit` | The compiler knows that no value is needed after it. |
| `?` also works on `Option`, in a function that returns an `Option` | A missing value is passed up like an error. |
| A field can't be moved out of a struct; copy it with `.clone()` | A struct is always complete. |
| A `const` is a number, `bool` or text without `{ }`, made from literals, other constants and operators | It is known before the program runs, so nothing happens in secret at the start. |
| A program is at most 200 levels deep; each bracket, block and operator in a row is one | The compiler never runs out of stack, and says where to take something out. |
| A bug ends the program with exit code 101 | Scripts can tell a bug from the program's own exit codes. |

The standard library is listed in [`docs/library/STD.md`](../library/STD.md).

## Examples

**1. Hello world**

```axiom
fn main() {
    print("hello, world")
}
```

**2. Struct with methods**

```axiom
struct Account {
    owner: str
    balance: int

    fn deposit(mut self, amount: int) {
        self.balance += amount
    }

    fn describe(self) -> str {
        return "{self.owner} has {self.balance}"
    }
}

fn main() {
    var account = Account(owner: "Ada", balance: 100)
    account.deposit(50)
    print(account.describe())
}
```

**3. Error handling**

```axiom
enum AgeError {
    NotANumber(ParseError)
    OutOfRange(int)
}

fn parse_age(text: str) -> Result[int, AgeError] {
    let age = text.parse_int().map_err(AgeError.NotANumber)?
    if age < 0 or age > 150 {
        return err(AgeError.OutOfRange(age))
    }
    return ok(age)
}

fn main() {
    match parse_age("200") {
        ok(age) => print("age {age}")
        err(AgeError.NotANumber(e)) => print("not a number: {e}")
        err(AgeError.OutOfRange(n)) => print("{n} is out of range")
    }
}
```

**4. Loop over a list**

```axiom
fn average(xs: List[float]) -> Option[float] {
    if xs.len() == 0 {
        return none
    }
    var total = 0.0
    for x in xs {
        total += x
    }
    return some(total / float(xs.len()))
}

fn main() {
    let temps = [19.5, 22.0, 24.5]
    match average(temps) {
        some(avg) => print("average {avg}")
        none => print("no data")
    }
}
```

**5. Small command-line tool** (`find <word> <file>` prints the matching lines)

```axiom
use std.env
use std.fs

fn find(word: str, path: str) -> Result[int, fs.Error] {
    let text = fs.read_text(path)?
    var number = 0
    var hits = 0
    for line in text.lines() {
        number += 1
        if line.contains(word) {
            hits += 1
            print("{number}: {line}")
        }
    }
    return ok(hits)
}

fn main() {
    let args = env.args()
    if args.len() != 2 {
        eprint("usage: find <word> <file>")
        env.exit(2)
    }
    match find(args[0], args[1]) {
        ok(hits) => print("{hits} matching lines")
        err(e) => {
            eprint("cannot read {args[1]}: {e}")
            env.exit(1)
        }
    }
}
```
