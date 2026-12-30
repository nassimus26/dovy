#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The pages of Dovy-Flow through several instances that are killed.

    (cd ../examples/flow-service/service && dovy build --release -o flow-service)
    python3 flow_pages.py ./flow-service DATABASE [ROUNDS] [INSTANCES] [SEED]

One person signs in once, then draws flows, tries them, publishes them and
starts runs. An instance is killed before each request, which goes to any of
those that are left, as a load balancer sends it. At the end every version
and every run asked for is there, once.
"""

import html
import http.client
import json
import os
import random
import re
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.parse

exe, database = sys.argv[1], sys.argv[2]
rounds = int(sys.argv[3]) if len(sys.argv) > 3 else 20
count = int(sys.argv[4]) if len(sys.argv) > 4 else 3
seed = int(sys.argv[5]) if len(sys.argv) > 5 else 1
rng = random.Random(seed)
log = open(tempfile.gettempdir() + "/flow-pages.log", "ab")
kills = passed_on = 0
cookie = ""
last = -1


def free():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


ports = [free() for _ in range(count)]


def begin(i):
    env = {**os.environ, "DATABASE": database, "PORT": str(ports[i]), "PASSWORD": "correct horse", "HTTP": "plain"}
    return subprocess.Popen([exe], env=env, stdout=log, stderr=log)


def ask(port, method, path, body, kind, limit=20):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=limit)
    headers = {"Cookie": cookie, "Sec-Fetch-Site": "same-origin", "Content-Type": kind}
    c.request(method, path, body=body, headers=headers)
    r = c.getresponse()
    return r.status, dict(r.getheaders()), r.read().decode()


def healthy(i):
    try:
        return ask(ports[i], "GET", "/health", None, "text/plain", 3)[0] == 200
    except OSError:
        return False


def through(method, path, body=None, kind="application/json"):
    """Kill the instance that answered last, and ask one of the others."""
    global kills, last, passed_on
    if last >= 0:
        going[last].send_signal(signal.SIGKILL)
        going[last].wait()
        kills += 1
        dead, passed_on = last, passed_on + 1
    while True:
        i = rng.randrange(count)
        if i != last and healthy(i):
            break
    if last >= 0:
        going[dead] = begin(dead)
    last = i
    status, headers, text = ask(ports[i], method, path, body, kind)
    assert status < 400, f"{method} {path} through instance {i}: {status} {text[:300]}"
    return headers, text


def form(**fields):
    return urllib.parse.urlencode(fields), "application/x-www-form-urlencoded"


def drawn(n):
    steps = [{"name": f"s{k}", "kind": "task:charge", "fields": {"order": str(n), "amount": str(k)}, "after": [f"s{k-1}"] if k else []} for k in range(3)]
    return {"mode": "steps", "steps": steps}


going = [begin(i) for i in range(count)]
code = 1
try:
    begun = time.time()
    headers, _ = through("POST", "/sign-in", *form(name="ops", password="correct horse"))
    cookie = headers["Set-Cookie"].split(";")[0]
    asked = []
    for n in range(rounds):
        name = f"drawn{n}"
        said = json.loads(through("POST", "/flows/make/save", json.dumps({"name": name, "design": drawn(n), "base": 0}))[1])
        assert said["version"] == 1, said
        # The draft, in the editor of another instance.
        page = html.unescape(through("GET", f"/flows/make?name={name}")[1])
        assert "s2" in page and "charge" in page, "the draft is not there"
        said = json.loads(through("POST", "/flows/make/save", json.dumps({"name": name, "design": drawn(n + 1), "base": 1}))[1])
        assert said["version"] == 2, said
        tried = json.loads(through("POST", "/flows/make/try", json.dumps({"name": name, "version": 2}))[1])
        asked.append(tried["id"])
        through("POST", "/flows/make/publish", json.dumps({"name": name, "version": 2}))
        headers, _ = through("POST", "/flows/start", *form(name=name, input=""))
        asked.append(urllib.parse.unquote(re.search(r"id=([^&]+)", headers["Location"]).group(1)))
        headers, _ = through("POST", "/flows/start", *form(name="order", input=json.dumps({"id": n, "amount": 30})))
        asked.append(urllib.parse.unquote(re.search(r"id=([^&]+)", headers["Location"]).group(1)))
    assert len(set(asked)) == rounds * 3
    # Killed no more: what was asked for ends.
    left = set(asked)
    until = time.time() + 90
    while left and time.time() < until:
        for run in sorted(left):
            now = json.loads(ask(ports[last], "POST", "/flows/make/state", json.dumps({"id": run}), "application/json")[2])
            assert now["state"] in ("waiting", "running", "succeeded"), now
            if now["state"] == "succeeded":
                left.discard(run)
        time.sleep(0.5)
    assert not left, f"{len(left)} runs have not ended: {sorted(left)[:3]}"
    print(f"ok: signed in once, {rounds} flows drawn, changed, tried and published, {len(asked)} runs asked for and ended; {kills} instances killed, one before each request, {time.time() - begun:.0f} s, seed {seed}")
    code = 0
finally:
    for p in going:
        p.kill()
        p.wait()
sys.exit(code)
