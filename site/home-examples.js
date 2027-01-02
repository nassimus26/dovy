// The examples of the home page's code block (common.js shows them).
// Each runs the same compiled (`dovy run`) and as a script on dovy.cc;
// the output is what `dovy run` prints.
window.DOVY_HOME_EXAMPLES = [
 {
  "name": "Shapes and tasks",
  "code": "enum Shape {\n    Circle(r: f64)\n    Rect(w: f64, h: f64)\n}\n\nfun area(s: Shape): f64 = match s {     // exhaustive\n    Circle(r) -> 3.14159 * r * r\n    Rect(w, h) -> w * h\n}\n\nfun load(name: String): Shape {     // may block: no `async fun` needed\n    sleep(50ms)\n    return if name == \"wheel\" { Shape.Circle(1.0) } else { Shape.Rect(2.0, 3.0) }\n}\n\nfun main() {\n    let wheel = async { load(\"wheel\") }   // wheel and door load at once\n    let door  = async { load(\"door\") }\n    let shapes = [await wheel, await door]\n    let total = shapes.parMap { area(it) }.sum()\n    print(\"${shapes.count} shapes, total area ${total}\")\n}",
  "output": "2 shapes, total area 9.14159"
 },
 {
  "name": "Conditions the compiler proves",
  "code": "type Port = Int where it in 1..65535\ntype NonEmpty<T> = List<T> where it.count > 0\n\nfun average(xs: NonEmpty<Int>): Int = xs.sum() / xs.count\n\nfun take(n: Int, stock: Int): Int\n    requires 0 <= n and n <= stock\n    ensures result == stock - n\n{\n    return stock - n\n}\n\nfun connect(port: Port): String = \"listening on $port\"\n\nfun main() {\n    let typed = \"70000\".toInt() ?? 0\n    if typed is Port {\n        print(connect(typed))   // proved by the `if`\n    } else {\n        print(\"$typed is not a port\")\n    }\n    print(connect(8080))        // proved while compiling\n    print(average([12, 15, 18]))\n    print(take(2, stock = 5))\n}",
  "output": "70000 is not a port\nlistening on 8080\n15\n3"
 },
 {
  "name": "Values are copied",
  "code": "value Point(x: Int, y: Int)\n\nfun main() {\n    let a = Point(1, 2)\n    var b = a                  // values are copied\n    b = b.copy(y = 5)\n    print(\"a = $a\")\n    print(\"b = $b\")\n    print(\"same? ${a == b}\")\n}",
  "output": "a = Point(x=1, y=2)\nb = Point(x=1, y=5)\nsame? false"
 },
 {
  "name": "Null safety",
  "code": "fun greet(name: String?): String {\n    let n = name ?? return \"Hello, stranger\"   // null must be handled\n    return \"Hello, ${n.upper()}\"\n}\n\nfun main() {\n    print(greet(\"ada\"))\n    print(greet(null))\n    let ages = [\"Ada\": 36, \"Alan\": 41]\n    print(\"Grace is ${ages[\"Grace\"] ?? 0}\")\n}",
  "output": "Hello, ADA\nHello, stranger\nGrace is 0"
 },
 {
  "name": "Errors as values",
  "code": "fun parsePort(text: String): Result<Int, String> {\n    let n = text.toInt() ?? return Err(\"not a number: $text\")\n    if n < 1 or n > 65535 {\n        return Err(\"out of range: $n\")\n    }\n    return Ok(n)\n}\n\nfun main() {\n    for t in [\"8080\", \"http\", \"99999\"] {\n        match parsePort(t) {     // no exceptions: errors are values\n            Ok(p)  -> print(\"port $p\")\n            Err(e) -> print(\"error: $e\")\n        }\n    }\n}",
  "output": "port 8080\nerror: not a number: http\nerror: out of range: 99999"
 },
 {
  "name": "Word count",
  "code": "fun main() {\n    let text = \"the quick brown fox jumps over the lazy dog the end\"\n    var counts: Map<String, Int> = [:]\n    for w in text.split(\" \") {\n        counts[w] = (counts[w] ?? 0) + 1\n    }\n    for (word, n) in counts {\n        if n > 1 {\n            print(\"$word: $n\")\n        }\n    }\n    print(text.split(\" \").filter { it.byteCount > 4 }.map { it.upper() })\n}",
  "output": "the: 3\n[QUICK, BROWN, JUMPS]"
 },
 {
  "name": "FizzBuzz with match",
  "code": "fun label(n: Int): String = match {\n    n % 15 == 0 -> \"FizzBuzz\"\n    n % 3 == 0  -> \"Fizz\"\n    n % 5 == 0  -> \"Buzz\"\n    else        -> \"$n\"\n}\n\nfun main() {\n    print((1..15).toList().map { label(it) }.join(\" \"))\n}",
  "output": "1 2 Fizz 4 Buzz Fizz 7 8 Fizz Buzz 11 Fizz 13 14 FizzBuzz"
 },
 {
  "name": "Prime sieve",
  "code": "fun primes(limit: Int): List<Int> {\n    var sieve: List<Bool> = []\n    for i in 0..limit {\n        sieve.add(i >= 2)\n    }\n    for i in 2..limit {\n        if sieve[i] {\n            var j = i * i\n            while j <= limit {\n                sieve[j] = false\n                j += i\n            }\n        }\n    }\n    return (0..limit).toList().filter { sieve[it] }\n}\n\nfun main() {\n    let ps = primes(100)\n    print(\"${ps.count} primes below 100, the last is ${ps.last}\")\n}",
  "output": "25 primes below 100, the last is 97"
 },
 {
  "name": "Recursion",
  "code": "fun fib(n: Int): Int = if n < 2 then n else fib(n - 1) + fib(n - 2)\n\nfun main() {\n    for n in [5, 10, 15, 20] {\n        print(\"fib($n) = ${fib(n)}\")\n    }\n}",
  "output": "fib(5) = 5\nfib(10) = 55\nfib(15) = 610\nfib(20) = 6765"
 },
 {
  "name": "Enums: a calculator",
  "code": "enum Token {\n    Num(n: Int)\n    Plus\n    Times\n}\n\nfun eval(tokens: List<Token>): Int {\n    var total = 0\n    var product = 1\n    for t in tokens {\n        match t {\n            Num(v) -> {\n                product = product * v\n            }\n            Plus   -> {\n                total += product\n                product = 1\n            }\n            Times  -> {}\n        }\n    }\n    return total + product\n}\n\nfun main() {\n    // 2 * 3 + 4 * 5\n    let expr = [Token.Num(2), Token.Times, Token.Num(3), Token.Plus, Token.Num(4), Token.Times, Token.Num(5)]\n    print(eval(expr))\n}",
  "output": "26"
 },
 {
  "name": "Work in parallel",
  "code": "fun fetchPrice(item: String): Int {\n    sleep(20ms)                          // stands for a slow call\n    return item.byteCount * 10\n}\n\nfun main() {\n    let items = [\"apple\", \"kiwi\", \"banana\"]\n    let prices = items.parMap { fetchPrice(it) }\n    let total = async { prices.sum() }\n    print(\"prices $prices, total ${await total}\")\n}",
  "output": "prices [50, 40, 60], total 150"
 }
];
