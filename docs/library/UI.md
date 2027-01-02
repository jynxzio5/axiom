# User interfaces

`use std.ui` opens windows. The library draws every control itself on the graphics card, dark or light as the user has set it in Windows.

A program has three parts: its data, a `view` that describes the window for that data, and an `update` that changes the data when the user does something. Nothing in the window has to be changed by hand.

```axiom
use std.ui

struct Counter {
    count: int
}

enum Message {
    Add
    Reset
}

fn view(app: Counter) -> ui.View[Message] {
    return ui.column([
        ui.title("{app.count}"),
        ui.row([
            ui.button("Add one", Message.Add).primary(),
            ui.button("Reset", Message.Reset).disabled(app.count == 0),
        ]),
    ])
}

fn update(mut app: Counter, message: Message, window: ui.Window[Message]) {
    match message {
        Message.Add => app.count += 1
        Message.Reset => app.count = 0
    }
}

fn main() {
    ui.run("Counter", 320.0, 200.0, Counter(count: 0), view, update)
}
```

`ui.run(title, width, height, data, view, update)` returns the data when the window closes. `examples/tasks/` is a larger program.

## What a window is made of

`change` is a function that turns what the user did into a message. The name of a case with that data fits as it is: with `Name(str)` in `Message`, it is `ui.input(app.name, "Your name", Message.Name)`. When it needs more, it is a closure: `own fn(on: bool) -> Message { return Message.Check(id, on) }`.

| | |
|---|---|
| Show | `ui.text(text)`, `ui.title(text)`, `ui.progress(part)` (from 0 to 1), `ui.divider()` |
| Use | `ui.button(text, message)` |
| | `ui.input(text, hint, change)`: one row to write in; `change` gets a `str` |
| | `ui.checkbox(text, on, change)`, `ui.switch(text, on, change)`: `change` gets a `bool` |
| | `ui.slider(value, low, high, change)`: `change` gets a `float` |
| | `ui.choice(["One", "Two"], selected, change)`: options side by side; `change` gets the number of the option, from 0 |
| Arrange | `ui.row([...])`, `ui.column([...])`, `ui.card([...])` (a column on a surface of its own), `ui.scroll([...])` (a column that scrolls) |
| | `ui.space()`: empty room that pushes what follows to the other side |
| | `ui.stack([...])`: things at places of their own, which `.at(x, y)` names, each over the ones before it |
| Paint | `ui.drawing(paint)`: a picture that the program paints itself, see [Painting](CANVAS.md) |

Each of them can be changed with methods, one after another: `ui.text("Done").bold().size(18.0)`. All sizes are `float`, in units that are one pixel on a screen with 100 % scaling.

