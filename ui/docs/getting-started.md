# Getting started

How a first Dovy-UI application will be written, run and built for each platform.

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../spec/30-user-interfaces.md)) and not built yet. The examples on this page show the toolkit as it is designed; they do not compile yet.

## A window

```sh
dovy new counter
cd counter
```

`src/main.dovy`:

```kotlin dovy preview
import ui.*

@View
fun Counter(start: Int = 0) {
    let count = state(start)
    Row(gap = 8.dp, align = Align.Center) {
        Button("−", enabled = count.value > 0) { count.value -= 1 }
        Text("${count.value}", style = Type.title)
        Button("+") { count.value += 1 }
    }
}

fun main() = ui.run(Window("Counter") { Counter() })
```

```sh
dovy run                                   # a native window on this machine
dovy build --release                       # a native application
dovy build --release --target wasm32-web   # the same application for the web
```

During `dovy run`, saving a file reloads the changed component functions into the running window and keeps its state ([Testing and tools](testing-and-tools.md)).

## A form

A form with validation, derived state and a submit that runs on a fiber:

```kotlin dovy preview
@View
fun SignUpForm(api: Accounts) {
    let email = state("")
    let password = state("")
    let sending = state(false)
    let error = state<String?>(null)
    let valid = derived { validation.isEmail(email.value) and password.value.charCount() >= 12 }

    Column(gap = 12.dp, padding = 24.dp) {
        TextField("Email", email, keyboard = Keyboard.Email)
        SecureField("Password", password, hint = "At least 12 characters")
        if error.value != null {
            Text(error.value ?? "", style = Type.body, color = Tokens.error)
        }
        Button("Create account", enabled = valid.value and not sending.value) {
            sending.value = true
            task {                                    // cancelled if the form closes
                match api.signUp(email.value, password.value) {
                    Ok(_) -> navigate(Route.Welcome)
                    Err(e) -> error.value = e.message
                }
                sending.value = false
            }
        }
    }
}
```

## Next

- [Components and state](components-and-state.md): how state, effects and lists work.
- [Layout](layout.md): one interface from a phone to a desktop.
- The [Dovy-UI tutorial](../../tutorials/14-user-interfaces.md) walks through a first application.


---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
