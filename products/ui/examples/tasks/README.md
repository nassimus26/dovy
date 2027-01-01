# Tasks: a Dovy-UI example

A small task tracker built from Dovy-UI's standard components: a sortable
`DataTable`, a form with `TextField`, `Select` and `Switch`, a `MenuButton`
with items and a divider, tooltips, toasts, a `Card`, a `Badge`, an `Avatar`
and an `Icon`.

```sh
dovy run     # opens the window (Linux, X11)
dovy test    # drives it as a person would, without a screen
```

On Windows, point `uishell` in `dovy.toml` at `../../shell-windows`: the
shells share one API, so the code does not change.

![The task board](goldens/board.png)

`goldens/board.png` is drawn by the reference rasterizer in `dovy test`;
the window on screen shows the same pixels.
