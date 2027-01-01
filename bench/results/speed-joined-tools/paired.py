import json,sys,statistics as st
for f in sys.argv[1:]:
    d=json.load(open(f))
    for b in d['benchmarks']:
        s={r['language']:r.get('samples',[]) for r in b['results']}
        n,o,c=s['Dovy'],s['Dovy 0.5.7'],s['C']
        k=min(len(n),len(o))
        pr=sorted(n[i]/o[i] for i in range(k))
        q=lambda p:pr[int(p*(k-1)+.5)]
        print(f"{b['name']:14} n={k:2} median-ratio {st.median(n)/st.median(o):.3f}  paired median {st.median(pr):.3f} [{q(.25):.3f},{q(.75):.3f}]  best {min(n)/min(o):.3f}  q1 {sorted(n)[k//4]/sorted(o)[k//4]:.3f}   bestNow/bestC {min(n)/min(c):.3f}")
