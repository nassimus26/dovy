# Dovy package index

This repository is the index of a Dovy registry ([chapter 12.4](https://github.com/nassimus26/dovy/blob/main/spec/12-modules-and-packages.md#the-registry)). It holds no code: each package lives in its own Git repository, and each file here records one published version of one package, at `src/packages/<ab>/<name>/<version>.toml`.

```toml
name = "json"
version = "1.2.0"
repository = "github.com/someone/json"
tag = "v1.2.0"
commit = "9c52799e1b2f4a7d0c3e5b8a6f1d2c4e7a9b0c1d"
checksum = "sha256:6f1e0c2a..."
description = "Fast JSON for Dovy"
keywords = ["json", "parser"]
license = "MIT OR Apache-2.0"
```

## Using it

```sh
dovy search json
dovy add json          # writes json = "1.2" into dovy.toml
```

## Publishing a version

```sh
dovy release 1.2.0 --push   # sets the version, commits, tags v1.2.0 and pushes
dovy publish                # prints the entry and a link that opens the pull request
```

The link opens GitHub's page for a new file with the entry filled in; GitHub forks this repository and opens the pull request for you. `dovy publish --index <clone>` writes the file into a local clone instead.

## What the checks enforce

`tools/index.py check` runs on every pull request, with nothing but Python and Git:

- every entry is well formed and at the path its name and version give;
- a merged entry never changes, except to set `yanked = true`, and is never removed;
- all versions of a package name the same repository, so a name stays with the repository that first published it, and a new name may not differ from an existing one only by `_`;
- the tag exists and points to the recorded commit, its `dovy.toml` has the entry's name and version, and the checksum of its files is the recorded one.

## Yanking

Open a pull request that adds `yanked = true` to the version's file. New resolutions skip it; lock files that hold it keep building.

## The search page

`.github/workflows/pages.yml` publishes `site/index.html` and a generated `packages.json` to GitHub Pages on every merge. In the repository's settings, set Pages to deploy from GitHub Actions.
