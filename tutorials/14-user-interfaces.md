# User interfaces with Dovy-UI

**Level 14 · Advanced.** Build an interface from components and state, test it without a screen, and open it in a window on Linux and Windows.

Dovy-UI is the `ui` package ([chapter 30](../spec/30-user-interfaces.md)). It lays out and draws the interface itself, with its own fonts and design system, so an application looks and behaves the same everywhere, while text input, the clipboard, the keyboard and the screen's scale come from the system. The shells for Linux (X11) and Windows run today; macOS, the web, iOS and Android are next. Everything on this page runs: the documentation's tests build it and run its tests.

## A project that uses Dovy-UI

Make a project and add Dovy-UI to it:

```bash
dovy new hotel
cd hotel && dovy add ui
```

To build against its sources instead, as this page does, clone the Dovy repository next to your project:

```bash
git clone https://github.com/nassimus26/dovy
dovy new hotel
```

and name the `ui` package in the project's `dovy.toml`:

```toml
# file: hotel/dovy.toml
[package]
name = "hotel"
version = "0.1.0"
edition = "2027"

[dependencies]
ui = { path = "../dovy/products/ui/core" }
```

## A component

A component is a function marked `@View`. It describes what to show, and Dovy-UI calls it again when the state it read changes.

```kotlin dovy
// file: hotel/src/main.dovy
import dovy.ui.*
import dovy.fs

@View
fun Counter(start: Int = 0) {
    let count = state(start)
    Row(gap = 8.dp, align = Align.Center) {
        Button("−", enabled = count.value > 0) { count.value -= 1 }
        Text("${count.value}", style = Type.Title)
        Button("+") { count.value += 1 }
    }
}

test "the counter counts, and never below zero" {
    let screen = render(width = 240, height = 80) { Counter() }
    expect(screen.find(byLabel("−"))).toBeDisabled()
    screen.find(byLabel("+")).click()
    screen.find(byLabel("+")).click()
    expect(screen.find(byText("2"))).toFindOne()
    screen.find(byLabel("−")).click()
    expect(screen.find(byText("1"))).toFindOne()
    expect(screen.find(byType<Counter>())).toFindOne()
}

fun main(): Result<Unit> {
    let screen = render(width = 240, height = 80) { Counter(start = 3) }
    fs.writeBytes("counter.png", screen.image().png())?
    print("wrote counter.png")
    return Ok(())
}
```

- `state(start)` keeps a value at this place in the interface; changing `count.value` runs again only the components that read it. There is no virtual tree to diff.
- `Row`, `Column`, `Stack`, `Grid`, `Flow`, `Scroll` and `Split` lay components out, as flexbox and CSS grid do. Lengths are in `dp`, independent of the screen's density.
- `render { }` builds the interface without a window, at the size given. The test finds elements as a user would, by their label or text, and acts on them; `byType<Counter>()` finds a component by its name, checked by the compiler, since every `@View` function is also a type.

```text
hotel$ dovy test
test result: ok. 1 passed, 0 failed; 0.01 s
```

```text
hotel$ dovy run
wrote counter.png
```

`main` draws the counter into an image, the same pixels on every system. A test compares such images with `expect(screen).toMatchGolden("counter.png")`; `dovy test --update-goldens` writes them.

## A form

The standard components cover what applications need: text fields, selects, date pickers, switches, chips, menus, tables, navigation rails, dialogs, tooltips and toasts. Each carries its role and label for screen readers and answers the keys of its platform.

```kotlin dovy
// file: hotel/src/booking.dovy
import dovy.ui.*
import dovy.time.{Date}

internal value Booking(name: String, room: Int, arrival: Date?, breakfast: Bool) {}

internal const ROOMS: List<String> = ["Single", "Double", "Suite"]

@View
internal fun BookingForm(onBook: (Booking) -> Unit) {
    let name = state("")
    let room = state(0)
    let arrival = state<Date?>(null)
    let breakfast = state(false)
    Card(gap = 12.dp, modifier = Modifier.padding(16.dp)) {
        Text("Book a room", style = Type.Title)
        TextField(name, label = "Name", modifier = Modifier.fillWidth())
        Row(gap = 8.dp) {
            Select(room, ROOMS, label = "Room")
            DatePicker(arrival, label = "Arrival")
        }
        Switch(breakfast, label = "Breakfast")
        Button("Book", enabled = not name.value.isEmpty and arrival.value != null) {
            onBook(Booking(name.peek(), room.peek(), arrival.peek(), breakfast.peek()))
        }
    }
}
```

