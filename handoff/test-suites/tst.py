"""tst.py WORKTREE LOGS NAME DIR ARGS... : `dovy test ARGS` in WORKTREE/DIR on a temporary copy of its own"""
import sys,os,subprocess,tempfile,time
w,o,n,d,*a=sys.argv[1:]; t=time.time()
with tempfile.TemporaryDirectory(prefix='tst',dir='/tmp',ignore_cleanup_errors=True) as D:
    with open(f'{o}/{n}.log','w') as f:
        rc=subprocess.run(['unshare','-m','sh','-c','mkdir $0/u $0/w $0/t && mount -t overlay overlay -o lowerdir=$1,upperdir=$0/u,workdir=$0/w $1 && cd $1/$2 && shift 2 && TMPDIR=$0/t exec "$@"',D,w,d,w+'/target/release/dovy','test',*a],stdout=f,stderr=f,stdin=-3,env=dict(os.environ,DOVY_VERIFY_MIR='0',NO_COLOR='1')).returncode
ls=open(f'{o}/{n}.log',errors='replace').read().splitlines()
print(n,'rc',rc,f'{time.time()-t:.0f}s',*[l for l in ls if l.startswith('test result') or 'FAILED' in l][:40],sep=' | ')
