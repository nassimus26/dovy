"""The clients of the live test of security_kerberos: what each one sends,
in /work/NAME, then a real curl against the program's server."""
import os
import subprocess
import sys
import time

import gssapi
from gssapi.raw import RequirementFlag

SPNEGO = gssapi.OID.from_int_seq("1.3.6.1.5.5.2")
KERBEROS = gssapi.OID.from_int_seq("1.2.840.113554.1.2.2")


def write(name, data):
    with open("/work/part", "wb") as f:
        f.write(data)
    os.chmod("/work/part", 0o644)
    os.rename("/work/part", "/work/" + name)


def wait(name):
    for _ in range(600):
        if os.path.exists("/work/" + name):
            with open("/work/" + name, "rb") as f:
                return f.read()
        time.sleep(0.1)
    raise RuntimeError("no " + name)


def sign_in(who, password):
    os.environ["KRB5CCNAME"] = "/tmp/cc-%s-%d" % (who.replace("/", "-"), len(sys.argv))
    subprocess.run(["kinit", who], input=password.encode() + b"\n", check=True, stdout=subprocess.DEVNULL)


def ask(service, mech=SPNEGO, flags=0):
    name = gssapi.Name("HTTP/%s.example.org@EXAMPLE.ORG" % service, gssapi.NameType.kerberos_principal)
    c = gssapi.SecurityContext(name=name, mech=mech, usage="initiate", flags=flags)
    return c, c.step()


if len(sys.argv) > 1:
    sign_in("ana", "ana-test")
    write("old-session", ask("www")[1])
    sys.exit()

sign_in("bob@OTHER.ORG", "bob-test")
write("bob", ask("www")[1])
sign_in("ana@OTHER.ORG", "ana-test")
write("other-ana", ask("www")[1])
sign_in("ana/admin", "ana-test")
write("admin", ask("www")[1])
sign_in("ana", "ana-test")
for name in ["ana", "replayed", "changed", "false", "late", "again"]:
    write(name, ask("www")[1])
write("bare", ask("www", KERBEROS)[1])
write("wiki", ask("wiki")[1])
write("old", ask("old")[1])
context, token = ask("www", flags=RequirementFlag.mutual_authentication)
write("mutual", token)

# A session key by an old cipher, for a ticket by a new one. The library reads
# its settings once, so another process asks.
with open("/etc/krb5.conf") as f:
    settings = f.read()
with open("/tmp/old.conf", "w") as f:
    f.write(settings.replace("[libdefaults]", "[libdefaults]\n    default_tgs_enctypes = arcfour-hmac aes256-cts-hmac-sha1-96"))
subprocess.run([sys.executable, __file__, "old"], env={**os.environ, "KRB5_CONFIG": "/tmp/old.conf"}, check=True)
write("ready", b"")

context.step(wait("reply"))
write("proved", b"yes" if context.complete else b"no")

port = wait("port").decode()
said = []
for user in [["--negotiate", "-u", ":"], []]:
    r = subprocess.run(["curl", "-s", "-i", *user, "--connect-to", "www.example.org:80:host.docker.internal:" + port, "http://www.example.org/me"], capture_output=True, text=True)
    lines = r.stdout.replace("\r", "").split("\n")
    said.append("\n".join(l for l in lines if l.startswith("HTTP/") or l.lower().startswith("www-authenticate") or l == lines[-1]))
write("curl", "\n".join(said).encode())