`TextField`, `Select`, `DatePicker` and `Switch` are bound two ways to their state: what the user does writes it, and what the program writes shows. `peek()` reads a state without making the component depend on it, as an action does.

The test drives the form with the pointer and the keys. Its clock and time zone are the test's own, so the calendar opens on the same day on every machine:

```kotlin dovy
// file: hotel/src/booking_test.dovy
import dovy.ui.*
import dovy.time.{Date}

test "a booking needs a name and a day" {
    // Today is 1 January 2026 at noon, in UTC.
    test.clock.advance(12h)
    test.env.set("TZ", "UTC")
    var booked: List<Booking> = []
    let screen = render(width = 440, height = 560) {
        BookingForm { booked.add(it) }
    }
    expect(screen.find(byLabel("Book"))).toBeDisabled()
    screen.find(byLabel("Name")).type("Ada")
    screen.find(byLabel("Room")).click()
    screen.find(byLabel("Suite")).click()
    screen.find(byLabel("Arrival")).click()
    expect(screen.find(byText("January 2026"))).toFindOne()
    screen.press(Key.PageDown)
    screen.press(Key.Enter)
    expect(screen.find(byLabel("Arrival"))).toHaveText("Feb 1, 2026")
    screen.find(byLabel("Breakfast")).click()
    screen.find(byLabel("Book")).click()
    assert(booked == [Booking("Ada", 2, Date(2026, 2, 1), true)])
}
```

```text
hotel$ dovy test
test result: ok. 2 passed, 0 failed; 0.01 s
```

In the calendar the arrows move by a day and a week, Page Up and Page Down by a month, Enter chooses and Escape closes; every day is named by its full date, so `byLabel("Sunday, February 1, 2026")` finds it too.

## In a window

A shell opens the interface in a window of the system and gives it the pointer, the keys, the input method, the clipboard and the screen's scale. Add the shell of your system to `dovy.toml`, `uishell = { version = "0.5", package = "uishelllinux" }` on Linux or `uishell = { version = "0.5", package = "uishellwindows" }` on Windows; both are the package `uishell`, with the same API. Then `main` opens the form:

```kotlin
// hotel/src/main.dovy
import dovy.ui.*
import dovy.ui.shell

fun main(): Result<Unit> {
    uishell.run("Hotel", width = 440, height = 330) {
        BookingForm { print("booked $it") }
    }?
    return Ok(())
}
```

`dovy run` opens the window. The same tests run against it through a driver that sends real input events to the window, as the shell's own tests do (`products/ui/shell-linux/src/shell_test.dovy`).

## Graphics in a window

`Canvas` is a component that draws itself: a function gives a list of shapes, the operations of `Op`, for the box it is given. Rounded rectangles, polygons, text, icons and pictures are there. This window draws a flower and a bar chart, and its controls change them:

![A window with a flower of eight petals, a bar chart, a list of colours and a slider](../site/img/dovy-ui-drawing.png)

