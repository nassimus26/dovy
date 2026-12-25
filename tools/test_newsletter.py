"""Run with python3 tools/test_newsletter.py. No external email or HTTP requests."""
import http.cookiejar
import os
from pathlib import Path
import re
import shutil
import socket
import sqlite3
import subprocess
import tempfile
import time
import urllib.parse
import urllib.request
from urllib.error import HTTPError

site = Path(__file__).resolve().parents[1] / 'site'
for page in site.rglob('*.html'):
    if '<footer class="foot">' not in page.read_text():
        continue  # a redirect, such as poc.html
    footer = page.read_text().split('<footer class="foot">')[1]
    assert 'newsletter.html' in footer and 'PLTyw69B0UlOQ&amp;si=RRpnyJmNOKU2Gjan' in footer, page

def browser():
    return urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))

def visit(client, path='', **params):
    data = urllib.parse.urlencode(params).encode() if params else None
    with client.open(urllib.parse.urljoin(base, path) if path else base, data, timeout=18) as r:
        return r.read().decode()

def post(client, path, **params):
    form = visit(client, path)
    csrf = re.search('name="csrf" value="([a-f0-9]+)"', form)[1]
    return visit(client, path, csrf=csrf, **params)

def link():
    return re.findall(r'https://dovy.cc/(newsletter(?:-admin)?[.]php\?key=[a-f0-9]+)', mail.read_text())[-1]

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    www = root / 'www'
    www.mkdir()
    shutil.copy(site / 'community-url.php', www)
    (root / '.dovy-owner-email').write_text('owner@example.org\n')
    shutil.copy(site / 'site-mail.php', www)
    (www / 'community').mkdir()
    shutil.copy(site / 'community.php', www)
    (www / 'community/index.php').write_text("<?php require dirname(__DIR__).'/community.php';")
    shutil.copy(site / 'newsletter.php', www)
    shutil.copy(site / 'download-stats.php', www)
    shutil.copy(site / 'download.php', www)
    shutil.copy(site / 'newsletter-admin.php', www)
    shutil.copytree(site / 'DvAdmin', www / 'DvAdmin')
    shutil.copytree(site / 'DovyAdmin', www / 'DovyAdmin')
    mail = root / 'outbox'
    capture = root / 'capture.sh'
    capture.write_text('cat >> "' + str(mail) + '"\n')
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        host = '127.0.0.1:' + str(sock.getsockname()[1])
    base = 'http://' + host + '/newsletter.php'
    server = subprocess.Popen(['php','-d',f'sendmail_path=/bin/sh "{capture}"','-S',host,'-t',str(www)], stderr=subprocess.DEVNULL,
        env={**os.environ, 'DOVY_OFFLINE': '1'})
    try:
        reader, owner = browser(), browser()
        for _ in range(50):
            try:
                visit(reader)
                break
            except OSError:
                time.sleep(.05)
        address = 'reader@example.org'
        assert 'valid email' in visit(reader,email='invalid')
        assert 'Check your email' in visit(reader,email=address)
        signup = link()
        assert 'Confirm subscription' in visit(reader,signup)
        with sqlite3.connect(root / '.dovy-newsletter/news.sqlite') as db:
            assert db.execute('select count(*) from subscriber').fetchone()[0] == 0
        try:
            visit(reader,signup,csrf='invalid')
            raise AssertionError('missing CSRF validation')
        except HTTPError as ex:
            assert ex.code == 403
        assert 'subscribed to' in post(reader,signup)
        assert 'invalid' in visit(reader,signup)
        assert 'Check your email' in visit(reader,email=address.upper())
        assert 'subscribed to' in post(reader,link())
        assert address not in visit(reader,'?admin')
        login_page = '/DvAdmin/'
        assert 'current-password' in visit(owner, '/DovyAdmin/')
        password = 'local-test-only'
        subprocess.run(['php','-r','file_put_contents($argv[1], password_hash($argv[2], PASSWORD_DEFAULT));',
                        str(root / '.dovy-newsletter/admin.hash'),password],check=True)
        client = browser()
        assert 'current-password' in visit(client,login_page)
        assert 'Incorrect' in post(client,login_page, username='dvAdmin', password=password)
        assert 'Incorrect' in post(client,login_page, username='DvAdmin', password='wrong')
        dashboard = post(client,login_page,username='DvAdmin',password=password)
        assert address in dashboard and 'community/?admin' in dashboard
        forum = '/community/?admin'
        assert 'Verified members' in visit(client,forum)
        with sqlite3.connect(root / '.dovy-community/forum.sqlite') as forum_db:
            forum_db.execute("INSERT INTO member(email,handle) VALUES ('member@example.org','Test_member')")
        assert 'Granted forum admin rights to @Test_member' in post(client,forum,action='grant',id=1)
        assert 'Revoked forum admin rights for @Test_member' in post(client,forum,action='revoke',id=1)
        # The owner sees each member's email and finds a member by it; nobody else does.
        members = visit(client,forum)
        assert 'mailto:member@example.org' in members
        assert '@Test_member' in visit(client,forum + '&find=member%40example')
        assert '@Test_member' not in visit(client,forum + '&find=nobody%40example')
        # The owner removes a topic from the list, with its replies.
        with sqlite3.connect(root / '.dovy-community/forum.sqlite') as forum_db:
            category = re.search(r'category=([a-z0-9-]+)', visit(browser(),'/community/'))[1]
            forum_db.execute("INSERT INTO post(id,author,parent,category,title,body,created) VALUES (1,1,NULL,?,'Spam topic','buy',1)",[category])
            forum_db.execute("INSERT INTO post(id,author,parent,category,title,body,created) VALUES (2,1,1,?,NULL,'a reply',2)",[category])
        listing = visit(client,'/community/')
        assert 'Spam topic' in listing and 'Remove topic' in listing and 'mailto:member@example.org' in listing
        public = visit(browser(),'/community/')
        assert 'Spam topic' in public and 'Remove topic' not in public and 'member@example.org' not in public
        assert 'member@example.org' not in visit(browser(),'/community/1-spam-topic')
        assert 'mailto:member@example.org' in visit(client,'/community/1-spam-topic')
        # A post's links and light formatting become tags; anything else stays text.
        with sqlite3.connect(root / '.dovy-community/forum.sqlite') as forum_db:
            forum_db.execute("UPDATE post SET body=? WHERE id=2",["Read the [guide](../docs/ai/dovy-essentials.md), **bold**, `x<y`, https://dovy.cc/a. <script>x</script> [bad](javascript:alert(1))"])
        topic = visit(browser(),'/community/1-spam-topic')
        assert '<a href="/docs/ai/dovy-essentials.md" rel="nofollow ugc noopener">guide</a>' in topic
        assert '<strong>bold</strong>' in topic and '<code>x&lt;y</code>' in topic
        assert '<a href="https://dovy.cc/a" rel="nofollow ugc noopener">https://dovy.cc/a</a>.' in topic
        assert '<script>x</script>' not in topic and 'href="javascript' not in topic
        assert 'Removed.' in post(client,'/community/',action='delete',id=1)
        assert 'Spam topic' not in visit(client,'/community/')
        with sqlite3.connect(root / '.dovy-community/forum.sqlite') as forum_db:
            assert forum_db.execute('select count(*) from post').fetchone()[0] == 0
        assert address not in visit(browser(),login_page)
        assert 'current-password' in post(client,login_page)
        try:
            visit(client,'/community/?admin')
            raise AssertionError('Forum access survived site logout')
        except HTTPError as err:
            assert err.code == 403
        admin = visit(owner,'newsletter-admin.php')
        assert 'Email me a sign-in link' in admin and 'Subscribe' not in admin and 'type="email"' not in admin
        sent = post(owner,'newsletter-admin.php',email=address)
        assert 'sent to the site owner' in sent and 'Subscribe' not in sent
        assert 'To: owner@example.org' in mail.read_text()
        assert 'From: Dovy <nmoualek@dovy.cc>' in mail.read_text()
        login = link()
        assert login.startswith('newsletter-admin.php?key=')
        assert '>Sign in<' in visit(owner,login)
        assert post(owner,login).count(address) == 1
        assert 'invalid' in visit(reader,login)
        # Download statistics: counted without an address, shown to the owner only.
        count = 'http://' + host + '/download.php?count=1&f='
        assert urllib.request.urlopen(count + 'dovy-linux-x64.tar.gz&v=v0.5.0').status == 204
        assert urllib.request.urlopen(count + 'dovy-macos-arm64.tar.gz').status == 204
        assert urllib.request.urlopen(count + 'SHA256SUMS').status == 204  # not counted
        for bad in ('evil.exe', '..%2Fnews.sqlite', 'dovy.vsix&v=%2F%2Fexample.org'):
            try:
                urllib.request.urlopen(count + bad)
                raise AssertionError(bad)
            except HTTPError as refused:
                assert refused.code == 404
        counted = sqlite3.connect(root / '.dovy-newsletter/downloads.sqlite').execute(
            'select asset, version, os, arch, country, source, n from download order by asset').fetchall()
        assert counted == [('dovy-linux-x64.tar.gz', 'v0.5.0', 'linux', 'x64', '', 'installer', 1),
                           ('dovy-macos-arm64.tar.gz', 'latest', 'macos', 'arm64', '', 'installer', 1)], counted
        assert 'By operating system' not in visit(reader,'?admin&downloads')
        stats = visit(owner,'?admin&downloads')
        assert 'By operating system' in stats and 'By country' in stats and '2 downloads counted' in stats
        assert 'No country list is loaded yet' in stats
        assert address not in visit(owner,'?admin&find=other')
        assert 'Check your email' in post(reader,'?unsubscribe',email=address)
        leave = link()
        assert 'Confirm unsubscription' in visit(reader,leave)
        assert address in visit(owner,'?admin')
        assert 'unsubscribed' in post(reader,leave)
        assert address not in visit(owner,'?admin')
        assert 'current-password' in post(owner,'?admin')
        assert 'Check your email' in visit(reader,email=address)
        with db:
            db.execute('update invitation set expires=0')
        assert 'expired' in visit(reader,link())
        assert 'Too many' in visit(reader,email=address)
        print('Newsletter, download statistics and footer tests passed')
    finally:
        server.terminate()
        server.wait()
