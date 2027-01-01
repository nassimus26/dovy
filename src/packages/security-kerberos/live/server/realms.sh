#!/bin/sh
# Two realms, EXAMPLE.ORG and OTHER.ORG, which the first trusts, their
# services' keytabs in /work, and what clients send, by client.py.
set -e
export KRB5_CONFIG=/etc/krb5.conf KRB5_KDC_PROFILE=/etc/kdc.conf
cat > /etc/krb5.conf <<'C'
[libdefaults]
    default_realm = EXAMPLE.ORG
    dns_lookup_kdc = false
    dns_lookup_realm = false
    rdns = false
    dns_canonicalize_hostname = false
    allow_rc4 = true
    allow_weak_crypto = true
[realms]
    EXAMPLE.ORG = {
        kdc = 127.0.0.1:88
    }
    OTHER.ORG = {
        kdc = 127.0.0.1:89
    }
[domain_realm]
    .example.org = EXAMPLE.ORG
[capaths]
    OTHER.ORG = {
        EXAMPLE.ORG = .
    }
C
cat > /etc/kdc.conf <<'C'
[realms]
    EXAMPLE.ORG = {
        database_name = /srv/example
        key_stash_file = /srv/example.stash
        kdc_ports = 88
        kdc_tcp_ports = 88
        supported_enctypes = aes256-cts-hmac-sha1-96:normal aes128-cts-hmac-sha256-128:normal arcfour-hmac:normal
    }
    OTHER.ORG = {
        database_name = /srv/other
        key_stash_file = /srv/other.stash
        kdc_ports = 89
        kdc_tcp_ports = 89
        supported_enctypes = aes256-cts-hmac-sha1-96:normal
    }
C
for realm in EXAMPLE.ORG OTHER.ORG; do
    kdb5_util -r $realm create -s -P master-test > /dev/null 2>&1
done
k() { kadmin.local -r "$1" -q "$2" > /dev/null; }
k EXAMPLE.ORG "addprinc -pw ana-test ana"
k EXAMPLE.ORG "addprinc -pw ana-test ana/admin"
k OTHER.ORG "addprinc -pw bob-test bob"
k OTHER.ORG "addprinc -pw ana-test ana"
for realm in EXAMPLE.ORG OTHER.ORG; do
    k $realm "addprinc -pw trust-test -e aes256-cts-hmac-sha1-96:normal krbtgt/EXAMPLE.ORG@OTHER.ORG"
done
strong=aes256-cts-hmac-sha1-96:normal,aes128-cts-hmac-sha256-128:normal
for host in www wiki; do
    k EXAMPLE.ORG "addprinc -randkey -e $strong HTTP/$host.example.org"
done
k EXAMPLE.ORG "setstr HTTP/www.example.org session_enctypes arcfour-hmac,aes256-cts-hmac-sha1-96"
k EXAMPLE.ORG "addprinc -randkey -e arcfour-hmac:normal HTTP/old.example.org"
k EXAMPLE.ORG "ktadd -norandkey -k /work/www.keytab HTTP/www.example.org HTTP/wiki.example.org"
k EXAMPLE.ORG "ktadd -norandkey -k /work/old.keytab HTTP/old.example.org"
# The keys of a service that has the same name in somebody else's realm.
printf 'addent -password -p HTTP/www.example.org@EXAMPLE.ORG -k 1 -e aes256-cts-hmac-sha1-96\nguess-test\nwkt /work/false.keytab\nquit\n' | ktutil > /dev/null
chmod 644 /work/*.keytab
krb5kdc -r EXAMPLE.ORG -r OTHER.ORG
exec python3 /client.py
