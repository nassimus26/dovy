"""Exercise the Dovy forum on loopback with isolated SQLite and captured mail."""
import http.cookiejar
import http.client
import re
import shutil
import socket
import sqlite3
import subprocess
import tempfile
import time
import urllib.request
from urllib.error import HTTPError
from urllib.parse import urlencode
from pathlib import Path

site = Path(__file__).resolve().parents[1] / 'site'


homepage = (site / 'index.html').read_text()
assert 'href="/community/">Explore discussions</a>' in homepage
assert 'community.php' not in homepage


def client():
    return urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))


def visit(browser, path='', **params):
    data = urlencode(params).encode() if params else None
    with browser.open(base + path, data, timeout=18) as response:
        return response.read().decode()


def post(browser, action, path='', **values):
    page = visit(browser, path)
    csrf = re.search('name="csrf" value="([a-f0-9]+)"', page)[1]
    if action == 'confirm':
        values['challenge'] = re.search('name="challenge" value="([a-f0-9]+)"', page)[1]
    return visit(browser, csrf=csrf, action=action, **values)


def forbidden(fn, *args, **kwargs):
    try:
        fn(*args, **kwargs)
    except HTTPError as err:
        assert err.code == 403
    else:
        raise AssertionError('Expected access denied')


def advance_slot():
    # Simulate elapsed time only in this test's isolated quota ledger.
    ledger = root / '.dovy-mail/quota.sqlite'
    if ledger.exists():
        with sqlite3.connect(ledger) as quota:
            quota.execute('UPDATE attempt SET at=at-11')


def login(browser, email, handle):
    advance_slot()
    assert 'Check your inbox' in post(browser, 'email', '?join', email=email)
    key = re.findall(r'community/(\?key=[a-f0-9]+)', mail.read_text())[-1]
    assert email in visit(browser, key)
    assert 'Sign out @' + handle in post(browser, 'confirm', '?confirm', handle=handle)
    assert 'expired' in visit(client(), key)


