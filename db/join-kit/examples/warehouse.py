"""A participant of the Dovy join protocol: a warehouse that keeps its stock in
SQLite. Python's own library is all it needs.

    python3 warehouse.py --data warehouse.db --secret-file secret.txt --listen 127.0.0.1:7443

Its work is {"sku": 7, "count": 1}: take one piece of article 7. It listens
without TLS, so keep it on the machine of Dovy-DB, or put a proxy with TLS in
front.
"""
import argparse
import hashlib
import hmac
import json
import sqlite3
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SCHEMA = """
create table if not exists stock (sku integer primary key, count integer not null, reserved integer not null default 0);
create table if not exists parts (id text primary key, work text not null, state text not null, since real not null);
insert or ignore into stock (sku, count) with recursive n(i) as (select 1 union all select i + 1 from n where i < 100) select i, 1000 from n;
"""
WEEK = 7 * 24 * 3600


class Refused(Exception):
    pass


class Warehouse:
    def __init__(self, path):
        self.path = path
        with self.open() as db:
            db.execute("pragma journal_mode = wal")
            db.executescript(SCHEMA)

    def open(self):
        db = sqlite3.connect(self.path, timeout=4, isolation_level=None)
        db.execute("pragma synchronous = full")  # "ready" means: on disk
        return db

    def change(self, work):
        """Runs `work(db)` in one local transaction."""
        db = self.open()
        try:
            db.execute("begin immediate")
            answer = work(db)
            db.execute("commit")
            return answer
        finally:
            db.close()  # rolls back what was not committed

    def hello(self, call):
        return {"name": "warehouse", "version": 1 if 1 in call["versions"] else 0, "options": ["work", "never-waits"]}

    def prepare(self, call):
        id, work = call["transaction"], call["work"]

        def store(db):
            before = db.execute("select state, work from parts where id = ?", [id]).fetchone()
            if before:
                if before[0] != "aborted" and json.loads(before[1]) == work:
                    return  # the same call again, perhaps after the commit
                raise Refused("this transaction is already " + before[0])
            if not work:
                raise Refused("nothing is prepared under this id")
            for one in work:
                sku, count = one.get("sku"), one.get("count")
                if type(sku) is not int or type(count) is not int or count < 1:
                    raise Refused("the work must be like {\"sku\": 7, \"count\": 1}")
                # Reserved now, so that the commit cannot fail later.
                if not db.execute("update stock set reserved = reserved + ? where sku = ? and count - reserved >= ?",
                                  [count, sku, count]).rowcount:
                    raise Refused(f"not enough of article {sku}")
            db.execute("insert into parts values (?, ?, 'prepared', ?)", [id, json.dumps(work), time.time()])

        try:
            self.change(store)
            return {"state": "ready"}
        except Refused as e:
            return {"state": "refused", "reason": str(e)}

    def finish(self, call):
        id, commit = call["transaction"], call["outcome"] == "commit"
        wanted = "committed" if commit else "aborted"

        def end(db):
            part = db.execute("select state, work from parts where id = ?", [id]).fetchone()
            if part is None:
                if commit:
                    return {"state": "different", "reason": "this transaction is not known here"}
                # Remembered, in case its prepare comes late.
                db.execute("insert into parts values (?, '[]', 'aborted', ?)", [id, time.time()])
            elif part[0] == "prepared":
                for one in json.loads(part[1]):
                    db.execute("update stock set reserved = reserved - ?, count = count - ? where sku = ?",
                               [one["count"], one["count"] if commit else 0, one["sku"]])
                db.execute("update parts set state = ?, since = ? where id = ?", [wanted, time.time(), id])
            elif part[0] != wanted:
                return {"state": "different", "reason": "it was " + part[0]}
            db.execute("delete from parts where state <> 'prepared' and since < ?", [time.time() - WEEK])
            return {"state": "done"}

        return self.change(end)

    def list(self, call):
        db = self.open()
        rows = db.execute("select id, since from parts where state = 'prepared' and id like ?",
                          [f"dovy-{call['database']}-%"]).fetchall()
        db.close()
        return {"transactions": [{"transaction": i, "seconds": max(0, int(time.time() - s))} for i, s in rows]}


def serve(warehouse, secret, host, port):
    def sign(text):
        return hmac.new(secret, text, hashlib.sha256).hexdigest()

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def do_POST(self):
            body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
            header = self.headers.get("Dovy-Join-Signature", "")
            fields = dict(f.split("=", 1) for f in header.split(",") if "=" in f)
            at = fields.get("t", "")
            right = sign(f"{at}\n{self.path}\n".encode() + body)
            if (not at.isdigit() or abs(time.time() - int(at)) > 300
                    or not hmac.compare_digest(right.encode(), fields.get("v1", "").encode())):
                return self.answer(401, {"error": "wrong signature"})
            name = self.path.removeprefix("/dovy-join/v1/")
            if name not in ("hello", "prepare", "finish", "list"):
                return self.answer(404, {"error": "no such call"})
            try:
                self.answer(200, getattr(warehouse, name)(json.loads(body)), header)
            except (KeyError, TypeError, AttributeError, ValueError) as e:
                self.answer(400, {"error": f"not a call of the protocol: {e!r}"})
            except sqlite3.Error as e:
                self.answer(500, {"error": str(e)})

        def answer(self, status, value, header=None):
            body = json.dumps(value).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            if header:
                self.send_header("Dovy-Join-Signature", sign(header.encode() + bytes([10]) + body))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    ThreadingHTTPServer((host, port), Handler).serve_forever()


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", default="warehouse.db")
    ap.add_argument("--secret-file", required=True)
    ap.add_argument("--listen", default="127.0.0.1:7443")
    a = ap.parse_args()
    with open(a.secret_file, "rb") as f:
        secret = f.read().strip()
    host, port = a.listen.rsplit(":", 1)
    serve(Warehouse(a.data), secret, host, int(port))
