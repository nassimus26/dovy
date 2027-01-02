#!/usr/bin/env perl
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
# What script_table.py reads: each character of the scripts complex.dovy
# shapes, with Unicode's Indic_Syllabic_Category, Indic_Positional_Category
# and General_Category as Perl has them:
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
my ($syllabic, $place, $general) = (table("Indic_Syllabic_Category"), table("Indic_Positional_Category"), table("General_Category"));
for my $c (0x900 .. 0xdff, 0xf00 .. 0x109f, 0x1700 .. 0x17ff, 0x1950 .. 0x19df, 0x1a00 .. 0x1aaf, 0x1b00 .. 0x1bff,
    0x1cc0 .. 0x1cff, 0x200c, 0x200d, 0x25cc, 0xa8e0 .. 0xaadf, 0x10d00 .. 0x10d3f, 0x11ac0 .. 0x11aff, 0x11ee0 .. 0x11f5f, 0x16b00 .. 0x16b8f, 0x1e100 .. 0x1e14f) {
    next if $general->($c) eq "Cn";
    printf "%x %s %s %s\n", $c, $syllabic->($c), $place->($c), $general->($c);
}
