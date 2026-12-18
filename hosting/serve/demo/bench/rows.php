<?php
// Benchmark page: a table of 2,000 rows.
echo "<!doctype html><title>Rows</title><table>\n";
$total = 0;
for ($i = 0; $i < 2000; $i++) {
    $price = ($i * 37) % 1000;
    $total += $price;
    echo "<tr><td>" . $i . "</td><td>Item " . htmlspecialchars("n°$i") . "</td><td>" . $price . "</td></tr>\n";
}
echo "</table><p>Total " . $total . "</p>\n";
