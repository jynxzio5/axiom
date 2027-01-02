# The network

Three modules: `std.http` for the web, `std.json` for the data that is sent there, and `std.net` for plain connections, which the other two are built on.

Everything here waits until it is done. What should go on meanwhile belongs on another thread (`thread.start`), and many requests at the same time are one call: `thread.map(addresses, load)`.

Everything that can go wrong in `std.net` and `std.http` is a `net.Error`, and `"{e}"` says in a whole sentence what happened and with whom:

| | |
|---|---|
| `NotFound(str)` | no computer has this name, or there is no network |
| `Refused(str)` | no program is waiting at this port |
| `TimedOut(str)` | the other side is silent |
| `Closed(str)` | the connection ended too early |
| `NotSecure(str)` | the certificate is wrong, or the encryption failed |
| `InUse(str)` | another program already has the port |
| `Invalid(str)` | an address, a header or an answer makes no sense |
| `Other(str)` | anything else, with the number that Windows gives it |

## Ask a server

```axiom
use std.http
use std.json
use std.net

enum Problem {
    Network(net.Error)
    Data(json.Error)
    Status(int)
}

fn temperature(city: str) -> Result[float, Problem] {
    let reply = http.get("https://example.com/weather").with_query("city", city).send().map_err(Problem.Network)?
    if reply.status != 200 {
        return err(Problem.Status(reply.status))
    }
    let data = json.parse(reply.text()).map_err(Problem.Data)?
    return data.get("temperature").map_err(Problem.Data)?.float().map_err(Problem.Data)
}

fn main() {
    match temperature("São Paulo") {
        ok(degrees) => print("{degrees} °C")
        err(Problem.Network(e)) => print("{e}")
        err(Problem.Data(e)) => print("{e}")
        err(Problem.Status(status)) => print("the server answered {status}")
    }
}
```

| | |
|---|---|
| Start | `http.get(address)`, `http.post(address)`, `http.put(address)`, `http.patch(address)`, `http.delete(address)`; the address starts with `https://` or `http://` |
| Add | `.with_query(name, value)` (to the address), `.with_header(name, value)`, `.with_timeout(milliseconds)` (how long the server may be silent, 30 seconds without it) |
| Body | `.with_json(value)`, `.with_text(text)`, `.with_field(name, value)` (one field of a form), `.with_file(name, file_name, type, bytes)` (a file in a form), `.with_body(type, bytes)` |
| Send | `.send() -> Result[http.Response, net.Error]`; nothing happens before |
| Answer | `reply.status`, `reply.text()`, `reply.body` (a `List[u8]`), `reply.header(name) -> Option[str]` |

Every answer is `ok`, also one with the status 404 or 500. Redirects are followed up to 10 times, but never from `https` to `http`. The certificate of the other side is always checked, and nothing older than TLS 1.2 is accepted.

`http.encode(text)` writes a text so that it can stand in one part of an address: `"a b/c"` becomes `a%20b%2Fc`. `.with_query` does that by itself.

## Be a server

```axiom
use std.http
use std.net
use std.thread

fn answer(request: http.Request, visits: thread.Shared[int]) -> http.Response {
    match "{request.method} {request.path}" {
        "GET /" => {
            let count = visits.change(fn(mut n: int) -> int {
                n += 1
                return n
            })
            return http.html(200, "<h1>Visit {count}</h1>")
        }
        "GET /hello" => return http.text(200, "Hello {request.query("name").unwrap_or("you")}")
        _ => return http.text(404, "There is nothing at {request.path}.")
    }
}

fn run() -> Result[Unit, net.Error] {
    let visits = thread.Shared(0)
    let server = http.serve("localhost", 8080, own fn(request: http.Request) -> http.Response { return answer(request, visits) })?
    print("http://localhost:{server.port()}")
    server.wait()
    return ok()
}

fn main() {
    run().expect("the server runs")
}
```

`http.serve(host, port, answer)` starts the server and returns at once. Requests are answered at the same time on many threads, so what they share belongs in a `thread.Shared`. With the host `"localhost"` only programs on this computer can ask, with `"0.0.0.0"` everyone who can reach it. Port 0 takes one that is free. `examples/notes_server/` is a larger program.

| | |
|---|---|
| Request | `.method`, `.path` (without the question mark and what follows), `.query(name) -> Option[str]`, `.header(name) -> Option[str]`, `.body_text()`, `.body` (a `List[u8]`), `.field(name) -> Option[str]` (of a form) |
| Answer | `http.text(status, text)`, `http.html(status, page)`, `http.json(status, value)`, `http.bytes(status, type, bytes)`, `http.empty(status)`, `http.redirect(address)`; each with `.with_header(name, value)` |
| Server | `.port()`, `.stop()` (what is being answered gets its answer), `.wait()` (until it was stopped) |

A test needs no network: `answer(http.get("/hello?name=Ada"))` gives the answer directly.

What the server does by itself:

- It asks for nothing that isn't there: a request that breaks the rules of HTTP gets the status 400, a body of more than 16 MB 413, headers of more than 64 KB 431.
- A path with `..` in it is refused, so a path behind the name of a folder stays in that folder.
- `HEAD` arrives as `GET`, and the body of the answer is left out.
- A header with a line break is never sent. The answer is the status 500 with the reason, also for a status that doesn't exist.
- A bug in `answer` stops the whole program, like every bug. What a request can get wrong belongs in a `Result`, not in an `expect`.
- A connection that is silent for 30 seconds is closed. There can be 1000 at the same time, the others wait.

## WebSockets

A WebSocket carries messages in both directions for as long as both sides want. The client:

