# Test B driver: run `agy acp --login`, show its link (with the account chooser added), wait for the user's
# pasted callback URL in b-paste.txt, feed it to agy, then report whether the live login changed.
import hashlib, os, re, subprocess, sys, time, threading
sys.path.insert(0, r'C:\Users\xue\dev\AI\shared-skills\agy-acct\scripts')
import agy_acct as a
HERE = os.path.dirname(os.path.abspath(__file__))
H = lambda s: hashlib.sha256((s or '').lower().encode()).hexdigest()[:8] if s else None
paste = os.path.join(HERE, 'b-paste.txt')
if os.path.exists(paste): os.remove(paste)
before_raw = a.read_live_raw()
print('before: live email#', H(a.identity(a.read_live_auth())[1]), flush=True)

p = subprocess.Popen([a.agy_cmd()[0], 'acp', '--login'], cwd=os.path.join(HERE, 'work'), stdin=subprocess.PIPE,
                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding='utf-8', errors='replace')
out = []
def reader():
    for line in p.stdout:
        out.append(line)
threading.Thread(target=reader, daemon=True).start()
url = None
for _ in range(100):
    m = re.search(r'https://accounts\.google\.com/\S+', ''.join(out))
    if m: url = m.group(0); break
    time.sleep(0.2)
if not url: print('no URL printed:', ''.join(out)[-300:]); p.kill(); sys.exit(1)
url2 = url.replace('prompt=consent', 'prompt=select_account+consent')
open(os.path.join(HERE, 'b-url.txt'), 'w').write(url2)
print('URL ready in b-url.txt (account chooser added); waiting for b-paste.txt', flush=True)
for _ in range(1200):
    if os.path.exists(paste) and open(paste, encoding='utf-8').read().strip(): break
    time.sleep(0.5)
else:
    print('timed out waiting for paste'); p.kill(); sys.exit(1)
p.stdin.write(open(paste, encoding='utf-8').read().strip() + '\n'); p.stdin.flush(); p.stdin.close()
p.wait(timeout=120); time.sleep(1)
tail = re.sub(r'[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[a-z]{2,}', '<email>', ''.join(out).split('press Enter:')[-1]).strip()
print('agy said:', tail[:300], '| exit', p.returncode)
after = a.read_live_auth(); after_raw = a.read_live_raw()
print('after: live email#', H(a.identity(after)[1]), '| live login changed:', after_raw != before_raw, flush=True)
open(os.path.join(HERE, 'b-after.raw'), 'w', encoding='utf-8').write(after_raw or '')
if after_raw != before_raw and before_raw:
    a.write_live_raw(before_raw)
    print('restored previous live login: email#', H(a.identity(a.read_live_auth())[1]))
os.remove(paste)
