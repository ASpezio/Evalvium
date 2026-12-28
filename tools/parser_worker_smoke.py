"""Native, no-network document worker contract. Run: python tools/parser_worker_smoke.py BINARY."""
import os
import pathlib
import struct
import subprocess
import sys
import tempfile
import time

def main(exe):
    exe = str(pathlib.Path(exe).resolve(strict=True))
    with tempfile.TemporaryDirectory() as d:
        profile = pathlib.Path(d) / 'not-a-profile'
        env = dict(os.environ, EVALVIUM_DATA=str(profile))
        proc = subprocess.run([exe, 'document-reader-self-test'], capture_output=True,
                              env=env, cwd=d, timeout=100, check=False)
        assert proc.returncode == 0 and b'document-reader: OK' in proc.stdout, (proc.returncode, proc.stderr.decode("utf-8", "replace")[:1000])
        assert not profile.exists(), 'reader initialized the profile'
        args = [exe,'--evalvium-document-worker-v1']
        if sys.platform == "win32":
            # A syntactically valid synthetic document MUST be refused by a
            # process started directly (without the parent LPAC sandbox).
            rtf = rb"{\rtf1 harmless fixture}"
            message = struct.pack("<4sBBI", b"EVP1", 1, 3, len(rtf)) + b"rtf" + rtf
            p = subprocess.run(args, input=message, capture_output=True, env=env, cwd=d, timeout=8)
            assert p.returncode != 0 and not p.stdout, "unconfined reader accepted input"
        # One byte over the input contract, no payload allocation needed, then
        # a normal truncated envelope and an unknown operation. No test binaries
        # or student material enter the workspace.
        for message in (struct.pack('<4sBBI',b'EVP1',1,3,(64<<20)+1),b'EVP',struct.pack('<4sBBI',b'EVP1',253,0,0)):
            p = subprocess.run(args,input=message,capture_output=True,env=env,cwd=d,timeout=8)
            assert p.returncode != 0 and not p.stdout, (p.returncode,p.stdout[:100])
        if sys.platform.startswith('linux'):
            p = subprocess.Popen(args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,env=env,cwd=d)
            try:
                status = pathlib.Path('/proc',str(p.pid),'status')
                own = pathlib.Path('/proc/self/status').read_text()
                old = int(next(v.split(':')[1] for v in own.splitlines() if v.startswith('Seccomp_filters:')))
                for _ in range(400):
                    lines=status.read_text().splitlines()
                    if any(s.startswith('Seccomp_filters:') and int(s.split(':')[1])>old for s in lines): break
                    time.sleep(.01)
                else: raise AssertionError('no additional seccomp filter')
                assert 'NoNewPrivs:\t1' in lines
                import resource
                limits=[(resource.RLIMIT_AS,768<<20),(resource.RLIMIT_CPU,20),(resource.RLIMIT_FSIZE,0)]
                for limit,max_value in limits:
                    soft,hard=resource.prlimit(p.pid,limit)
                    assert 0<=soft<=hard<=max_value,(limit,soft,hard)
            finally: p.kill();p.communicate(timeout=3)
        assert not profile.exists()
        print('Document reader: native parent/child, known-answer formats, limits and failure isolation OK')

if __name__=='__main__': main(sys.argv[1])
