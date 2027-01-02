# Getting started

A first Dovy-UI window, on macOS, Windows and Linux, with Dovy 0.5.2 or later.

## A window

```sh
dovy new window
cd window
dovy add ui
```

Add the package that opens the window on your system. `--name uishell` gives it one name, so the program is the same everywhere:

| System | Command |
|---|---|
| macOS (Apple silicon) | `dovy add uishellmac --name uishell` |
| Windows | `dovy add uishellwindows --name uishell` |
| Linux | `dovy add uishelllinux --name uishell` |

On Ubuntu or Debian, install the system's window libraries too: `sudo apt install libx11-dev libxi-dev libxtst-dev libwayland-dev libxkbcommon-dev`.

`src/main.dovy`:

```kotlin
import dovy.ui.*
import dovy.ui.shell

@View
fun Greeter() {
    let name = state("")
    let city = state("")
    let message = state("Fill in the boxes, then press the button.")
    let sky = Color(205, 228, 250)

    Column(modifier = Modifier.fill() + Modifier.background(sky) + Modifier.padding(28.dp)) {
        Card(padding = 24.dp, gap = 16.dp, elevated = true, modifier = Modifier.fillWidth()) {
            Text("Say hello", style = Type.Title)
            TextField(name, label = "Your name", modifier = Modifier.fillWidth())
            TextField(city, label = "Your city", modifier = Modifier.fillWidth())
            Button("Greet me", enabled = name.value != "", role = ButtonRole.Default) {
                message.value = "Hello, ${name.value} from ${city.value}!"
            }
            Text(message.value)
        }
    }
}

fun main(): Result<Unit> {
    uishell.run("My first window", width = 440, height = 340) { Greeter() }?
    return Ok(())
}
```

```sh
dovy run               # opens the window
dovy build --release   # a native application
```

- `@View` marks a function that describes a part of the window.
- `state("")` is a value the window watches: when it changes, what shows it is drawn again.
- `uishell.run` opens the window and returns when it is closed.

## Next

- [Components and state](components-and-state.md): how state, effects and lists work.
- [Layout](layout.md): one interface from a phone to a desktop.
- The [Dovy-UI tutorial](../../../tutorials/14-user-interfaces.md) walks through a first application.


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
