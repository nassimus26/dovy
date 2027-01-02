#!/usr/bin/env python3
"""The packages on dovy.cc: the section "Packages" of site/ecosystem.html and
the row under the product cards of site/index.html, both written from the
public registry (github.com/nassimus26/dovy-index), so they never differ.

    python3 tools/packages_page.py            # write both pages
    python3 tools/packages_page.py --check    # exit 1 if a page is out of date
    python3 tools/packages_page.py --index F  # a packages.json, not the live one

Run it after publishing a package. A package that GROUPS does not name yet is
listed under "More packages" with the registry's own words: give it a group,
a title and a guide here. Test: python3 tools/test_packages_page.py"""
import argparse, html, json, os, re, sys, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
INDEX = "https://nassimus26.github.io/dovy-index/packages.json"
START, END = "<!-- packages: written by tools/packages_page.py -->", "<!-- /packages -->"
DATA, SERVICES = "docs/12-data-and-repositories.html", "docs/11-application-services.html"
OWN_DATABASE = SERVICES + "#vectors-places-graphs-and-time-series-in-your-database"
NATIVE_ML = "docs/23-data-science-libraries.html#serving-models-with-no-python"

PYTHON, MEDIA = "Python's data libraries, typed", "Images, sound and notebooks"

# Group: [(package, title, one plain line, guide or None for its source)].
GROUPS = [
    ("Databases", [
        ("migrate", "Database schema versioning", "Changes your tables with numbered migrations, on every database in the same order. Like Flyway or Liquibase.", "docs/30-database-schema-versioning.html"),
        ("postgres", "PostgreSQL", "Connects to PostgreSQL, and to Dovy-DB.", DATA + "#connecting"),
        ("mysql", "MySQL and MariaDB", "Connects to MySQL and MariaDB.", DATA + "#connecting"),
        ("sqlite", "SQLite", "Keeps a whole SQL database in one file.", DATA + "#connecting"),
        ("mongo", "MongoDB", "Reads and writes MongoDB documents as Dovy values, with transactions.", None),
        ("dovydb", "Dovy-DB", "Keeps a whole database inside your program, or serves it to PostgreSQL's clients.", "dovy-db/getting-started.html"),
        ("dovydb_sql", "Dovy-DB: SQL", "Tables and SQL in Dovy-DB.", "dovy-db/getting-started.html"),
        ("dovycache", "Dovy-Cache", "Keeps a cache inside your program, or serves it to Redis clients.", "dovy-cache/getting-started.html"),
    ]),
    ("More kinds of data in your SQL database", [
        ("kv", "Keys and values", "Keeps sessions, carts and saved answers, with an expiry date.", SERVICES + "#keys-and-values-in-your-database"),
        ("vector", "Vector search", "Finds the texts or images closest in meaning.", OWN_DATABASE),
        ("geo", "Places on a map", "Finds what is near a point, or inside an area.", OWN_DATABASE),
        ("graph", "Graphs", "Follows links between things, and finds the shortest path.", OWN_DATABASE),
        ("timeseries", "Time series", "Keeps measures over time, with averages by hour or day.", OWN_DATABASE),
    ]),
    ("Services and AI agents", [
        ("mcp", "Tools for AI agents (MCP)", "Lets AI agents call the methods of your service.", "docs/10-web-services.html#tools-for-ai-agents"),
        ("validators", "Validators", "Checks phone numbers, IBANs, postal codes, VAT numbers and more.", SERVICES + "#phone-numbers-bank-accounts-and-national-identifiers"),
        ("gateway", "API gateway", "One door to several services, with sign-in, limits, timeouts and retries.", "docs/10-web-services.html#an-api-gateway"),
        ("flags", "Feature flags", "Turns a feature on for a share or a list of users, while the program runs.", SERVICES + "#feature-flags"),
        ("hypermedia", "Links in responses", "Adds the next page and related addresses to your API's answers.", "docs/10-web-services.html#links-in-responses"),
        ("keystore_java", "Java key stores", "Opens the certificates and keys of a Java application.", None),
    ]),
    (MEDIA, []),
    ("Messages and background jobs", [
        ("dovyflow", "Dovy-Flow", "Runs work later, with retries and schedules, even after a crash.", "dovy-flow/getting-started.html"),
        ("dovyflow_web", "Dovy-Flow web pages", "Watch, start and restart flows from a browser.", "dovy-flow/web.html"),
        ("dovycache_flow", "Dovy-Flow on Dovy-Cache", "Keeps jobs in Dovy-Cache, or in Redis.", "dovy-flow/on-dovy-cache.html"),
        ("dovyflow_studio", "Dovy-Flow Studio", "Draws flows in the browser, with versions, trial runs and rights.", "dovy-flow/studio.html"),
        ("batch", "Batch jobs", "Works through many rows in chunks, and restarts where it stopped.", SERVICES + "#batch-jobs"),
        ("outbox", "Messages sent with a change", "Saves a message with a database change, then sends it at least once (the outbox).", SERVICES + "#the-outbox-messages-sent-with-a-change"),
        ("jobs", "Background jobs", "Runs work later, with retries and schedules, even after a crash.", "dovy-flow/jobs.html"),
        ("dovydb_flow", "Dovy-Flow on Dovy-DB", "Keeps jobs and flows in Dovy-DB.", "dovy-flow/getting-started.html"),
        ("dovystream", "Dovy-Broker", "Runs a message broker for Kafka's clients, inside your program.", "dovy-broker/getting-started.html"),
        ("kafka", "Kafka", "Sends and receives Kafka messages.", None),
    ]),
    ("Machine learning", [
        ("onnxruntime", "ONNX Runtime", "Runs a trained model from any framework.", NATIVE_ML),
        ("xgboost", "XGBoost", "Trains and runs XGBoost models, without Python.", NATIVE_ML),
        ("lightgbm", "LightGBM", "Trains and runs LightGBM models, without Python.", NATIVE_ML),
    ]),
    (PYTHON, []),
    ("Interfaces and 3D", [
        ("ui", "Dovy-UI", "Builds windows, buttons, lists and forms for your application.", "dovy-ui/getting-started.html"),
        ("dovy3d", "Dovy-3D", "Reads, changes and draws 3D models.", "dovy-3d/getting-started.html"),
        ("dovy3dui", "3D views in Dovy-UI", "Shows a 3D scene in a window, turned and zoomed by mouse or touch.", "dovy-3d/viewport.html"),
    ]),
    ("Sign-in for companies", [
        ("security_ldap", "LDAP and Active Directory", "Signs people in with the company's directory, its groups as roles.", "docs/17-security.html#signing-in-with-an-ldap-directory-or-active-directory"),
        ("security_saml", "SAML", "Signs people in through the company's SAML 2.0 login page.", "docs/17-security.html#signing-in-with-saml"),
        ("security_kerberos", "Kerberos", "Signs people in with the session of their Windows or company computer.", "docs/17-security.html#signing-in-with-kerberos"),
    ]),
    ("Dovy-DB and Dovy-Cache, part by part", [
        ("dovydb_server", "Server", "Serves Dovy-DB to PostgreSQL's clients.", "dovy-db/operations.html"),
        ("dovydb_cluster", "Cluster", "Runs Dovy-DB on several machines, and survives the loss of one.", "dovy-db/clusters.html"),
        ("dovydb_replica", "Replication", "Keeps the whole database on 3 or 5 machines that agree on each commit.", "dovy-db/replication.html"),
        ("dovydb_s3", "Backups in S3", "Keeps backups of Dovy-DB in S3 storage.", "dovy-db/backup-and-restore.html"),
        ("dovydb_migrate", "Schema versioning", "Runs numbered migrations on a Dovy-DB inside your program, for every kind of data.", "docs/30-database-schema-versioning.html"),
        ("dovydb_replicate", "In step with PostgreSQL", "Keeps Dovy-DB and PostgreSQL in step, in both directions.", "dovy-db/cross-database-replication.html"),
        ("dovydb_replicate_stream", "Changes to Kafka", "Sends Dovy-DB's changes to Kafka or Dovy-Broker, and reads them back.", "dovy-db/cross-database-replication.html"),
        ("dovydb_documents", "Documents", "Keeps documents in Dovy-DB, with indexes and queries.", "dovy-db/data-models.html"),
        ("dovydb_keyspaces", "Keys and values", "Keeps keys and values in Dovy-DB, with expiry.", "dovy-db/data-models.html"),
        ("dovydb_search", "Full-text search", "Finds words in the texts kept in Dovy-DB.", "dovy-db/full-text-search.html"),
        ("dovydb_vectors", "Vector search", "Finds the closest in meaning, in Dovy-DB.", "dovy-db/data-models.html"),
        ("dovydb_hybrid", "Search by words and meaning", "Ranks by words and by meaning together, in Dovy-DB.", "dovy-db/full-text-search.html"),
        ("dovydb_geo", "Places", "Finds what is near a point or inside an area, in Dovy-DB.", "dovy-db/geospatial.html"),
        ("dovydb_graph", "Graphs", "Follows links between things kept in Dovy-DB.", "dovy-db/data-models.html"),
        ("dovydb_timeseries", "Time series", "Keeps measures over time in Dovy-DB.", "dovy-db/data-models.html"),
        ("dovylua", "Lua scripts", "Runs the Lua scripts of Redis clients in Dovy-Cache.", "dovy-cache/transactions-and-scripts.html"),
    ]),
]
# What comes with Dovy, so needs no `dovy add`: its import, listed first in
# its group. A group may hold nothing else.
AI, LIBS = "dovy-ai/", "docs/23-data-science-libraries.html"
INCLUDED = {
    "Machine learning": [
        ("ml", "Neural networks", "Builds and trains neural networks: layers, attention, losses and optimizers, with PyTorch's names.", AI + "layers-and-models.html"),
        ("tensor", "Tensors", "Computes on arrays of any shape.", AI + "tensors.html"),
        ("learn", "Classical machine learning", "scikit-learn's models written in Dovy, with no Python: regression, trees, random forests, k-means and pipelines.", AI + "classical-machine-learning.html"),
        ("gpu", "GPU computing", "Runs your own code on the graphics card: Apple's today. It compiles for NVIDIA, not yet run there.", AI + "gpu.html"),
    ],
    MEDIA: [
        ("image", "Images", "Reads PNG and JPEG, resizes, and writes PNG.", None),
        ("audio", "Sound", "Reads and writes WAV and FLAC, and makes the spectrograms speech models take.", None),
        ("video", "Video", "Reads and writes a video's frames and sound, with the ffmpeg program.", None),
        ("jupyter", "Notebooks", "Runs Dovy in Jupyter, with charts and tables under each cell.", "tutorials/17-notebooks.html"),
    ],
    PYTHON: [
        ("interop.python.sklearn", "scikit-learn", "Calls scikit-learn itself, for the models Dovy's own version does not have.", LIBS + "#scikit-learn"),
        ("interop.python.numpy", "NumPy", "Shares arrays with NumPy, without a copy.", "docs/15-interoperability.html#typed-numpy"),
        ("interop.python.pandas", "pandas", "Filters, groups and joins tables, from CSV, Parquet and JSON files.", LIBS + "#dataframes"),
        ("interop.python.polars", "Polars", "Queries large tables, read from disk only as needed.", LIBS + "#dataframes"),
        ("interop.python.scipy", "SciPy", "Optimization, statistics, signals and integrals.", LIBS + "#scipy"),
        ("interop.python.matplotlib", "matplotlib", "Draws charts, saved as images or shown in a notebook.", LIBS + "#plotting"),
        ("interop.python.huggingface", "Hugging Face", "Splits text into tokens, and downloads models from the Hub.", LIBS + "#hugging-face"),
        ("interop.python.opencv", "OpenCV", "Reads, changes and analyses images and video.", LIBS + "#images-and-video"),
    ],
}
# The parts of Dovy-UI for one system each, folded under "Read more".
UI_PARTS = "Dovy-UI for each system"
WINDOWS, RENDERING = "dovy-ui/getting-started.html#a-window", "dovy-ui/rendering.html"
PARTS = [
    ("uishellmac", "macOS window", "Opens Dovy-UI's window on macOS.", WINDOWS),
    ("uishellwindows", "Windows window", "Opens Dovy-UI's window on Windows.", WINDOWS),
    ("uishelllinux", "Linux window", "Opens Dovy-UI's window on Linux.", WINDOWS),
    ("uimetal", "Metal", "Draws Dovy-UI on the graphics card of a Mac.", RENDERING),
    ("uid3d12", "Direct3D 12", "Draws Dovy-UI on the graphics card on Windows.", RENDERING),
    ("uivulkan", "Vulkan", "Draws Dovy-UI on the graphics card on Linux.", RENDERING),
    ("uishellios", "iPhone and iPad", "Shows Dovy-UI on iPhone and iPad.", "dovy-ui/platforms.html"),
    ("uishellandroid", "Android", "Shows Dovy-UI on Android.", "dovy-ui/platforms.html"),
    ("uiweb", "Web browser", "Shows Dovy-UI in a web page.", "dovy-ui/the-web.html"),
]
MORE = "More packages"
# Former name -> today's: the former one is listed only until the other is out.
FORMER = {"jobs": "dovyflow", "dovydb_jobs": "dovydb_flow", "dovycache_jobs": "dovycache_flow"}


