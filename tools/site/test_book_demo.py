"""Check the code and output pairing without calling the playground."""
import unittest
from tools.site.book_demo import FENCE


class BookDemoTest(unittest.TestCase):
    def test_only_the_adjacent_listing_owns_output(self):
        chapter = """```dovy
value Earlier(id: Int)
```

A separate program follows.

```dovy title="second.dovy"
fun main() { print(2) }
```

```output
2
```
"""
        self.assertEqual(FENCE.findall(chapter), [
            (' title="second.dovy"', 'fun main() { print(2) }\n', '2\n')
        ])
