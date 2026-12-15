"""Race independent PHP processes against a local mail capture, then time a second delivery."""
from pathlib import Path
import shutil
import subprocess
import tempfile

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    (root / 'www').mkdir()
    shutil.copy(Path(__file__).resolve().parents[1] / 'site/site-mail.php', root / 'www')
    (root / 'mail.sh').write_text('cat >/dev/null\npython3 -c "import time; print(time.time())" >> times\n')
    cmd = ['php', '-d', 'sendmail_path=/bin/sh mail.sh', '-r',
           """require 'www/site-mail.php'; echo (int)siteMail('test@example.org','test','test',$argv[1]==='forum');"""]
    procs = [subprocess.Popen(cmd + ['forum'], cwd=root, stdout=subprocess.PIPE) for _ in range(6)]
    assert sum(int(p.communicate()[0]) for p in procs) == 1
    assert subprocess.check_output(cmd + ['forum'], cwd=root) == b'0'
    assert subprocess.check_output(cmd + ['login'], cwd=root) == b'1'
    first, second = map(float, (root / 'times').read_text().split())
    assert second - first >= 10
    print('Concurrent sends admitted 1 of 6, interval', second - first)