def published(index):
    """name -> entry, for the packages with a version that is not yanked."""
    out = {p["name"]: p for p in index["packages"]
           if any(not v.get("yanked") for v in p["versions"])}
    return {n: p for n, p in out.items() if FORMER.get(n) not in out}


def grouped(index):
    """The groups to show, and the parts of Dovy-UI: only what is published."""
    pub = published(index)
    keep = lambda rows: [(pub[r[0]], *r[1:]) for r in rows if r[0] in pub]
    groups = [(title, keep(rows)) for title, rows in GROUPS]
    known = {r[0] for _, rows in GROUPS for r in rows} | {r[0] for r in PARTS}
    new = [(p, p["name"], p["description"].rstrip(".") + ".", None) for n, p in sorted(pub.items()) if n not in known]
    return [g for g in groups + [(MORE, new)] if g[1] or g[0] in INCLUDED], keep(PARTS)


def card(p, title, line, guide):
    e, name = html.escape, p["name"]
    source = f'https://{p["repository"]}/tree/main/{p.get("dir", "")}'.rstrip("/")
    link = f'<a href="{e(guide)}">Guide</a>' if guide else f'<a href="{e(source)}">Source</a>'
    return (f'          <li id="pkg-{e(name)}"><strong>{e(title)}</strong><span class="pkg-v">{e(p["version"])}</span>'
            f'<p>{e(line)}</p><code>dovy add {e(name)}</code>{link}</li>\n')