| | |
|---|---|
| Letters | `.size(14.0)`, `.bold()`, `.muted()` (less important), `.color(c)`, `.spacing(s)` (more room behind every letter), `.font(name)`, see [the window](#the-window) |
| Surface | `.background(c)`, `.radius(8.0)`; a color is `ui.rgb(255, 120, 0)`, and `.faded(0.5)` lets the background shine through |
| Button | `.primary()`, `.danger()`, `.quiet()` |
| Room | `.width(w)`, `.height(h)`, `.grow()` (takes what is left), `.wide()` (as wide as its column), `.padding(p)` (inside the edge), `.gap(g)` (between the content) |
| Place | `.align(ui.Align.Center)`, `Start` or `End`: where the content of a row or column stands, or the text in an input |
| In a `stack` | `.at(x, y)`: from the top left corner; `.covers()`: the mouse doesn't reach what lies under it |
| Use | `.disabled(condition)`, `.enter(message)` (what Enter sends in an input), `.tip(text)` (stands next to the mouse when it stays there for a moment) |
| Look | `.paint(paint)`: the program paints it instead of the library, see [Painting](CANVAS.md) |
| Lists | `.key("{id}")`: a name that stays the same when rows above it come and go, so that focus and movement stay with the right one |

The window has 24 units of padding unless the outermost view sets its own or is a `stack`, and it scrolls when it is smaller than its content.

## In `update`

| | |
|---|---|
| `window.start(own fn() -> Message { ... })` | does something that takes time on another thread. The window goes on, and the message arrives in `update` when it is done. When the window is closed earlier, the program still waits for it. |
| `window.copy(text)` | puts a text on the clipboard |
| `window.after(seconds, message)` | sends a message in so many seconds |
| `window.time` | seconds on the clock of the window, which never jumps |
| `window.resize(width, height)` | gives the window another size, in the middle of the screen |
| `window.minimize()` | leaves only its button in the taskbar |
| `window.close()` | closes the window |

## The window

`ui.run_frame(frame, data, view, update)` is `run` for a window with more than a title and a size:

```axiom
use std.ui

enum Message {
    Close
}

fn view(app: int) -> ui.View[Message] {
    return ui.column([
        ui.row([ui.text("Notes"), ui.space(), ui.button("✕", Message.Close).quiet().tip("Close")]).drags_window(),
        ui.text("Hello"),
    ])
}

fn update(mut app: int, message: Message, window: ui.Window[Message]) {
    window.close()
}

fn main() {
    ui.run_frame(ui.frame("Notes", 400.0, 300.0).borderless(), 0, view, update)
}
```

| | |
|---|---|
| `.borderless()` | only the content, without a title bar. The program draws its own buttons, and the user moves the window with a view that has `.drags_window()` |
| `.icon(bytes)` | the content of an `.ico` file. Without it, the window shows the icon that the program has from [`about`](../spec/SPEC.md#the-finished-program) |
| `.font(name, bytes)` | a font for `.font(name)` and for painting: the content of a `.ttf` file |
| `.picture(name, bytes)` | a picture for [painting](CANVAS.md): the content of a `.png` file |

`embed("logo.png")` gives the content of a file and makes it a part of the program, so the finished `.exe` needs no other files.

## Tests

`ui.test` takes the same arguments as `run` without the title, and opens no window.

```axiom
use std.ui

struct App {
    name: str
}

enum Message {
    Name(str)
    Clear
}

fn view(app: App) -> ui.View[Message] {
    return ui.column([ui.input(app.name, "Your name", Message.Name), ui.button("Clear", Message.Clear)])
}

fn update(mut app: App, message: Message, window: ui.Window[Message]) {
    match message {
        Message.Name(name) => app.name = name.clone()
        Message.Clear => app.name = ""
    }
}

fn main() {
    var test = ui.test(400.0, 300.0, App(name: ""), view, update)
    test.click("Your name")
    test.write("Ada")
    print(test.app().name)
    test.click("Clear")
    print("{test.texts()}")
}
```

| | |
|---|---|
| `test.click(text)` | clicks what has this text; an input also goes by its hint. If there is nothing, the program stops and lists what can be clicked. |
| `test.write(text)`, `test.enter()` | writes into the input that was clicked, or presses Enter |
| `test.move_to(x, y)`, `test.press()`, `test.release()` | the mouse, at a place in the window |
| `test.wait()` | waits for everything `window.start` began |
| `test.wait_for(seconds)` | lets time pass on the clock of the window, without waiting for it: for `window.after`, tips and movement. The clock starts at 0 |
| `test.tip()` | the tip next to the mouse, or nothing |
| `test.app()`, `test.texts()` | the data, and all texts in the window |
| `test.save_picture(path, dark) -> Result[Unit, fs.Error]` | draws the window into a PNG file, twice as sharp as on a normal screen unless `test.scale` is changed; needs a graphics card |

`ui.test_frame` is the same for a program that starts with `run_frame`.

## Keyboard

Tab and Shift+Tab go through everything that can be used, Enter or Space press, the arrows move sliders and choices. Inputs know selection, Ctrl+A, C, X, V, whole words with Ctrl, and a double click for a word.

## Limits

Windows only so far. Pictures only in what the program [paints](CANVAS.md), no inputs with several rows, no writing from right to left, and screen readers can't read the window.
