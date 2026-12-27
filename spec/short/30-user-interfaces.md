# 30. Short versions

## Intro

Dovy-UI is the package for applications with windows. You write the interface once, for the desktop, the phone and the web, and it adapts to the size of the screen.

This chapter is the full design. To start, read [the guide](../docs/19-user-interfaces.md), which says what works on each system today.

## 30.1

- One interface, the same on every system.
- The menus, the keyboard and the file dialogs stay those of the system.
- When a value changes, only what shows it is drawn again.

## 30.2

A component is a function marked `@View`. When its state changes, what it shows changes too:

{example}

`onAppear` and `task` start some work with the component, which stops when the component leaves the screen.

## Identity

In a loop, give each element a key, such as its id. It keeps its state and its focus when the list changes.

## How a change updates the interface

Only the smallest part that read the value runs again. The rest of the screen is not touched.

## Components as types

Each `@View` function is also a type, so you can find a component on the screen: `byType<Row>()`.

## 30.3

Dovy-UI draws everything itself: it measures and places the components, then draws them on the GPU.

## 30.4

A component adapts to the space it is given, not to the screen. So it works in a phone as in a side panel:

{example}

## 30.5

Colors, text sizes and spacing come from a `Theme`. Change the theme, and the whole application changes. Light and dark follow the system.

## 30.6

macOS, Windows, Linux, iOS, Android and the web, each with its own keyboard input and its tools for people who cannot see the screen.

## 30.7

On the web, the application is compiled to WebAssembly. With `--prerender`, the first page is ready before the program is loaded, and search engines can read it.

## 30.8

- `dovy run --watch` shows your changes in the running application.
- `@Preview` shows a component in your editor.
- The inspector shows the tree, the state and the size of each component.

## 30.9

The Tab key follows the order of your code, always. `FocusGroup` makes several components count as one, and the arrow keys move inside it:

{example}

## 30.10

Find any element of the window and act on it, in one line:

| You want | Write |
|---|---|
| Find by name | `ui.find(byId("save"))` |
| Find by kind | `ui.find(byRole(Role.Input))` |
| Find by text | `ui.find(byText("Sign in"))` |

## 30.11

Three ideas are enough to build an application: components, state and modifiers. The table shows how Dovy-UI avoids the usual difficulties of other toolkits.

## 30.12

There are two kinds of tests, written in the same way: one for a component, one for the whole application.

## Component tests

The component runs without a window, in a few milliseconds:

{example}

## Application tests

`launch()` starts the real application, and the test uses it as a person would:

{example}

Each action waits until its target is on the screen, so you never write a pause.

## What is taken from Flutter's test APIs

If you know Flutter's tests, you will find the same tools here, under close names.

## 30.13

The interface is kept in one compact tree. When a screen closes, its memory is freed at once.

## 30.14

Dovy-UI uses the other parts of Dovy: the WebAssembly target, the GPU support, the text packages and the fibers.
