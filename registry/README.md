# The Dovy registry

The registry has no server ([chapter 12.4](../spec/12-modules-and-packages.md#the-registry)). Its index is a Git repository, [`github.com/nassimus26/dovy-index`](https://github.com/nassimus26/dovy-index), that `dovy` reads with its built-in Git client and that packages are added to by pull request.

`index-template/` is that repository's starting content: its README, the checks every pull request runs (`tools/index.py check`), and the search page GitHub Pages serves (`site/index.html` with a generated `packages.json`). To start an index, public or private, copy it into a new repository with a `main` branch, turn on GitHub Pages from Actions, and point `dovy` at it: the default registry through `DOVY_REGISTRY`, or another one by name under `[registries]` in `~/.dovy/config.toml` or `dovy.toml`.
