#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes ../src/scripts.dovy: what each character of the Indic scripts, Khmer,
Myanmar, Sinhala, Tibetan and South-East Asia is to the shaper (complex.dovy), from Unicode's
Indic_Syllabic_Category, Indic_Positional_Category and General_Category
(script_data.pl writes them), with the exceptions OpenType's script specifications ask for."""
import os, sys, textwrap
CATS = dict(X=0,C=1,V=2,N=3,H=4,ZWNJ=5,ZWJ=6,M=7,SM=8,A=9,PLACEHOLDER=10,DOTTEDCIRCLE=11,RS=12,MPst=13,Repha=14,Ra=15,CM=16,Symbol=17,CS=18,
  VAbv=20,VBlw=21,VPre=22,VPst=23,Robatic=25,Xgroup=26,Ygroup=27,As=32,MH=35,MR=36,MW=37,MY=38,PT=39,VS=40,ML=41,SMPst=57)
POS = dict(START=0,RA_TO_BECOME_REPH=1,PRE_M=2,PRE_C=3,BASE_C=4,AFTER_MAIN=5,ABOVE_C=6,BEFORE_SUB=7,BELOW_C=8,AFTER_SUB=9,BEFORE_POST=10,POST_C=11,AFTER_POST=12,SMVD=13,END=14)
SYL = {'Avagraha':'Symbol','Bindu':'SM','Brahmi_Joining_Number':'PLACEHOLDER','Cantillation_Mark':'A','Consonant':'C','Consonant_Dead':'C','Consonant_Final':'CM',
  'Consonant_Head_Letter':'C','Consonant_Initial_Postfixed':'C','Consonant_Killer':'M','Consonant_Medial':'CM','Consonant_Placeholder':'PLACEHOLDER',
  'Consonant_Preceding_Repha':'Repha','Consonant_Prefixed':'X','Consonant_Subjoined':'CM','Consonant_Succeeding_Repha':'CM','Consonant_With_Stacker':'CS',
  'Gemination_Mark':'SM','Invisible_Stacker':'H','Joiner':'ZWJ','Modifying_Letter':'X','Non_Joiner':'ZWNJ','Nukta':'N','Number':'PLACEHOLDER',
  'Number_Joiner':'PLACEHOLDER','Pure_Killer':'M','Register_Shifter':'RS','Syllable_Modifier':'SM','Tone_Letter':'X','Tone_Mark':'N','Virama':'H','Visarga':'SM',
  'Vowel':'V','Vowel_Dependent':'M','Vowel_Independent':'V','Other':'X'}
PLACE = {'NA':'END','Left':'PRE_C','Top':'ABOVE_C','Bottom':'BELOW_C','Right':'POST_C','Bottom_And_Right':'POST_C','Left_And_Right':'POST_C','Top_And_Bottom':'BELOW_C',
  'Top_And_Bottom_And_Left':'BELOW_C','Top_And_Bottom_And_Right':'POST_C','Top_And_Left':'ABOVE_C','Top_And_Left_And_Right':'POST_C','Top_And_Right':'POST_C',
  'Overstruck':'AFTER_MAIN','Visual_Order_Left':'PRE_M'}
