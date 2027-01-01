#!/usr/bin/env python3
"""Compare `dovyc mir-lower` with `DOVY_MIR_RAW=1 dovy mir-text`, function by function."""
import os, re, subprocess, sys, hashlib, collections
ROOT = os.environ.get('DOVY_ROOT', '/home/user/dovy')
DOVY = os.environ.get('DOVY_BIN', ROOT + '/target/release/dovy')
DOVYC = os.environ.get('DOVYC_BIN', ROOT + '/compiler/target/dev/dovyc')
# TESTS=1: projects as `dovy test` lowers them, without the runner.
TESTS = bool(os.environ.get('TESTS'))

def rust(path):
    key = hashlib.sha1((os.path.abspath(path) + path + str(os.path.getmtime(path)) + str(TESTS)).encode()).hexdigest()
    c = '/tmp/lw/cache/' + key
    if os.path.exists(c):
        return open(c).read()
    env = dict(os.environ, DOVY_MIR_RAW='1', DOVY_VERIFY_MIR='0')
    r = subprocess.run([DOVY, 'mir-text'] + (['--tests'] if TESTS else []) + [path], capture_output=True, text=True, env=env, cwd=ROOT)
    out = r.stdout if r.returncode == 0 else ''
    open(c, 'w').write(out)
    return out

def dovyc(path, want=''):
    name = os.path.basename(path.rstrip('/'))
    name = name[:-5] if name.endswith('.dovy') else name
    if name == 'main':
        name = os.path.basename(os.path.dirname(path))
    # The program's name is the one the Rust compiler gave it, read from
    # its first symbol (`_DV<length><name>...`).
    m = re.search(r'^fn \S+ x((?:[0-9a-f]{2})+) ', want, re.M)
    m = re.match(r'_DV(\d+)', bytes.fromhex(m.group(1)).decode(errors='replace')) if m else None
    if m:
        sym = bytes.fromhex(re.search(r'^fn \S+ x((?:[0-9a-f]{2})+) ', want, re.M).group(1)).decode(errors='replace')
        name = sym[m.end():m.end() + int(m.group(1))]
    cmd = [DOVYC, 'mir-lower', 'src/compiler-rs/dovy_hir/src', path, name]
    if os.path.isdir(os.path.join(ROOT, path)) or re.search(r'^import ', open(os.path.join(ROOT, path)).read(), re.M):
        # With imports: the unit `dovy unit` writes, its dependencies included.
        out = '/tmp/lw/units/' + name
        if not (os.environ.get('KEEP') and os.path.exists(out + '/layout.txt')):
            subprocess.run(['rm', '-rf', out])
            u = subprocess.run([DOVY, 'unit'] + ([] if TESTS else ['--build']) + [path, out], capture_output=True, text=True, cwd=ROOT)
            if u.returncode:
                return '', 'dovy unit: ' + (u.stderr.strip().splitlines() or [''])[-1]
        cmd = [DOVYC, 'unit-test-mir-lower' if TESTS else 'unit-mir-lower', 'src/compiler-rs/dovy_hir/src', out, name]
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=600, cwd=ROOT)
    except subprocess.TimeoutExpired:
        return '', 'timeout'
    return r.stdout, (r.stderr.strip().splitlines() or [''])[-1] if r.returncode else ''

def dec(w):
    try:
        return bytes.fromhex(w[1:]).decode(errors='replace')
    except ValueError:
        return w

