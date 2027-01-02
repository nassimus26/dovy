# Two realms of MIT Kerberos and their clients, for the live test of
# security_kerberos.
FROM debian:trixie-slim
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends krb5-kdc krb5-admin-server krb5-user python3-gssapi curl && rm -rf /var/lib/apt/lists/*
COPY realms.sh client.py /
CMD ["sh", "/realms.sh"]
