"""The identity provider of the live test of security_saml.

POST /metadata registers the program; GET /metadata gives the provider's.
GET /sso?SAMLRequest=... answers for `ana` with the SAMLResponse a page would
post, in base64; the header X-Answer says how it is signed.
"""
import base64
import re
import subprocess
import tempfile
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, urlsplit

from saml2 import BINDING_HTTP_POST, BINDING_HTTP_REDIRECT
from saml2.config import IdPConfig
from saml2.metadata import entity_descriptor
from saml2.saml import NAMEID_FORMAT_PERSISTENT, NAMEID_FORMAT_TRANSIENT, NameID
from saml2.server import Server
from saml2.xmldsig import DIGEST_SHA1, DIGEST_SHA256, DIGEST_SHA512, SIG_RSA_SHA1, SIG_RSA_SHA256, SIG_RSA_SHA512

idp = None

TEMPLATE = """<xenc:EncryptedData xmlns:xenc="http://www.w3.org/2001/04/xmlenc#" xmlns:ds="http://www.w3.org/2000/09/xmldsig#" Type="http://www.w3.org/2001/04/xmlenc#Element"><xenc:EncryptionMethod Algorithm="%s"/><ds:KeyInfo><xenc:EncryptedKey><xenc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#rsa-oaep-mgf1p"/><xenc:CipherData><xenc:CipherValue/></xenc:CipherData></xenc:EncryptedKey></ds:KeyInfo><xenc:CipherData><xenc:CipherValue/></xenc:CipherData></xenc:EncryptedData>"""


def server(base, sp):
    with open("/tmp/sp.xml", "wb") as f:
        f.write(sp)
    return Server(config=IdPConfig().load({
        "entityid": base + "/idp",
        "xmlsec_binary": "/usr/bin/xmlsec1",
        "key_file": "/keys/idp.key",
        "cert_file": "/keys/idp.pem",
        "metadata": {"local": ["/tmp/sp.xml"]},
        "service": {"idp": {
            "endpoints": {"single_sign_on_service": [(base + "/sso", BINDING_HTTP_REDIRECT)]},
            "want_authn_requests_signed": True,
            "policy": {"default": {"lifetime": {"minutes": 5}, "attribute_restrictions": None, "name_form": "urn:oasis:names:tc:SAML:2.0:attrname-format:uri"}},
        }},
    }))


def encrypted(xml, method):
    """The one assertion of `xml`, already signed, encrypted by xmlsec1."""
    start = xml.index("<ns1:Assertion") if "<ns1:Assertion" in xml else xml.index("<saml:Assertion")
    prefix = xml[start + 1:start + xml[start:].index(":")]
    end = xml.index("</%s:Assertion>" % prefix) + len("</%s:Assertion>" % prefix)
    # Alone, it declares the prefixes the response declared around it.
    around = re.findall(r'xmlns:\w+="[^"]*"', xml[:xml.index(">", xml.index("Response"))])
    first = xml.index(">", start)
    own = re.findall(r'xmlns:\w+="[^"]*"', xml[start:first])
    alone = xml[start:first] + "".join(" " + d for d in around if d not in own) + xml[first:end]
    with tempfile.NamedTemporaryFile("w", suffix=".xml") as data, tempfile.NamedTemporaryFile("w", suffix=".xml") as template:
        data.write(alone)
        data.flush()
        template.write(TEMPLATE % method)
        template.flush()
        out = subprocess.run(["xmlsec1", "--encrypt", "--pubkey-cert-pem", "/keys/sp.pem", "--session-key", "aes-256", "--xml-data", data.name, template.name], capture_output=True, text=True)
    if out.returncode != 0:
        raise RuntimeError(out.stderr)
    body = out.stdout[out.stdout.index("<xenc:EncryptedData"):]
    return xml[:start] + '<%s:EncryptedAssertion>' % prefix + body.strip() + '</%s:EncryptedAssertion>' % prefix + xml[end:]


class Handler(BaseHTTPRequestHandler):
    def answer(self, status, body):
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

    def do_POST(self):
        global idp
        idp = server("http://" + self.headers["Host"], self.rfile.read(int(self.headers["Content-Length"])))
        self.answer(200, b"registered")

    def do_GET(self):
        try:
            self.get()
        except Exception as e:
            self.answer(400, ("%s: %s" % (type(e).__name__, e)).encode())

    def get(self):
        url = urlsplit(self.path)
        if url.path == "/metadata":
            return self.answer(200, str(entity_descriptor(idp.config)).encode())
        q = {k: v[0] for k, v in parse_qs(url.query).items()}
        asked = idp.parse_authn_request(q["SAMLRequest"], BINDING_HTTP_REDIRECT, relay_state=q.get("RelayState"), sigalg=q.get("SigAlg"), signature=q.get("Signature"))
        how = self.headers.get("X-Answer", "assertion")
        old = how == "sha1"
        strong = how == "sha512"
        to = idp.response_args(asked.message)
        kind = NAMEID_FORMAT_TRANSIENT if how == "transient" else NAMEID_FORMAT_PERSISTENT
        xml = str(idp.create_authn_response(
            identity={"mail": ["ana@example.org"], "displayName": ["Ana <Lima> & \"co\"\n\u00e9t\u00e9"], "eduPersonAffiliation": ["staff", "admin"]},
            name_id=NameID(format=kind, text="ana-1"),
            authn={"class_ref": "urn:oasis:names:tc:SAML:2.0:ac:classes:Password", "authn_auth": "test"},
            sign_response=how in ("response", "both"),
            sign_assertion=how not in ("response", "unsigned"),
            sign_alg=SIG_RSA_SHA1 if old else SIG_RSA_SHA512 if strong else SIG_RSA_SHA256,
            digest_alg=DIGEST_SHA1 if old else DIGEST_SHA512 if strong else DIGEST_SHA256,
            **to))
        if how == "encrypted":
            xml = encrypted(xml, "http://www.w3.org/2009/xmlenc11#aes256-gcm")
        if how == "encrypted-cbc":
            xml = encrypted(xml, "http://www.w3.org/2001/04/xmlenc#aes256-cbc")
        self.answer(200, base64.b64encode(xml.encode()))


HTTPServer(("0.0.0.0", 8080), Handler).serve_forever()