class Prog:
    def __init__(self, text):
        self.data, self.layouts, self.funcs, self.syms, self.infos = [], [], [], [], []
        self.vtables = []
        cur = None
        for line in text.splitlines():
            w = line.split(' ')
            if w[0] == 'data':
                self.data.append(w[1])
            elif w[0] == 'layout':
                self.layouts.append('/'.join(w[1:5]))
            elif w[0] == 'vtable':
                # The type's number and the trait type's key depend on what was made before.
                self.vtables.append((w[2], [int(x) for x in w[4:]]))
            elif w[0] == 'typeinfo':
                self.infos.append(w[1])
            elif w[0] == 'fn':
                w = w[:2] + [' '.join(w[2:len(w) - 11])] + w[len(w) - 11:]
                sym = re.sub(r'\d+((?:drop|trace|retain|close|eq|hash)\$\$)\d+(\$\$)', r'\1\2', dec(w[2]))
                # The function a task's fiber starts in is numbered: named by its task type.
                if re.search(r'\d+task\$\$\d+$', sym):
                    sym = re.sub(r'\d+task\$\$\d+$', 'task$$', sym) + dec(w[1])
                w[2] = sym
                line = ' '.join(w)
                cur = [line]
                self.syms.append(sym)
            elif cur is not None:
                cur.append(line)
                if w[0] == 'end':
                    self.funcs.append(cur)
                    cur = None
        # The glue of a closure's block is numbered by its function: name it by what it does.
        for i, f in enumerate(self.funcs):
            m = re.fullmatch(r'(.*?)\d+((?:drop|trace)\$\$env\$\$)\d+', self.syms[i]) if i < len(self.syms) else None
            if m:
                h = hashlib.sha1('\n'.join(self.norm(f[1:])).encode()).hexdigest()[:12]
                w = f[0].split(' ')
                old = self.syms[i]
                self.syms[i] = m.group(1) + m.group(2) + h
                f[0] = f[0].replace(' ' + old + ' ', ' ' + self.syms[i] + ' ', 1)

    def norm_word(self, w):
        def agg(m):
            i = int(m.group(2))
            return m.group(1) + '<' + (self.layouts[i] if i < len(self.layouts) else '?') + '>'
        w = re.sub(r'\b(agg|value|class)(\d+)\b', agg, w)
        m = re.fullmatch(r'data\.(\d+)', w)
        if m:
            return 'data<' + self.data[int(m.group(1))] + '>'
        m = re.fullmatch(r'dataat\.(\d+)\.(\d+)', w)
        if m:
            return 'dataat<' + self.data[int(m.group(1))] + '>.' + m.group(2)
        m = re.fullmatch(r'typeinfo\.(\d+)', w)
        if m:
            return 'typeinfo<' + (self.infos[int(m.group(1))] if int(m.group(1)) < len(self.infos) else '?') + '>'
        m = re.fullmatch(r'func\.(\d+)', w)
        if m:
            return 'func<' + self.sym(int(m.group(1))) + '>'
        m = re.fullmatch(r'vtable\.(\d+)', w)
        if m and int(m.group(1)) < len(self.vtables):
            off, fs = self.vtables[int(m.group(1))]
            return 'vtable<' + off + ';' + ';'.join(self.sym(f) for f in fs) + '>'
        return w

    def sym(self, i):
        return self.syms[i] if i < len(self.syms) else '?'

    def site(self, w):
        return 'site<' + (self.data[int(w)] if w.isdigit() and int(w) < len(self.data) else w) + '>'

    def norm(self, lines):
        out = []
        cells = {}
        self.ids = []
        for line in lines:
            w = line.split(' ')
            # The cell of a `lazy let` is numbered by the getters made before.
            w = ['global<%d>' % cells.setdefault(x, len(cells)) if re.fullmatch(r'global\.\d+', x) else x for x in w]
            if w[0] == 'vcall':
                w[2] = '_'
            if w[0] == 's':
                k = w[5]
                if k == 'assign' and w[7] in ('bin', 'un', 'cast'):
                    w[-1] = self.site(w[-1])
                # The number of a type in a test of what a trait object holds
                # depends on what was made before: checked to be one number
                # for one number through the program.
                m = re.fullmatch(r'int\.(\d+)\.ptr', w[-2]) if k == 'assign' and w[7:10] == ['bin', 'Eq', 'u64'] and w[-1] == 'site<x>' and re.fullmatch(r'=d\d+\.0\.ptr', w[10]) else None
                if m:
                    self.ids.append(m.group(1))
                    w[-2] = 'typeid'
                if k == 'call' and w[7] == 'func':
                    w[8] = '<' + self.sym(int(w[8])) + '>'
            elif w[0] == 'term' and w[1] in ('fail', 'trap'):
                w[-1] = self.site(w[-1])
            out.append(' '.join(self.norm_word(x) for x in w))
        return out