OVER = {0x0953:'SM',0x0954:'SM',0x0A40:'MPst',0x0A72:'C',0x0A73:'C',0x1CF5:'C',0x1CF6:'C',0x0A51:'M',0x0AFB:'N',0x0AFC:'N',0x0AFD:'N',0x0AFE:'N',0x0AFF:'N',0x0B55:'N',
  0x09FC:'PLACEHOLDER',0x0C80:'PLACEHOLDER',0x0D04:'PLACEHOLDER',0x25CC:'DOTTEDCIRCLE',0x1CED:'A',
  0x179A:'Ra',0x17CC:'Robatic',0x17C9:'Robatic',0x17CA:'Robatic',0x17C6:'Xgroup',0x17CB:'Xgroup',0x17CD:'Xgroup',0x17CE:'Xgroup',0x17CF:'Xgroup',0x17D0:'Xgroup',0x17D1:'Xgroup',
  0x17C7:'Ygroup',0x17C8:'Ygroup',0x17DD:'Ygroup',0x17D3:'Ygroup',0x17D9:'PLACEHOLDER',
  0x104E:'C',0x1004:'Ra',0x101B:'Ra',0x105A:'Ra',0x1032:'A',0x1036:'A',0x103A:'As',0x103B:'MY',0x103C:'MR',0x103D:'MW',0x1082:'MW',0x103E:'MH',0x105E:'MY',0x105F:'MY',0x1060:'ML',
  0x1063:'PT',0x1064:'PT',0x1069:'PT',0x106A:'PT',0x106B:'PT',0x106C:'PT',0x106D:'PT',0xAA7B:'PT',0x1038:'SMPst',0x1037:'N',
  0x1087:'SMPst',0x1088:'SMPst',0x1089:'SMPst',0x108A:'SMPst',0x108B:'SMPst',0x108C:'SMPst',0x108D:'SMPst',0x108F:'SMPst',0x109A:'SMPst',0x109B:'SMPst',0x109C:'SMPst',
  0xAA74:'C',0xAA75:'C',0xAA76:'C'}
for c in (0x0930,0x09B0,0x09F0,0x0A30,0x0AB0,0x0B30,0x0BB0,0x0C30,0x0CB0,0x0D30): OVER[c]='Ra'
for c in range(0x1CE2,0x1CE9): OVER[c]='A'
for c in list(range(0xA8F2,0xA8F8))+list(range(0x1CE9,0x1CED))+list(range(0x1CEE,0x1CF2)): OVER[c]='Symbol'
BLOCKS = ['Devanagari','Bengali','Gurmukhi','Gujarati','Oriya','Tamil','Telugu','Kannada','Malayalam']
RIGHT = dict(Devanagari='AFTER_SUB')
TOP = dict(Gurmukhi='AFTER_POST',Oriya='AFTER_MAIN',Telugu='BEFORE_SUB',Kannada='BEFORE_SUB')
BOTTOM = dict(Gurmukhi='AFTER_POST',Gujarati='AFTER_POST',Tamil='AFTER_POST',Telugu='BEFORE_SUB',Kannada='BEFORE_SUB',Malayalam='AFTER_POST')
# Sinhala and Tibetan, which the Universal Shaping Engine's rules are for: its
# classes, under the numbers of those above that are nearest to them. VMAbv SM, VMPst SMPst, FMBlw A, CMAbv RS, CMBlw N, SUB CM; the characters
# that only signs may follow have none.
UNIVERSAL = {0xF00:'C',0xF01:'C',0xF74:'VAbv',0xF86:'SM',0xF87:'SM',0xF04:'C',0xF05:'C',0xF06:'C',0xF18:'VBlw',0xF19:'VBlw',0xF39:'RS',0xF3E:'VPst',0xF3F:'VPre',0xF71:'N',0xF7F:'X',0xF85:'X'}
for c in (0xF72,0xF7A,0xF7B,0xF7C,0xF7D,0xF80): UNIVERSAL[c]='VBlw'
def universal(c, syl, place):
    if c == 0xDCA: return 'HVM'
    if c in UNIVERSAL: return UNIVERSAL[c]
    if syl in ('Vowel_Dependent','Pure_Killer'):
        if place.startswith('Left') or 'And_Left' in place: return 'VPre'
        return 'VAbv' if place.startswith('Top') else 'VBlw' if place.startswith('Bottom') else 'VPst'
    return {'Consonant':'C','Consonant_Head_Letter':'C','Vowel_Independent':'C','Number':'C','Virama':'H','Consonant_Subjoined':'CM',
      'Bindu':'SMPst' if place == 'Right' else 'SM','Visarga':'SMPst','Syllable_Modifier':'A'}.get(syl,'X')