with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    www = root / 'www'
    www.mkdir()
    shutil.copy(site / 'community-url.php', www)
    (root / '.dovy-owner-email').write_text('owner@example.org\n')
    shutil.copy(site / 'site-mail.php', www)
    shutil.copy(site / 'community.php', www)
    mail = root / 'outbox'
    capture = root / 'mail.sh'
    capture.write_text('cat >> "' + str(mail) + '"\n')
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        host = '127.0.0.1:' + str(sock.getsockname()[1])
    base = 'http://' + host + '/community/'
    server = subprocess.Popen(['php','-d',f'sendmail_path=/bin/sh "{capture}"','-S',host,'-t',str(www),str(www / 'community.php')],
                              stderr=subprocess.DEVNULL)
    try:
        author, reader, mod = client(), client(), client()
        for _ in range(60):
            try:
                assert 'No discussions here yet' in visit(reader)
                break
            except OSError:
                time.sleep(.05)
        try:
            visit(reader, action='topic', csrf='bad')
            raise AssertionError('missing CSRF rejection')
        except HTTPError as err:
            assert err.code == 403
        assert 'Sign in to participate' in post(reader, 'topic', '?join', title='No access')
        login(author, 'one@example.org', 'Reader_one')
        thread = post(author, 'topic', '?new', title='Dovy <script>', body='print("<test>")', category='perf')
        assert '&lt;test&gt;' in thread
        assert 'rel="canonical" href="https://dovy.cc/community/1-dovy-script/"' in thread
        assert 'href="/community/1-dovy-script/"' in visit(reader)
        def check_route(path, status, target=None):
            conn = http.client.HTTPConnection(host, timeout=5)
            conn.request('GET', path)
            response = conn.getresponse()
            assert response.status == status, (path, response.status)
            assert response.getheader('Location') == target
            conn.close()

        for page in (visit(reader), thread):
            assert 'href="/style.css"' in page and 'href="/community.css"' in page
            assert 'src="/community-theme.js"' in page and 'src="/common.js"' in page
        assert 'community.php' not in thread
        assert 'action="/community/"' in thread
        check_route('/community.php', 301, '/community/')
        check_route('/community.php?join', 302, '/community/?join')
        check_route('/community.php?topic=1&page=1', 301, '/community/1-dovy-script/')
        check_route('/community/1-old-name/', 301, '/community/1-dovy-script/')
        check_route('/community/1-dovy-script/', 200)
        check_route('/community/1-dovy-script/?page=2', 404)
        check_route('/community/99-missing/', 404)
        assert 'Dovy &lt;script&gt;' in visit(reader, '?category=perf')
        assert 'Dovy &lt;script&gt;' not in visit(reader, '?category=db')
        assert 'one@example.org' not in visit(reader, '?topic=1')
        login(reader, 'two@example.org', 'Reader_two')
        assert 'A reply' in post(reader, 'reply', '?topic=1', id=1, body='A reply')
        assert 'Remove vote · 1' in post(reader, 'vote', '?topic=1', id=1)
        assert 'Upvote · 0' in post(reader, 'vote', '?topic=1', id=1)
        post(reader, 'save', '?topic=1', id=1)
        assert 'Dovy &lt;script&gt;' in visit(reader, '?saved')
        assert 'No saved discussions' in visit(author, '?saved')
        try:
            post(reader, 'delete', '?topic=1', id=1)
            raise AssertionError('unauthorized deletion')
        except HTTPError as err:
            assert err.code == 403
        post(author, 'report', '?topic=1', id=2)
        login(mod, 'owner@example.org', 'Review_team')
        forbidden(visit, reader, '?admin')
        forbidden(post, reader, 'grant', id=2)
        forbidden(post, mod, 'revoke', id=3)
        members = visit(mod, '?admin&find=two')
        assert 'Reader_two' in members and 'Reader_one' not in members
        assert 'Granted forum admin' in post(mod, 'grant', '?admin', id=2)
        assert 'Verified members' not in visit(reader, '?admin')
        forbidden(post, reader, 'grant', id=1)
        forbidden(post, reader, 'revoke', id=3)
        assert 'A reply' in visit(reader, '?reports')
        assert 'A reply' not in post(reader, 'dismiss', '?reports', id=2)
        post(author, 'reply', '?topic=1', id=1, body='Remove me')
        assert 'Remove me' not in post(reader, 'delete', '?topic=1', id=3)
        assert 'Revoked forum admin' in post(mod, 'revoke', '?admin', id=2)
        forbidden(visit, reader, '?reports')
        forbidden(post, reader, 'delete', id=1)
        post(author, 'report', '?topic=1', id=2)
        assert 'A reply' in visit(mod, '?reports')
        assert 'A reply' not in post(mod, 'delete', '?reports', id=2)
        assert 'No discussions here yet' in post(mod, 'delete', '?topic=1', id=1)
        assert 'Sign in' in post(reader, 'logout')
        login(reader, 'two@example.org', 'Reader_two')
        assert 'Dovy &lt;script&gt;' not in visit(reader, '?settings')
        mail.write_text('')
        created = post(author, 'topic', '?new', title='Collections', body='Question', category='design')
        assert 'Unsubscribe from emails' in created and not mail.read_text()
        topic = re.search(r'<article id="p(\d+)"', created)[1]
        path = '?topic=' + topic

        def reply(who, recipients):
            advance_slot()
            mail.write_text('')
            page = post(who, 'reply', path, id=topic, body='Follow-up')
            if len(recipients) > 1:
                assert mail.read_text().count('To: ') == 1
                advance_slot()
                visit(reader)
            messages = mail.read_text()
            assert sorted(re.findall(r'^To: (.+)$', messages, re.M)) == sorted(recipients), messages
            if recipients:
                assert '/community/' + topic + '-collections/#p' in messages and '?settings' in messages
            return page

        assert 'Unsubscribe from emails' in reply(reader, ['one@example.org'])
        assert 'Collections' in visit(reader, '?settings')
        reply(author, ['two@example.org'])
        assert 'Subscribe by email' in post(reader, 'unsubscribe', path, id=topic)
        assert 'Subscribe by email' in reply(reader, ['one@example.org'])
        reply(author, [])
        post(reader, 'subscribe', path, id=topic)
        assert 'Automatic subscriptions · Off' in post(reader, 'auto_off', '?settings')
        reply(author, ['two@example.org'])
        assert 'Collections' not in post(reader, 'unsubscribe', '?settings', id=topic, **{'from':'settings'})
        assert 'Subscribe by email' in post(reader, 'topic', '?new', title='Other', body='Test', category='db')
        post(mod, 'auto_off', '?settings')
        assert 'Subscribe by email' in reply(mod, ['one@example.org'])
        post(mod, 'auto_on', '?settings')
        assert 'Unsubscribe from emails' in reply(mod, ['one@example.org'])
        reply(reader, ['one@example.org', 'owner@example.org'])
        mail.write_text('')
        post(reader, 'reply', path, id=topic, body='First queued reply')
        post(reader, 'reply', path, id=topic, body='Latest queued reply')
        post(mod, 'unsubscribe', path, id=topic)
        assert not mail.read_text()
        with sqlite3.connect(root / '.dovy-community/forum.sqlite') as forum:
            assert forum.execute('SELECT count(*) FROM pending_mail').fetchone()[0] == 1
        with sqlite3.connect(root / '.dovy-mail/quota.sqlite') as quota:
            quota.execute('DELETE FROM attempt')
            quota.executemany('INSERT INTO attempt VALUES (?)', [(time.time()-30,)] * 120)
        visit(reader)
        assert not mail.read_text()
        assert 'Check your inbox' in post(reader, 'email', '?join', email='reserved@example.org')
        with quota:
            quota.executemany('INSERT INTO attempt VALUES (?)', [(time.time()-30,)] * 38)
        advance_slot()
        assert 'Check your inbox' in post(reader, 'email', '?join', email='limit@example.org')
        assert 'could not be sent' in post(reader, 'email', '?join', email='blocked@example.org')
        assert 'blocked@example.org' not in mail.read_text()
        assert quota.execute('SELECT count(*) FROM attempt').fetchone()[0] == 160
        with quota:
            quota.execute('UPDATE attempt SET at=at-86401 WHERE rowid IN (SELECT rowid FROM attempt LIMIT 41)')
        advance_slot()
        visit(reader)
        assert 'To: one@example.org' in mail.read_text()
        assert 'To: owner@example.org' not in mail.read_text()
        with forum:
            forum.executemany('INSERT INTO post(author,parent,body,created) VALUES (1,?,?,?)',
                              [(topic, 'Test pagination', int(time.time()))] * 31)
        page_two = '/community/' + topic + '-collections/?page=2'
        check_route('/community.php' + path + '&page=2', 301, page_two)
        check_route(page_two, 200)
        assert page_two in visit(reader, path)
        assert not (root / '.dovy-newsletter').exists()
        print('Community checks passed')
    finally:
        server.terminate()
        server.wait()
