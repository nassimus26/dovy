# Conformance suite

Programs with the behaviour the language specification requires of them.
Every backend and every target must pass all of them (chapter 21).

- `run/NAME.dovy` is run with `dovy run`. Its standard output must equal
  `run/NAME.out`. If `run/NAME.fail` exists, the program must fail instead:
  exit with status 70 and write exactly that text to standard error.
- `errors/NAME.dovy` must not compile. `dovy check` must report exactly
  the diagnostics in `errors/NAME.err`.

Run the suite with `cargo test --test conformance`. After an intended
change, regenerate the expected files with `DOVY_BLESS=1 cargo test --test
conformance` and review the difference.