def compare(path, verbose=False):
    want = rust(path)
    if not want:
        return None
    got, err = dovyc(path, want)
    a, b = Prog(want), Prog(got)
    mine = {}
    def symbol(line):
        w = line.split(' ')
        return ' '.join(w[2:len(w) - 11])
    for f in b.funcs:
        mine.setdefault(symbol(f[0]), []).append(f)
    res = dict(total=len(a.funcs), same=0, whole=want == got, err=err, why=collections.Counter(), diff=[])
    theirs = {symbol(f[0]) for f in a.funcs}
    ids, back = {}, {}
    for f in b.funcs:
        if '$$env$$' in symbol(f[0]) and symbol(f[0]) not in theirs:
            res['diff'].append((dec(f[0].split(' ')[1]) + ' (no such glue in Rust)', 1, '', f[1] if len(f) > 1 else ''))
    for f in a.funcs:
        w = f[0].split(' ')
        cands = mine.get(symbol(f[0]))
        if not cands:
            res['why']['(not made)' if not err else '(crashed)'] += 1
            continue
        g = cands[0]
        if len(cands) > 1:
            # Two types of one name (in two packages) give glue of one
            # name: the one written alike, if there is one.
            na = a.norm(f)
            for c in cands:
                if b.norm(c) == na:
                    g = c
                    break
            cands.remove(g)
            if not cands:
                cands.append(g)
        name = dec(g[0].split(' ')[1])
        if name.startswith('!unported'):
            res['why'][(name.split(': ', 1)[-1] if os.environ.get('FULL') else re.sub(r'`[^`]*`', '`…`', name.split(': ', 1)[-1]))[:60]] += 1
            continue
        na, nb = a.norm(f), b.norm(g)
        clash = None
        if na == nb:
            for x, y in zip(a.ids, b.ids):
                if ids.setdefault(x, y) != y or back.setdefault(y, x) != x:
                    clash = (x, y)
        if clash:
            res['diff'].append((dec(w[1]), 0, 'type ' + clash[0], 'type ' + clash[1]))
        elif na == nb:
            res['same'] += 1
        else:
            i = next((i for i, (x, y) in enumerate(zip(na, nb)) if x != y), min(len(na), len(nb)))
            res['diff'].append((dec(w[1]), i, na[i] if i < len(na) else '<end>', nb[i] if i < len(nb) else '<end>'))
    return res

def main():
    os.chdir(ROOT)
    args = sys.argv[1:]
    verbose = '-v' in args
    args = [a for a in args if a != '-v']
    if not args:
        import glob
        args = sorted(glob.glob('tests/conformance/run/*.dovy'))
        units = os.environ.get('UNITS')
        args = [a for a in args if units == '2' or bool(re.search(r'^import ', open(a).read(), re.M)) == bool(units)]
        step = int(os.environ.get('STEP', '8'))
        args = args[::step]
    total = same = whole = progs = 0
    why = collections.Counter()
    for p in args:
        r = compare(p, verbose)
        if r is None:
            continue
        progs += 1
        total += r['total']; same += r['same']; whole += r['whole']
        why.update(r['why'])
        if r['err']:
            print('ERR', os.path.basename(p), r['err'][:200])
        if os.environ.get('ALLDIFF'):
            with open(os.environ['ALLDIFF'], 'a') as fh:
                for d in r['diff']:
                    fh.write('%s\t%s\t%s\t%s\t%s\n' % (os.path.basename(p), d[0], d[1], d[2][:300], d[3][:300]))
        for d in r['diff'][: (20 if verbose else 4)]:
            print('DIFF', os.path.basename(p), d[0], 'line', d[1]); print('   rust:', d[2][:230]); print('   dovy:', d[3][:230])
    print(f'{progs} programs, {whole} identical; functions {same}/{total}')
    for k, n in why.most_common(40):
        print(f'  {n:5} {k}')
main()