def included(name, title, line, guide):
    source = "https://github.com/nassimus26/dovy/tree/main/src/std/" + name.replace(".", "/")
    link = f'<a href="{html.escape(guide)}">Guide</a>' if guide else f'<a href="{source}">Source</a>'
    e, needs = html.escape, "Uses Python" if ".python." in name else "With Dovy"
    return (f'          <li id="pkg-{e(name)}"><strong>{e(title)}</strong><span class="pkg-v">{needs}</span>'
            f'<p>{e(line)}</p><code>import dovy.{e(name)}</code>{link}</li>\n')


def slug(title):
    return "pkgs-" + re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")


def ecosystem(index):
    groups, parts = grouped(index)
    out = '\n'
    for title, rows in groups:
        out += f'      <h3 class="sub" id="{slug(title)}">{html.escape(title)}</h3>\n      <ul class="pkgs">\n'
        out += "".join(included(*r) for r in INCLUDED.get(title, [])) + "".join(card(*r) for r in rows) + '      </ul>\n'
        if parts and any(r[0]["name"] == "ui" for r in rows):
            out += (f'      <details class="more" id="{slug(UI_PARTS)}"><summary>Read more: {UI_PARTS}</summary>\n'
                    '      <ul class="pkgs">\n' + "".join(card(*r) for r in parts) + '      </ul>\n      </details>\n')
    return out + '      '