```kotlin dovy
// file: hotel/src/drawing.dovy
import dovy.math.{PI}
import dovy.ui.*

const COLOURS: List<String> = ["Tomato", "Orchid", "Gold", "Sky"]

value Day(name: String, sold: Int)

const WEEK: List<Day> =
    [Day("Mon", 12), Day("Tue", 19), Day("Wed", 9), Day("Thu", 24), Day("Fri", 17)]

fun paint(colour: Int): Color = match colour {
    0    -> Color(255, 99, 71, 215)
    1    -> Color(218, 112, 214, 215)
    2    -> Color(240, 180, 20, 215)
    else -> Color(90, 170, 235, 215)
}

// A petal: an ellipse beside the centre, turned by `angle`.
fun petal(x: f64, y: f64, size: f64, angle: f64): List<f32> {
    var points: List<f32> = []
    for i in 0..<32 {
        let t = 2 * PI * f64(i) / 32
        let along = size * (0.58 + 0.42 * t.cos())
        let across = size * 0.17 * t.sin()
        points.add(f32(x + along * angle.cos() - across * angle.sin()))
        points.add(f32(y + along * angle.sin() + across * angle.cos()))
    }
    return points
}

// The petals around the centre, in the middle of `area`.
fun flower(area: Rect, petals: Int, colour: Int): List<Op> {
    let x = f64(area.x + area.w / 2)
    let y = f64(area.y + area.h / 2)
    let size = f64(min(area.w, area.h)) / 2
    var ops: List<Op> = []
    for i in 0..<petals {
        ops.add(Op.Polygon(petal(x, y, size, 2 * PI * f64(i) / f64(petals)), paint(colour)))
    }
    let r = f32(size * 0.24)
    ops.add(Op.Round(Rect(f32(x) - r, f32(y) - r, 2 * r, 2 * r), r, Color(139, 69, 19)))
    return ops
}

// A bar for each day, as tall as what it sold, with its number and name.
fun chart(area: Rect, colour: Int): List<Op> {
    let grey = Color(120, 125, 140)
    let step = area.w / f32(WEEK.count)
    let tallest = f32(WEEK.map { it.sold }.max() ?? 1)
    var ops: List<Op> = []
    for (i, day) in WEEK.indexed() {
        let tall = (area.h - 44) * f32(day.sold) / tallest
        let left = area.x + step * f32(i)
        let top = area.y + area.h - 22 - tall
        ops.add(Op.Round(Rect(left + 6, top, step - 12, tall), 5, paint(colour)))
        let half = if day.sold < 10 then f32(4) else f32(8)
        ops.add(Op.Glyphs(left + step / 2 - half, top - 20, "${day.sold}", 13, grey))
        ops.add(Op.Glyphs(left + step / 2 - 13, area.y + area.h - 18, day.name, 13, grey))
    }
    return ops
}

@View
internal fun Drawing() {
    let petals = state(8.0)
    let colour = state(0)
    Column(gap = 16.dp, modifier = Modifier.padding(20.dp) + Modifier.fill()) {
        Text("Draw in a window", style = Type.Title)
        Row(gap = 16.dp, align = Align.Center) {
            Select(colour, COLOURS, label = "Colour")
            Slider(
                petals,
                label = "Petals",
                min = 3,
                max = 24,
                step = 1,
                modifier = Modifier.width(180.dp),
            )
            Text("${Int(petals.value)} petals")
        }
        Row(gap = 16.dp, modifier = Modifier.fill()) {
            Card(modifier = Modifier.weight(1)) {
                let (n, c) = (Int(petals.value), colour.value)
                Canvas(
                    "A flower with $n petals",
                    { area -> flower(area.bounds, n, c) },
                    modifier = Modifier.fillWidth() + Modifier.height(240.dp),
                )
            }
            Card(modifier = Modifier.weight(1)) {
                let c = colour.value
                Canvas(
                    "Flowers sold each day",
                    { area -> chart(area.bounds, c) },
                    modifier = Modifier.fillWidth() + Modifier.height(240.dp),
                )
            }
        }
    }
}
```

- A `Canvas` has no size of its own: its modifier gives one, here the width of its card and 240 dp.
- `petals` and `colour` are states. Moving the slider runs again the card that reads `petals.value`, and only what changed is drawn.
- The first argument of a `Canvas` is what a screen reader says, and what a test finds: `screen.find(byLabel("A flower with 8 petals"))`.

Open it with the `main` above and `Drawing()` in place of `BookingForm`. Two smaller drawings run in your browser on the [home page](https://dovy.cc/index.html#tab=ui), where you can edit their code. The project is [products/ui/examples/drawing](../products/ui/examples/drawing).

## Where next

- The Dovy-UI guides, from components and state to focus, layout, styling and testing: [products/ui/docs](../products/ui/docs/README.md).
- A complete application, a task board with a menu, a table, avatars and tooltips: [products/ui/examples/tasks](../products/ui/examples/tasks/README.md).
- What is done and what is next: [products/ui/docs/status.md](../products/ui/docs/status.md).

Previous: [Artificial intelligence](13-artificial-intelligence.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
