# The web

On the web, a Dovy-UI application compiles to WebAssembly and draws into a canvas with the same renderer as every other platform. A semantic DOM layer keeps it accessible, findable and indexable.

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../../spec/30-user-interfaces.md)) and not built yet. The examples on this page show the toolkit as it is designed; they do not compile yet.

## How it runs

The `wasm32-web` target compiles the application to WebAssembly; the renderer draws into a `<canvas>` with WebGPU, or WebGL 2 where WebGPU is missing.

## The semantic DOM layer

A canvas alone is invisible to assistive technology, to the browser's find and to text input. Dovy-UI keeps a tree of transparent, positioned HTML elements over it, mirroring the semantics of what is on screen (roles, labels, links, headings), so screen readers, browser find, links that open in a new tab and keyboard navigation work. Real `<input>` and `<textarea>` elements sit under focused text fields, so input methods, autofill, spell checking and the mobile keyboard behave natively. Text in the semantic layer is selectable and copyable.

## Prerendering

```sh
dovy build --target wasm32-web --prerender
```

runs the components at build time (or on the server, from the same code) and emits static HTML of the first frame, for search engines and a fast first paint. The application takes it over when its WebAssembly has loaded.

## Why WebAssembly and Dovy's own renderer

| Option | For | Against |
|---|---|---|
| Compile Dovy to JavaScript and render with DOM elements and CSS | Smallest download; native browser text, selection and accessibility | A second compiler backend with different semantics; layout and text by the browser differ from the other platforms |
| WebAssembly, rendering through DOM elements from Dovy's layout | Native text and accessibility | Every frame crosses into JavaScript to move elements; text measured by the browser still differs |
| **WebAssembly, Dovy's own GPU renderer, plus a semantic DOM layer** | The same code, layout, text and pixels as every other platform; native performance; one renderer to test | A larger first download, held under 1.5 MB; accessibility, find and indexing need the DOM layer and prerendering, which the design includes |

The third gives the one property the others cannot: the same interface on every platform, tested once.


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