def home(index):
    groups, parts = grouped(index)
    out = '\n'
    for title, rows in groups:
        names = [(r[0], r[1]) for r in INCLUDED.get(title, [])] + [(r[0]["name"], r[1]) for r in rows]
        links = [f'<a href="ecosystem.html#pkg-{html.escape(n)}">{html.escape(t)}</a>' for n, t in names]
        if parts and any(r[0]["name"] == "ui" for r in rows):
            links.append(f'<a href="ecosystem.html#{slug(UI_PARTS)}">{UI_PARTS}</a>')
        out += f'        <div><dt>{html.escape(title)}</dt><dd>{"".join(links)}</dd></div>\n'
    return out + '        '


def put(page, block):
    a, b = page.index(START) + len(START), page.index(END)
    return page[:a] + block + page[b:]


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--index")
    a = ap.parse_args(argv)
    if a.index:
        index = json.load(open(a.index))
    else:
        with urllib.request.urlopen(INDEX, timeout=30) as r:
            index = json.load(r)
    stale = []
    for name, make in (("site/ecosystem.html", ecosystem), ("site/index.html", home)):
        path = os.path.join(ROOT, name)
        old = open(path, encoding="utf-8").read()
        new = put(old, make(index))
        if new != old:
            stale.append(name)
            if not a.check:
                open(path, "w", encoding="utf-8").write(new)
    new = [r[0]["name"] for title, rows in grouped(index)[0] if title == MORE for r in rows]
    if new:
        print("no group yet, listed under \"%s\": %s (add to GROUPS)" % (MORE, ", ".join(new)))
    if a.check and stale:
        print("out of date with the registry: " + ", ".join(stale) + "; run python3 tools/packages_page.py")
        return 1
    print("written: " + ", ".join(stale) if stale else "up to date")
    return 0


if __name__ == "__main__":
    sys.exit(main())