# The other scripts of South-East Asia, by the same engine with all its classes:
# those it shares with the two above under the same numbers, the rest, which
# complex.dovy names C_U_*, under numbers no character of theirs has.
CATS.update(HVM=25,Stack=18,Sakot=19,Killer=24,MedPre=36,MedAbv=33,MedBlw=34,MedPst=38,VMPre=41,VMBlw=42,FAbv=43,FBlw=44,FPst=45,FMAbv=46,FMAlone=47,MusicAbv=48,MusicBlw=49)
def among(c, *ranges): return any(a <= c <= b for a, b in ranges)
OTHERS = ((0x1700,0x177F),(0x1950,0x19DF),(0x1A00,0x1AAF),(0x1B00,0x1BFF),(0x1CC0,0x1CCF),(0xA900,0xA9DF),(0xAA00,0xAA5F),(0xAA80,0xAADF),
  (0x10D00,0x10D3F),(0x11AC0,0x11AFF),(0x11EE0,0x11F5F),(0x16B00,0x16B8F),(0x1E100,0x1E14F))
# What the engine's specification changes in Unicode's properties.
SAME_AS = {'Consonant':((0x19C1,0x19C7),(0x10D00,0x10D23),(0x16B00,0x16B2F),(0x1E100,0x1E12C),(0x1E137,0x1E13D),(0x1E14E,0x1E14F)),'Number':((0x10D30,0x10D39),(0x1E140,0x1E149)),
  'Bindu':((0xAA29,0xAA29),),'Tone_Mark':((0x1A7B,0x1A7C),(0x1A7F,0x1A7F),(0x10D24,0x10D26),(0x16B30,0x16B36),(0x1E130,0x1E136)),
  'Vowel_Independent':((0xAAB1,0xAAB1),(0xAABA,0xAABA),(0xAABD,0xAABD)),'Symbol_Modifier':((0x1B6B,0x1B73),),
  'Gemination_Mark':((0x10D27,0x10D27),),
  # Since Unicode 16.
  'Reordering_Killer':((0x1BF2,0x1BF3),),'Nukta':((0x11F5A,0x11F5A),)}
MOVED = {'Top':((0x1A18,0x1A18),(0xAA35,0xAA35),(0xAAB4,0xAAB4),(0x1B6C,0x1B6C),(0x10D24,0x10D27),(0x16B30,0x16B36),(0x1E130,0x1E136),(0x11F5A,0x11F5A)),'Right':((0xA9BE,0xA9BE),),
  'Bottom':((0xA9BF,0xA9BF),(0x1BF2,0x1BF3),(0xAAB0,0xAAB0),(0xAAB2,0xAAB3),(0xAAB7,0xAAB8),(0xAABE,0xAABE))}
def other(c, syl, place, general):
    for k, v in SAME_AS.items():
        if among(c, *v): syl = k
    for k, v in MOVED.items():
        if among(c, *v): place = k
    if c == 0x1A60: return 'Sakot'
    letter = general == 'Lo'
    if syl in ('Number','Consonant','Consonant_Head_Letter','Tone_Letter','Vowel_Independent'): return 'C'
    if letter and syl in ('Avagraha','Bindu','Consonant_Final','Consonant_Medial','Consonant_Subjoined','Vowel','Vowel_Dependent'): return 'C'
    if syl in ('Pure_Killer','Vowel','Vowel_Dependent'):
        if place in ('Left','Top_And_Left','Top_And_Left_And_Right','Left_And_Right'): return 'VPre'
        return 'VPst' if place == 'Right' else 'VAbv' if place.startswith('Top') else 'VBlw'
    side = {'Top':'Abv','Right':'Pst','Left':'Pre'}.get(place, 'Blw')
    if syl in ('Consonant_Medial','Consonant_Initial_Postfixed'): return 'Med' + ('Pre' if place == 'Top_And_Bottom_And_Left' else side)
    if syl in ('Consonant_Final','Consonant_Succeeding_Repha'): return 'F' + side
    if syl in ('Tone_Mark','Cantillation_Mark','Register_Shifter','Visarga','Bindu'): return {'Abv':'SM','Pst':'SMPst'}.get(side, 'VM' + side)
    if syl in ('Nukta','Gemination_Mark','Consonant_Killer'): return 'RS' if side == 'Abv' else 'N'
    if syl == 'Syllable_Modifier': return {'NA':'FMAlone','Top':'FMAbv'}.get(place, 'A')
    if syl == 'Symbol_Modifier': return 'Music' + side
    return {'Virama':'H','Invisible_Stacker':'Stack','Reordering_Killer':'Killer','Consonant_Subjoined':'CM','Consonant_Placeholder':'PLACEHOLDER',
      'Consonant_Preceding_Repha':'Repha','Consonant_Prefixed':'Repha'}.get(syl,'X')
