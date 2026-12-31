# The standard library beside known libraries

`BigInt`, Zstandard, YAML and XML, each measured beside libraries that do the same work: Go's `math/big`, libzstd, libyaml and `gopkg.in/yaml.v3`, libxml2 and Go's `encoding/xml`. Every program makes the same input, prints one line for each operation (`operation size nanoseconds check`) and gives the same check as the others, or the run stops.

```text
bench/library/run.py --dovy target/release/dovy                      all four
bench/library/run.py --dovy NEW --before OLD --only-dovy bigint      two compilers in turns
```

The programs take turns, nine rounds after one that is not counted, and the figure is the median. Everything is built for x86-64-v3. It needs Go, clang and the headers of libzstd, libyaml and libxml2.

What to read with care:

- `zstd`: Dovy's functions, like libzstd's `write` and `read` here, make what they need for each frame. `write_kept` and `read_kept` keep libzstd's context from frame to frame, which Dovy has no way to ask for.
- `yaml`: libyaml and yaml.v3 read all of YAML (anchors, tags, several documents). Dovy's reader reads the part that configuration and data files use, and looks for keys given twice, which libyaml leaves to the program.
- `xml`: libxml2 reads namespaces, DTDs and other encodings too, and Go's decoder namespaces.
