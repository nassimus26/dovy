# An identity provider for the live test of security_saml: pysaml2, which
# signs and encrypts with xmlsec1.
FROM python:3.13-slim
RUN apt-get update && apt-get install -y --no-install-recommends xmlsec1 && rm -rf /var/lib/apt/lists/* && pip install --no-cache-dir pysaml2==7.5.4
COPY idp.py /idp.py
CMD ["python", "/idp.py"]
