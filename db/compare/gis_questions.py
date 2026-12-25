#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Prints the geometry questions, one SQL query a line, always the same."""
import random

random.seed(11)
R=lambda:random.randint(0,6)
def pt(): return f"{R()} {R()}"
def line():
    n=random.randint(2,4); p=[pt()]
    while len(p)<n:
        q=pt()
        if q!=p[-1]: p.append(q)
    return p
def simple(p):
    def o(a,b,c): return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])
    n=len(p)
    def on(a,b,c): return o(a,b,c)==0 and min(a[0],b[0])<=c[0]<=max(a[0],b[0]) and min(a[1],b[1])<=c[1]<=max(a[1],b[1])
    if len(set(p))<n: return False
    for i in range(n):
        a,b=p[i],p[(i+1)%n]
        if on(a,b,p[(i+2)%n]) or on(b,p[(i+2)%n],a): return False
        for j in range(i+1,n):
            c,d=p[j],p[(j+1)%n]
            if j==i+1 or (j+1)%n==i: continue
            s=lambda x:(x>0)-(x<0)
            if s(o(a,b,c))*s(o(a,b,d))<=0 and s(o(c,d,a))*s(o(c,d,b))<=0 and (on(a,b,c)or on(a,b,d)or on(c,d,a)or on(c,d,b)or s(o(a,b,c))*s(o(a,b,d))<0): return False
    return abs(sum(p[i][0]*p[(i+1)%n][1]-p[(i+1)%n][0]*p[i][1] for i in range(n)))>0
def ring(k=1,dx=0,dy=0):
    while True:
        p=[(R(),R()) for _ in range(random.randint(3,6))]
        if simple(p): return ",".join(f"{x*k+dx} {y*k+dy}" for x,y in p+p[:1])
def geom():
    r=random.random()
    if r<.12: return f"POINT({pt()})"
    if r<.2: return "MULTIPOINT("+",".join(f"({pt()})" for _ in range(random.randint(1,4)))+")"
    if r<.42: return "LINESTRING("+",".join(line())+")"
    if r<.5: return "MULTILINESTRING("+",".join("("+",".join(line())+")" for _ in range(2))+")"
    if r<.85: return "POLYGON(("+ring()+"))"
    if r<.93:
        a=random.randint(1,2);b=random.randint(4,5)
        return f"POLYGON((0 0,6 0,6 6,0 6,0 0),({a} {a},{a} {b},{b} {b},{b} {a},{a} {a}))"
    return "MULTIPOLYGON((("+ring()+")),(("+ring(1,10,0)+")))"
q=[]
for i in range(900):
    a,b=geom(),geom()
    A,B=f"'{a}'::geometry",f"'{b}'::geometry"
    q.append(f"select st_relate({A},{B})")
    q.append("select "+",".join(f"st_{f}({A},{B})" for f in "intersects contains within covers coveredby touches crosses overlaps equals disjoint containsproperly".split()))
    q.append(f"select st_distance({A},{B})")
for i in range(150):
    g=geom(); G=f"'{g}'::geometry"
    q+= [f"select st_astext({G})",f"select {G}",f"select st_asgeojson({G})",f"select st_area({G}), st_length({G}), st_perimeter({G})",
      f"select st_npoints({G}), st_numgeometries({G}), st_geometrytype({G}), st_dimension({G}), geometrytype({G}), st_isclosed({G})",
      f"select st_x(st_centroid({G}))",f"select st_y(st_centroid({G}))",f"select st_area(st_convexhull({G}))",f"select st_astext(st_envelope({G}))",f"select st_length(st_simplify({G},1.5)), st_area(st_simplify({G},1))",
      f"select st_astext(st_multi({G}))",f"select st_asewkb(st_setsrid({G},4326))",f"select st_asgeojson(st_setsrid({G},3857))"]
W=lambda:f"{random.uniform(-179,179):.6f} {random.uniform(-79,83):.6f}"
for i in range(60):
    a=W(); x,y=map(float,a.split()); 
    q.append(f"select st_x(st_transform('SRID=4326;POINT({a})'::geometry,3857))"); q.append(f"select st_y(st_transform('SRID=4326;POINT({a})'::geometry,3857))")
    z=random.randint(1,60); lon=z*6-183+random.uniform(-3,3)
    for n,s in((32600,1),(32700,-1)):
        la=s*random.uniform(0,83)
        for f in 'xy':
            q.append(f"select st_{f}(st_transform('SRID=4326;POINT({lon:.6f} {la:.6f})'::geometry,{n+z}))")
            q.append(f"select st_{f}(st_transform(st_transform('SRID=4326;POINT({lon:.6f} {la:.6f})'::geometry,{n+z}),4326))")
    lo,la=random.uniform(-4,9),random.uniform(42,51)
    for f in 'xy': q.append(f"select st_{f}(st_transform('SRID=4326;POINT({lo:.6f} {la:.6f})'::geometry,2154))"); q.append(f"select st_{f}(st_transform('SRID=2154;POINT({random.uniform(1e5,1.2e6):.2f} {random.uniform(6.1e6,7.1e6):.2f})'::geometry,4326))")
def near():
    x,y=random.uniform(-170,170),random.uniform(-70,70)
    p=[(x+random.uniform(-5,5),y+random.uniform(-5,5)) for _ in range(3)]
    o=(p[1][0]-p[0][0])*(p[2][1]-p[0][1])-(p[1][1]-p[0][1])*(p[2][0]-p[0][0])
    if o<0:p.reverse()
    f=lambda l:",".join(f"{a:.5f} {b:.5f}" for a,b in l)
    return f"POLYGON(({f(p+p[:1])}))",f"LINESTRING({f(p)})",f"POINT({f(p[:1])})",(x,y)
for i in range(60):
    P,L,T,(x,y)=near(); o=f"POINT({x+random.uniform(-9,9):.5f} {y+random.uniform(-9,9):.5f})"
    q.append(f"select st_area('{P}'::geography, false)"); q.append(f"select st_length('{L}'::geography, false)"); q.append(f"select st_perimeter('{P}'::geography, false)")
    for g in(P,L,T): q.append(f"select st_distance('{g}'::geography,'{o}'::geography, false)")
    q.append(f"select st_intersects('{P}'::geography,'{o}'::geography), st_covers('{P}'::geography,'{o}'::geography)")
print("\n".join(q))
