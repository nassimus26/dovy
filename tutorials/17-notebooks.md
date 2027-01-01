# Notebooks

**Level 17 · Intermediate.** Dovy in Jupyter: cells that run once, values, open files and running tasks that stay between them, and code you change as you go.

A notebook is where data is looked at before a program exists: load it once, then try one idea after another. Dovy's kernel compiles each cell to machine code and runs it in one process that stays for the whole session, so a cell sees everything the cells before it made, and only the new cell runs.

## Install the kernel

The kernel needs Jupyter and its `ipykernel` package, then one command registers Dovy with it:

```bash
pip install jupyterlab ipykernel
dovy jupyter install
jupyter lab
```

Choose **Dovy** when you create a notebook. In a virtual environment, `dovy jupyter install --prefix .venv` registers it there. VS Code finds the kernel too.

## Values stay

A cell is a few lines of Dovy, with no `main`:

```kotlin dovy
let readings = [12.5, 14.0, 13.2, 19.8, 15.1]
var limit = 15.0
```

The next cell uses them. When a cell ends with an expression, its value is shown under it:

```kotlin dovy
readings.filter { r -> r > limit }
```

```text
[19.8, 15.1]
```

A `var` is the same variable in every cell, and in every closure that uses it:

```kotlin dovy
let over: () -> Int = { readings.filter { r -> r > limit }.count }
limit = 13.0
over()
```

```text
4
```

## Each cell runs once

Reading a large file, asking a server or training a model happens when its cell runs, and not again. This cell stands for such work; the ones after it use what it made:

```kotlin dovy
print("reading a large file...")
sleep(200ms)
let words = "the quick brown fox jumps over the lazy dog".split(" ")
```

```text
reading a large file...
```

```kotlin dovy
words.filter { w -> w.byteCount == 5 }
```

```text
[quick, brown, jumps]
```

A resource opened with `use` in a cell stays open too, until its name is bound again or the kernel stops.

## Change a function as you go

Declare a function or a type again and the cells after it use the new one:

```kotlin dovy
fun score(word: String): Int = word.byteCount
score("quick")
```

```text
5
```

```kotlin dovy
fun score(word: String): Int = word.byteCount * 10
score("quick")
```

```text
50
```

A value whose type is declared again is let go, since it was made with the old one: make it again from the new type.

## A mistake costs nothing

A cell that does not compile, or fails while it runs, shows why, and the names it would have bound are not kept. Everything from the earlier cells is still there:

```kotlin dovy
let sixth = readings[5]
```

```text
index out of range
```

```kotlin dovy
readings.count
```

```text
5
```

## Work that goes on between cells

A task started in `TaskScope.root` belongs to the session, not to its cell. It keeps running while you write the next one:

```kotlin dovy
import dovy.sync.{Atomic}

let samples = Atomic(0)
TaskScope.root.spawn {
    while true {
        samples.update { n -> n + 1 }
        sleep(5ms)
    }
}
```

```kotlin dovy
let before = samples.load()
sleep(100ms)
samples.load() > before
```

```text
true
```

What such a task prints between cells appears under the last cell that ran.

## Show more than text

Figures from `python.matplotlib` are drawn under the cell, and pandas and Polars frames are shown as tables. A type of your own is shown your way when it implements `jupyter.Rich`:

```kotlin dovy
import dovy.jupyter

class Bar(pub let share: f64) : jupyter.Rich {
    pub fun richDisplay() {
        let width = Int(share * 200.0)
        jupyter.html("<div style='width:${width}px;height:1em;background:#e5484d'></div>")
    }
}
Bar(0.6)
```

While you write, Tab completes names and members, and Shift-Tab shows a signature or the type of a value, from the same language server as your editor.

## Stop and start again

**Interrupt** stops the cell that is running at its next wait and keeps the session. A cell that computes without ever waiting cannot stop that way: the kernel then ends the process, says so, and you run the cells again. **Restart** begins a new session with nothing in it.

On macOS and on Linux with glibc the session is one process, as described here. On Windows, and on Linux with musl, the kernel keeps the values by running the earlier cells again before the new one, with their output hidden, so keep cells there free of effects you do not want repeated.

## From notebook to program

What you settled on in the notebook becomes a program by putting it in `main`:

```kotlin dovy
fun score(word: String): Int = word.byteCount * 10

fun main() {
    let words = "the quick brown fox jumps over the lazy dog".split(" ")
    let short = words.filter { w -> w.byteCount == 5 }
    for w in short {
        print("$w: ${score(w)}")
    }
}
```

```text
quick: 50
brown: 50
jumps: 50
```

The [data science libraries guide](../docs/23-data-science-libraries.md) lists what a notebook can use: dataframes, plots, SciPy, gradient boosting, Hugging Face, ONNX and OpenCV, each typed.
