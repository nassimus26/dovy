#!/usr/bin/env python3
"""Tests of tools/packages_page.py, and that the site lists what the live
registry holds. Run: python3 tools/test_packages_page.py [--offline]"""
import copy, json, os, re, sys, urllib.request
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import packages_page as P


def entry(name, yanked=False):
    return {"name": name, "version": "1.2.3", "description": "Does <things>", "repository": "github.com/a/b",
            "dir": "x", "versions": [{"version": "1.2.3", "yanked": yanked}]}


index = {"packages": [entry("migrate"), entry("ui"), entry("uimetal"), entry("brand_new"), entry("gone", True)]}
eco, home = P.ecosystem(index), P.home(index)
for page in (eco, home):
    assert "Database schema versioning" in page and "brand_new" in page and "gone" not in page, page
assert "Does &lt;things&gt;." in eco and "1.2.3" in eco and "dovy add migrate" in eco
assert "postgres" not in eco, "a package that is not published is listed"

both = {"packages": [entry("jobs"), entry("dovyflow")]}
assert "dovy add dovyflow" in P.ecosystem(both) and "dovy add jobs" not in P.ecosystem(both)
assert "dovy add jobs" in P.ecosystem({"packages": [entry("jobs")]})

# Every link of the home page has its entry, and every guide exists.
ids = set(re.findall(r'id="([^"]+)"', eco))
assert set(re.findall(r'ecosystem\.html#([^"]+)"', home)) <= ids
assert "import dovy.learn" in eco and "dovy add learn" not in eco and "scikit-learn" in home
assert set(P.INCLUDED) <= {title for title, _ in P.GROUPS}
for _, rows in P.GROUPS + [("", P.PARTS)] + list(P.INCLUDED.items()):
    for name, _, _, guide in rows:
        if guide:
            path, _, anchor = guide.partition("#")
            text = open(os.path.join(P.ROOT, "site", path), encoding="utf-8").read()
            assert not anchor or f'id="{anchor}"' in text, f"{name}: no section {guide}"

if "--offline" not in sys.argv:
    assert P.main(["--check"]) == 0
print("packages_page: ok")
