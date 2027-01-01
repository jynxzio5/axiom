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

Each of them can be changed with methods, one after another: `ui.text("Done").bold().size(18.0)`. All sizes are `float`, in units that are one pixel on a screen with 100 % scaling.

| | |
|---|---|
| Letters | `.size(14.0)`, `.bold()`, `.muted()` (less important), `.color(c)` |
| Surface | `.background(c)`, `.radius(8.0)`; a color is `ui.rgb(255, 120, 0)`, and `.faded(0.5)` lets the background shine through |
| Button | `.primary()`, `.danger()`, `.quiet()` |
| Room | `.width(w)`, `.height(h)`, `.grow()` (takes what is left), `.wide()` (as wide as its column), `.padding(p)` (inside the edge), `.gap(g)` (between the content) |
| Place | `.align(ui.Align.Center)`, `Start` or `End`: where the content of a row or column stands |
| Use | `.disabled(condition)`, `.enter(message)` (what Enter sends in an input) |
| Lists | `.key("{id}")`: a name that stays the same when rows above it come and go, so that focus and movement stay with the right one |

The window has 24 units of padding unless the outermost view sets its own, and it scrolls when it is smaller than its content.

## In `update`

| | |
|---|---|
| `window.start(own fn() -> Message { ... })` | does something that takes time on another thread. The window goes on, and the message arrives in `update` when it is done. When the window is closed earlier, the program still waits for it. |
| `window.copy(text)` | puts a text on the clipboard |
| `window.close()` | closes the window |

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
| `test.wait()` | waits for everything `window.start` began |
| `test.app()`, `test.texts()` | the data, and all texts in the window |
| `test.save_picture(path, dark) -> Result[Unit, fs.Error]` | draws the window into a PNG file, twice as sharp as on a normal screen; needs a graphics card |

## Keyboard

Tab and Shift+Tab go through everything that can be used, Enter or Space press, the arrows move sliders and choices. Inputs know selection, Ctrl+A, C, X, V, whole words with Ctrl, and a double click for a word.

## Limits

Windows only so far. No pictures, no inputs with several rows, no writing from right to left, and screen readers can't read the window.