```axiom
use std.http
use std.net

fn listen(address: str) -> Result[Unit, net.Error] {
    let socket = http.get(address).connect()?
    socket.send("hello")?
    while true {
        match socket.receive()? {
            http.Message.Text(text) => print(text)
            http.Message.Bytes(bytes) => print("{bytes.len()} bytes")
            http.Message.End(code, why) => {
                print("the end: {code} {why}")
                return ok()
            }
        }
    }
}

fn main() {
    match listen("wss://example.com/news") {
        ok(_) => {}
        err(e) => print("{e}")
    }
}
```

The server answers a request with `http.socket(talk)`. `talk` runs as long as the connection lasts:

```axiom
use std.http

fn echo(socket: http.Socket) {
    while true {
        match socket.receive() {
            ok(http.Message.Text(text)) => {
                match socket.send(text) {
                    ok(_) => {}
                    err(_) => return
                }
            }
            _ => return
        }
    }
}

fn main() {
    let server = http.serve("localhost", 8080, fn(request: http.Request) -> http.Response {
        return match request.path {
            "/echo" => http.socket(echo)
            _ => http.text(404, "There is nothing here.")
        }
    }).expect("the port is free")
    server.wait()
}
```

| | |
|---|---|
| Open | `http.get(address).connect() -> Result[http.Socket, net.Error]`; the address starts with `wss://` or `ws://`, and headers and queries are added as for every request |
| Receive | `.receive() -> Result[http.Message, net.Error]` waits as long as it takes: `http.Message.Text(str)`, `Bytes(List[u8])`, or `End(int, str)` with the code and the reason of whoever ended it |
| Send | `.send(text)`, `.send_bytes(bytes)`, both `-> Result[Unit, net.Error]` |
| End | `.close(code, why)`; 1000 is a normal end, 3000 to 4999 are free for programs |

- A copy of a socket is the same socket, so one thread can receive while others send. `.close()` also wakes the one that receives; it gets the same `End`.
- An error of `.receive()` means that the connection is broken, and nothing more will come. Pings are answered while a thread is in `.receive()`.
- A message can have 64 MB from a server and 16 MB from a client.
- A browser sends its user's cookies along, whichever page opens the socket. A server that relies on them has to check `request.header("origin")`.

## JSON

`json.parse(text)` gives a `json.Value`. Each step into it can fail, and the error says what was found instead: `expected a whole number, found "12"`.

| | |
|---|---|
| Read | `.get(name) -> Result[json.Value, json.Error]` (out of an object), `.text()`, `.int()`, `.float()`, `.bool()`, `.list()`, all as a `Result` with `json.Error`; `.is_null()` |
| Cases | `json.Value.Null`, `Bool(bool)`, `Int(int)`, `Float(float)`, `Text(str)`, `List(List[json.Value])`, `Object(Map[str, json.Value])` |
| Write | `"{value}"` is the value as JSON; `json.object()` is an object without fields, and `.with(name, value)` adds one or replaces it |

```axiom
use std.json

fn user(name: str, skills: List[str]) -> json.Value {
    var items = List[json.Value]()
    for skill in skills {
        items.push(json.Value.Text(skill.clone()))
    }
    return json.object().with("name", json.Value.Text(name.clone())).with("skills", json.Value.List(items))
}

fn main() {
    print("{user("Ada", ["math", "code"])}")
}
```

The fields stay in the order in which they were set or read.

## Plain connections

```axiom
use std.net
use std.thread

fn greet(guest: net.Connection) -> Result[Unit, net.Error] {
    guest.write_text("What is your name?\n")?
    let name = guest.read_line()?.unwrap_or("nobody")
    return guest.write_text("Hello {name}!\n")
}

fn serve(port: int) -> Result[Unit, net.Error] {
    let listener = net.listen("localhost", port)?
    var guests = List[thread.Thread[Unit]]()
    while true {
        match listener.accept()? {
            none => return ok()
            some(guest) => guests.push(thread.start(own fn() {
                match greet(guest) {
                    ok(_) => {}
                    err(e) => eprint("{e}")
                }
            }))
        }
    }
}

fn main() {
    match serve(7000) {
        ok(_) => {}
        err(e) => print("{e}")
    }
}
```

| | |
|---|---|
| Connect | `net.connect(host, port)`, `net.connect_secure(host, port)` (encrypted, and the other side has proved that it is `host`), both `-> Result[net.Connection, net.Error]` |
| Read | `.read() -> Result[List[u8], net.Error]` (what is there; waits for at least one byte, empty at the end), `.read_exact(count)`, `.read_line() -> Result[Option[str], net.Error]` (`none` at the end) |
| Write | `.write(bytes)`, `.write_text(text)` |
| Control | `.set_timeout(milliseconds)` (without it, reading waits as long as it takes), `.close()` |
| Wait for others | `net.listen(host, port) -> Result[net.Listener, net.Error]` with `.accept() -> Result[Option[net.Connection], net.Error]` (`none` when it was closed), `.port()`, `.close()` |
| Single packets (UDP) | `net.udp(host, port) -> Result[net.Udp, net.Error]` with `.find(host, port) -> Result[net.Address, net.Error]`, `.send(address, bytes)`, `.receive() -> Result[Option[net.Packet], net.Error]` (`packet.from`, `packet.bytes`), `.port()`, `.close()` |

A copy of a connection is the same connection, so one thread can read while another one writes. It ends with the last copy, or earlier with `.close()`, which also wakes a thread that is waiting in `.read()`.

## Not there yet

Servers with `https` (until then, such a server stands behind a program like Caddy or nginx), reading the files of a form, HTTP/2, compressed WebSockets, compressed answers, using one connection for several requests of `http.get`, and the proxy settings of Windows.
