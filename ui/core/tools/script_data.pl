#!/usr/bin/env perl
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
# What script_table.py reads: each character of the scripts complex.dovy
# shapes, with Unicode's Indic_Syllabic_Category and Indic_Positional_Category
# as Perl has them:
#   perl tools/script_data.pl > data.txt && python3 tools/script_table.py data.txt
use strict; use warnings; use Unicode::UCD qw(prop_invmap);
sub table {
    my ($from, $to) = prop_invmap($_[0]);
    return sub {
        my ($a, $b) = (0, $#$from);
        while ($a < $b) { my $k = int(($a + $b + 1) / 2); if ($from->[$k] <= $_[0]) { $a = $k } else { $b = $k - 1 } }
        return $to->[$a];
    };
}
my ($syllabic, $place) = (table("Indic_Syllabic_Category"), table("Indic_Positional_Category"));
for my $c (0x900 .. 0xdff, 0xf00 .. 0x109f, 0x1780 .. 0x17ff, 0x1cd0 .. 0x1cff, 0x200c, 0x200d, 0x25cc, 0xa8e0 .. 0xa8ff, 0xa9e0 .. 0xa9ff, 0xaa60 .. 0xaa7f) {
    printf "%x %s %s\n", $c, $syllabic->($c), $place->($c);
}
