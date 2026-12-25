import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# The second half of the "SQL checks at compile time" scene (the owner's request of 26 December 2026): a query with
# a misspelt column, which the editor underlines before anything is compiled. The first half of the scene is the
# original footage and stays as it is. What was run: a project with `migrations/0001_create.sql` and this query;
# `dovy check` and the language server (`dovy lsp`, what the editor plugins show) both report
# "the table `orders` has no column `custmer`; did you mean `customer`?" on the word `custmer` of the query.
# The language server reports it from Dovy 0.5.2 on (before, only the build did): publish with that release.
lines = {
 "sql-a": "Misspell a column, and your editor underlines it in the query, before you even compile. It names the table, and suggests the fix.",
 "sql-m": "Misspell a column, and your editor underlines it, before you even compile.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
