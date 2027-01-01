#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Prints the full-text questions, one SQL query a line, always the same."""
import random

random.seed(7)
PROBE = r'''and/or input/output a/b/c
/usr/local/bin/x.txt ../up/file ~/home/me ./run.sh
my_file.txt my-file.txt snake_case_name _private a_b.c
foo-bar.txt v1.2.3-beta 1.5kg 10%-20% 100km/h
file.tar.gz name.surname end.Next sentence. U.S. e.g. a.b
http://a.b http://localhost:8080/x https://example.com ftp://files.example.com/pub/a.txt
example.com:8080/path?x=1&y=2 example.com/ user@localhost a@b.co, <me@site.org>
a--b a---b - -- -a +5 5+5 a+5 a-5b 3-4 1/2 12/25/2024 $5.00 1,000,000 .5 5.
tel:+1-555-1234 #tag @user x=1 a:b a;b 50%off
l'eau d'été rock'n'roll O'Reilly's
<a href="http://x.org/y">link</a> <br/> a<b b>a 3 < 4 > 2 &nbsp; &#160; &copy AT&T R&D <!-- hidden --> <notclosed
日本語 テキスト привет мир Ελλάδα naïve_été
x²  ½ № ™ a…b “quoted” «guillemets» em—dash en–dash'''.split("\n")
en="""The quick brown foxes were jumping over lazy dogs, and running happily.
PostgreSQL's full-text search supports ranking; it's well-known & state-of-the-art!
Email bob.smith@mail.example.org or visit http://www.example.com/docs/index.html?x=1 today.
Version 3.14.2 costs $42.50 (or -7.5%) since 2024-05-06 at 10:30.
Universities organised generalizations, relational conditional rationalizations.
He said "hello-world" to U.S.A. officials; e.g. the N.A.T.O. meeting.
C++ and C# are languages, node.js too, file_name.txt in /usr/local/bin.
Naïve café résumés are coöperating with Müller's Straße.
dying lying skies sky news proceed exceed succeed early only singly
1e10 0x1F 12abc abc12 a1b2 covid-19 x86-64 mp3-player 5-year""".split("\n")
fr="""Les élèves étudiaient attentivement leurs leçons de mathématiques.
L'homme qu'elle aimait n'est jamais revenu aujourd'hui.
Nous mangerions volontiers des pommes délicieuses et des œufs.
Les chevaux royaux galopaient continuellement vers l'horizon.
Où est la bibliothèque nationale française ?""".split("\n")
q=lambda s:s.replace("'","''")
out=[f"select to_tsvector('simple', '{q(l)}')" for l in PROBE]
out+=[f"select to_tsvector('simple', '{q(w)}')" for l in PROBE for w in l.split()]
for t in en:
  for c in('english','simple'): out.append(f"select to_tsvector('{c}', '{q(t)}')")
for t in fr: out.append(f"select to_tsvector('french', '{q(t)}')")
words="fat cat rat dog bird fish".split()
def expr(d):
  if d==0 or random.random()<.25:
    w=random.choice(words); r=random.random()
    return w+(":*" if r<.1 else ":A" if r<.2 else ":BC" if r<.25 else "")
  r=random.random()
  if r<.2:return "!"+("(%s)"%expr(d-1))
  op=random.choice(["&","|","<->","<2>","<0>","<3>"])
  return f"({expr(d-1)}) {op} ({expr(d-1)})"
for i in range(260):
  toks=[]
  for p in range(1,random.randint(2,9)): toks.append(f"{random.choice(words)}:{p}{random.choice(['','','A','B','C'])}")
  v=" ".join(toks); e=expr(3)
  out.append(f"select '{e}'::tsquery")
  out.append(f"select '{v}'::tsvector @@ '{e}'::tsquery")
  out.append(f"select ts_rank('{v}'::tsvector, '{e}'::tsquery, {random.choice([0,1,2,8,16,32])})")
  out.append(f"select ts_rank_cd('{v}'::tsvector, '{e}'::tsquery, {random.choice([0,1,2,4,32])})")
  stop=" ".join(random.choice(words+['the','of','a']) for _ in range(5))
  out.append(f"select websearch_to_tsquery('english', '{random.choice(['','-'])}\"{stop}\" {random.choice(words)} or -{random.choice(words+['the'])}'), phraseto_tsquery('english','{stop}'), plainto_tsquery('english','{stop}')")
  e2=e.replace('bird','the')
  out.append(f"select to_tsquery('english', '{e2}')")
print("\n".join(out))
