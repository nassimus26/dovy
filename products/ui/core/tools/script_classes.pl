# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Prints the Indic categories Unicode gives each character, for
# script_table.py: perl script_classes.pl > classes.txt

use Unicode::UCD qw(prop_invmap); 
use utf8;
for my $r ([0x900,0xD7F],[0x1000,0x109F],[0x1780,0x17FF],[0x1CD0,0x1CFF],[0xA8E0,0xA8FF],[0xA9E0,0xA9FF],[0xAA60,0xAA7F],[0x200C,0x200D],[0x25CC,0x25CC]) {
 for my $c ($r->[0]..$r->[1]) { my $h=chr $c; next unless $h=~/\p{Assigned}/;
  my ($s,$p)=('Other','NA');
  for my $k (qw(Avagraha Bindu Brahmi_Joining_Number Cantillation_Mark Consonant Consonant_Dead Consonant_Final Consonant_Head_Letter Consonant_Initial_Postfixed Consonant_Killer Consonant_Medial Consonant_Placeholder Consonant_Preceding_Repha Consonant_Prefixed Consonant_Subjoined Consonant_Succeeding_Repha Consonant_With_Stacker Gemination_Mark Invisible_Stacker Joiner Modifying_Letter Non_Joiner Nukta Number Number_Joiner Pure_Killer Register_Shifter Syllable_Modifier Tone_Letter Tone_Mark Virama Visarga Vowel Vowel_Dependent Vowel_Independent)) { if (eval "\$h=~/\\p{InSC=$k}/") {$s=$k;last} }
  for my $k (qw(Left Top Bottom Right Bottom_And_Right Left_And_Right Top_And_Bottom Top_And_Bottom_And_Left Top_And_Bottom_And_Right Top_And_Left Top_And_Left_And_Right Top_And_Right Overstruck Visual_Order_Left)) { if (eval "\$h=~/\\p{InPC=$k}/") {$p=$k;last} }
  printf "%04X %s %s\n",$c,$s,$p; } }