def matra(c, place):
    b = BLOCKS[(c-0x900)//128] if 0x900 <= c < 0xD80 else ''
    if place == 'PRE_C': return 'PRE_M'
    if place == 'ABOVE_C': return TOP.get(b,'AFTER_SUB')
    if place == 'BELOW_C': return BOTTOM.get(b,'AFTER_SUB')
    if place == 'POST_C':
        if b == 'Telugu': return 'BEFORE_SUB' if c <= 0x0C42 else 'AFTER_SUB'
        if b == 'Kannada': return 'BEFORE_SUB' if c < 0x0CC3 or c > 0x0CD6 else 'AFTER_SUB'
        return RIGHT.get(b,'AFTER_POST' if b else 'AFTER_SUB')
    return place
rows = []
for line in sorted([*open(sys.argv[1]), '11f5a Nukta Top Mn'], key=lambda l: int(l.split()[0], 16)):
    h, syl, place, general = line.split(); c = int(h, 16)
    cat = OVER.get(c, SYL.get(syl,'X')); pos = PLACE.get(place,'END')
    khmer = 0x1780 <= c < 0x1800; myanmar = 0x1000 <= c < 0x10A0 or c >= 0xA9E0 and c < 0xAA00 or c >= 0xAA60 and c < 0xAA80
    if among(c, *OTHERS):
        # Marks without width, for fonts that do not say which glyphs are.
        cat, pos = other(c, syl, place, general), 'START' if general == 'Mn' else 'END'
    elif 0x0D80 <= c < 0x0E00 or 0x0F00 <= c < 0x1000:
        cat, pos = universal(c, syl, place), 'END'
    elif (khmer or myanmar) and cat == 'M':
        cat = {'PRE_C':'VPre','ABOVE_C':'VAbv','BELOW_C':'VBlw','POST_C':'VPst'}.get(pos,'X')
    elif cat in ('C','CS','Ra','CM','V','PLACEHOLDER','DOTTEDCIRCLE'): pos = 'BASE_C'
    elif cat in ('M','MPst'): pos = matra(c, pos)
    elif cat in ('SM','SMPst','A','Symbol'): pos = 'SMVD'
    if c == 0x0A51: pos = 'BELOW_C'
    if c == 0x0B01: pos = 'BEFORE_SUB'
    if cat == 'X': continue
    v = CATS[cat]*16 + POS[pos]
    if rows and rows[-1][1] == c-1 and rows[-1][2] == v: rows[-1][1] = c
    else: rows.append([c,c,v])
words, last = [], 0
for a, b, v in rows:
    words += [f'{a-last:x}', f'{b-a:x}', f'{v:x}']
    last = b
HEAD = '''// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// What each character of the Indic scripts, Khmer, Myanmar, Sinhala,
// Tibetan and the other scripts of South-East Asia is to the shaper
// (complex.dovy). Written by `tools/script_table.py`; do not edit.

// Ranges of characters, three hexadecimal numbers each: how far the first is
// from the last of the range before, how many more there are, and their
// category (times 16) with the place they have around the base letter. A text,
// as a list of these numbers would be 14 KB of code in every program.
internal const SCRIPT_RANGES: String = """
'''
open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'../src/scripts.dovy'),'w').write(HEAD + textwrap.fill(' '.join(words), 100) + '\n"""\n')
print(len(rows))
