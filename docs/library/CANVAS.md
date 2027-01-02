# Painting

`std.canvas` is for everything that doesn't look like the controls of the library: a program paints a view itself, pixel by pixel as a browser would. Shapes, letters, shadows, blurs and gradients follow the rules of Chromium, so a design that was made for the web looks the same.

```axiom
use std.canvas
use std.ui

struct App {
    count: int
}

enum Message {
    Add
}

fn view(app: App) -> ui.View[Message] {
    let count = app.count
    return ui.stack([
        ui.drawing[Message](own fn(mut c: canvas.Canvas) {
            c.box(0.0, 0.0, c.width, c.height, canvas.surface(canvas.rgb(12, 12, 16)))
            c.text("{count}", 20.0, 50.0, canvas.style("", 32.0).color(canvas.rgb(255, 255, 255)))
        }).width(300.0).height(160.0),
        ui.button("Add", Message.Add).at(20.0, 90.0).width(120.0).height(40.0).paint(button),
    ])
}

fn button(mut c: canvas.Canvas) {
    let calm = canvas.rgb(180, 20, 40)
    let bright = canvas.rgb(230, 40, 60)
    // Goes from 0 to 1 in 0.15 seconds while the mouse is over the button.
    let fill = canvas.mix(calm, bright, c.hovering(0.15))
    c.box(0.0, 0.0, c.width, c.height, canvas.surface(fill).radius(10.0).shadow(0.0, 4.0, 12.0, canvas.rgb(180, 20, 40).faded(0.4)))
    let words = canvas.style("", 14.0).color(canvas.rgb(255, 255, 255))
    let width = c.text_width("Add", words)
    c.text("Add", canvas.middle(c.width, width), 25.0, words)
}

fn update(mut app: App, message: Message, window: ui.Window[Message]) {
    match message {
        Message.Add => app.count += 1
    }
}

fn main() {
    ui.run("Painted", 300.0, 160.0, App(count: 0), view, update)
}
```

`ui.drawing(paint)` is a view that only shows something. `.paint(paint)` on a button, an input or any other view changes only its look: the mouse, the keyboard and the focus work as before. What is painted lies under everything that the library draws itself.

The function gets a `Canvas` whose top left corner is that of the view. `c.width` and `c.height` are the size of the view, and all numbers are in the units of the layout.

## Shapes

| | |
|---|---|
| `c.box(x, y, width, height, surface)` | a box. It stands on whole pixels, as in browsers |
| `canvas.surface(paint)` | what fills it, with `.radius(r)`, `.border(width, paint)` and `.shadow(x, y, blur, paint)`, which can be there several times |
| `c.fill(path, paint)`, `c.stroke(path, pen, paint)` | the area in a path, or a line along it |
| `canvas.path()` | `.move_to(x, y)`, `.line_to(x, y)`, `.curve_to(bend_x, bend_y, x, y)`, `.arc(x, y, radius, from, to)` in degrees, `.close()` |
| `canvas.pen(width)` | `.round()` ends, `.dashed(stroke, gap)` |
| `c.picture(name, x, y, width, height)` | a picture that the window got with [`Frame.picture`](UI.md#the-window) |

## Colors

| | |
|---|---|
| `canvas.rgb(red, green, blue)`, `canvas.transparent()` | one color, each part from 0 to 255 |
| `canvas.linear(from_x, from_y, to_x, to_y, stops)` | colors along a line; a stop is `canvas.stop(0.5, color)` with a place from 0 to 1 |
| `canvas.diagonal(x, y, width, height, stops)` | from the top left corner of a box to the bottom right one |
| `canvas.radial(x, y, radius, stops)` | from a point outwards |
| `.faded(0.5)`, `.repeated()` | half as strong; the colors start again where they end |
| `canvas.mix(a, b, part)` | a paint on the way from one to the other |

## Letters

| | |
|---|---|
| `c.text(text, x, y, style)` | one row; `y` is the line on which the letters stand |
| `canvas.style(font, size)` | `font` is a name given with [`Frame.font`](UI.md#the-window), or `""` for the font of the system; `.color(paint)`, `.spacing(s)`, `.glow(blur, paint)`, `.gray()` (for letters that move) |
| `c.text_width(text, style)` | how wide the row is |
| `c.write_field(y, top, bottom, color, hint, selected)` | in an input: its text, selection and caret |

## Layers

| | |
|---|---|
| `c.inside(x, y, width, height, paint)` | paints only what lies in this box |
| `c.layer(effect, paint)` | paints something apart, then puts it over the rest with an effect |
| `canvas.effect()` | `.opacity(0.5)`, `.blur(b)`, `.glow(b)`, `.shadow(x, y, blur, paint)`, `.mask(paint)`, `.cut(x, y, width, height, radius)` |
| `c.keep(name, paint)` | paints once and shows the same again from then on, for what is slow. The name has to change when the content does |
| `c.stretch(x, y)` | everything in paths after this is larger by these factors |

## Movement

| | |
|---|---|
| `c.hovering(seconds)`, `c.focusing(seconds)` | from 0 to 1 while the mouse is over the view or the view has the keyboard, and back again |
| `c.is_pressed` | whether the button of the mouse holds it down |
| `c.time` | seconds on the clock of the window, the same as `window.time` in `update` |
| `c.go_on()` | asks for the next picture right after this one. Without it, the window rests |
| `c.changing(change, seconds)` | the same as `hovering` for something of the program. The program stores a `canvas.Change`: `canvas.unchanged()` at the start, and `canvas.changed(last, is_on, window.time)` in `update` |
| `canvas.ease(part)`, `canvas.bezier(x1, y1, x2, y2, part)` | the curves of style sheets |

## Cost

The processor paints, not the graphics card: only so are the pixels the same on every computer. A window at rest costs nothing. While something moves, every picture paints all painted views again, so put what doesn't change into `keep`.

Measured on a Core i5-12400F: showing 170 pictures a second takes about 13 % of one core, whatever is on them, and half of that is the graphics driver. What is painted comes on top: about 1 ms for a gradient over a whole window of 540 × 560 pixels, less than 0.1 ms for a row of text. Soft edges and light are the slowest, so they belong into `keep` wherever they stand still.
