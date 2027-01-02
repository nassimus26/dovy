#!/bin/sh
# OpenLDAP with TLS, a password policy
# and a few people, for the live test of packages/security-ldap.
set -e
mkdir -p /srv/db /run/slapd && cd /srv
cat > slapd.conf <<'C'
include /etc/ldap/schema/core.schema
include /etc/ldap/schema/cosine.schema
include /etc/ldap/schema/inetorgperson.schema
modulepath /usr/lib/ldap
moduleload back_mdb
moduleload ppolicy
pidfile /run/slapd/slapd.pid
TLSCACertificateFile /tls/ca.pem
TLSCertificateFile /tls/server.pem
TLSCertificateKeyFile /tls/server.key
allow bind_anon_cred bind_anon_dn
database mdb
maxsize 10485760
suffix "dc=example,dc=org"
rootdn "cn=root,dc=example,dc=org"
rootpw root-test
directory /srv/db
overlay ppolicy
ppolicy_default "cn=policy,dc=example,dc=org"
access to attrs=userPassword by anonymous auth by self write by * none
access to * by dn.exact="cn=app,dc=example,dc=org" read by self read by * none
C
cat > data.ldif <<'C'
dn: dc=example,dc=org
objectClass: domain
dc: example

dn: cn=app,dc=example,dc=org
objectClass: applicationProcess
objectClass: simpleSecurityObject
cn: app
userPassword: app-test

dn: cn=policy,dc=example,dc=org
objectClass: device
objectClass: pwdPolicy
cn: policy
pwdAttribute: userPassword
pwdMustChange: TRUE

dn: ou=people,dc=example,dc=org
objectClass: organizationalUnit
ou: people

dn: uid=ana,ou=people,dc=example,dc=org
objectClass: inetOrgPerson
uid: ana
cn: Ana Lima
sn: Lima
userPassword: ana-test

dn: cn=Lee\2C Bo \28ops\29,ou=people,dc=example,dc=org
objectClass: inetOrgPerson
uid: bo
cn: Lee, Bo (ops)
sn: Lee
userPassword: bo-test

dn: uid=twin,ou=people,dc=example,dc=org
objectClass: inetOrgPerson
uid: twin
cn: One
sn: One
userPassword: twin-test

dn: cn=other,ou=people,dc=example,dc=org
objectClass: inetOrgPerson
uid: twin
cn: other
sn: Two
userPassword: twin-test

dn: uid=new,ou=people,dc=example,dc=org
objectClass: inetOrgPerson
uid: new
cn: New
sn: New
userPassword: new-test
pwdReset: TRUE

dn: ou=groups,dc=example,dc=org
objectClass: organizationalUnit
ou: groups

dn: cn=Admins,ou=groups,dc=example,dc=org
objectClass: groupOfNames
cn: Admins
member: uid=ana,ou=people,dc=example,dc=org

dn: cn=ops,ou=groups,dc=example,dc=org
objectClass: groupOfNames
cn: ops
member: cn=Lee\2C Bo \28ops\29,ou=people,dc=example,dc=org
member: uid=ana,ou=people,dc=example,dc=org
C
slapadd -f slapd.conf -l data.ldif
exec slapd -f slapd.conf -h "ldap://0.0.0.0:389 ldaps://0.0.0.0:636" -d 256
