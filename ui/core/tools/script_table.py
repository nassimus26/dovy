#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes ../src/scripts.dovy: what each character of the Indic scripts, Khmer,
Myanmar, Sinhala and Tibetan is to the shaper (complex.dovy), from Unicode's
Indic_Syllabic_Category and Indic_Positional_Category (script_data.pl writes
them), with the exceptions OpenType's script specifications ask for."""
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
# classes, under the numbers of those above that are nearest to them. HVM is H,
# VMAbv SM, VMPst SMPst, FMBlw A, CMAbv RS, CMBlw N, SUB CM; the characters
# that only signs may follow have none.
UNIVERSAL = {0xF00:'C',0xF01:'C',0xF74:'VAbv',0xF86:'SM',0xF87:'SM',0xF04:'C',0xF05:'C',0xF06:'C',0xF18:'VBlw',0xF19:'VBlw',0xF39:'RS',0xF3E:'VPst',0xF3F:'VPre',0xF71:'N',0xF7F:'X',0xF85:'X'}
for c in (0xF72,0xF7A,0xF7B,0xF7C,0xF7D,0xF80): UNIVERSAL[c]='VBlw'
def universal(c, syl, place):
    if c in UNIVERSAL: return UNIVERSAL[c]
    if syl in ('Vowel_Dependent','Pure_Killer'):
        if place.startswith('Left') or 'And_Left' in place: return 'VPre'
        return 'VAbv' if place.startswith('Top') else 'VBlw' if place.startswith('Bottom') else 'VPst'
    return {'Consonant':'C','Consonant_Head_Letter':'C','Vowel_Independent':'C','Number':'C','Virama':'H','Consonant_Subjoined':'CM',
      'Bindu':'SMPst' if place == 'Right' else 'SM','Visarga':'SMPst','Syllable_Modifier':'A'}.get(syl,'X')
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
for line in sorted(open(sys.argv[1]), key=lambda l: int(l.split()[0], 16)):
    h, syl, place = line.split(); c = int(h, 16)
    cat = OVER.get(c, SYL[syl]); pos = PLACE[place]
    khmer = 0x1780 <= c < 0x1800; myanmar = 0x1000 <= c < 0x10A0 or c >= 0xA9E0 and c < 0xAA80
    if 0x0D80 <= c < 0x0E00 or 0x0F00 <= c < 0x1000:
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

// What each character of the Indic scripts, Khmer, Myanmar, Sinhala and
// Tibetan is to the shaper (complex.dovy). Written by `tools/script_table.py`; do not edit.

// Ranges of characters, three hexadecimal numbers each: how far the first is
// from the last of the range before, how many more there are, and their
// category (times 16) with the place they have around the base letter. A text,
// as a list of these numbers would be 14 KB of code in every program.
internal const SCRIPT_RANGES: String = """
'''
open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'../src/scripts.dovy'),'w').write(HEAD + textwrap.fill(' '.join(words), 100) + '\n"""\n')
print(len(rows))
