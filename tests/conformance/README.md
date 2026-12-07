# Conformance suite

Programs with the behaviour the language specification requires of them.
Every backend and every target must pass all of them (chapter 21).

- `run/NAME.dovy` is run with `dovy run`. Its standard output must equal
  `run/NAME.out`. If `run/NAME.fail` exists, the program must fail instead:
  exit with status 70 and write exactly that text to standard error.
  Programs run with `DOVY_CHECK_LEAKS=1`, so one that ends normally must
  have freed every heap block it made. If `run/NAME.in` exists, it is the
  program's standard input; otherwise the input is empty.
- `errors/NAME.dovy` must not compile. `dovy check` must report exactly
  the diagnostics in `errors/NAME.err`.

Run the suite with `cargo test --test conformance`. After an intended
change, regenerate the expected files with `DOVY_BLESS=1 cargo test --test
conformance` and review the difference.
