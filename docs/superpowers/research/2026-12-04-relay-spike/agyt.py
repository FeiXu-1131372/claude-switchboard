# agy test helper. Never prints tokens or emails.
#   agyt.py activate <acct> [json|b64]   write a saved snapshot into the live keyring entry
#   agyt.py who                           hashed email of the live keyring entry
#   agyt.py run <prompt> [--conv ID]      agy -p with optional env from AGY_ENV_JSON, print status/response/conv id
#   agyt.py relaycred <acct> <outfile>    refresh access token + resolve project, write relay cred file
import sys, os, json, hashlib, subprocess, re, urllib.request, urllib.parse
sys.path.insert(0, r'C:\Users\xue\dev\AI\shared-skills\agy-acct\scripts')
import agy_acct as a

H = lambda s: hashlib.sha256((s or '').lower().encode()).hexdigest()[:8] if s else None
WORK = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'work')
AGM = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'agm', 'modules_oauth.rs')

def snap(n): return a.read_json(a.store_dir() / n / 'auth.json')

cmd = sys.argv[1]
if cmd == 'activate':
    n = sys.argv[2]; fmt = sys.argv[3] if len(sys.argv) > 3 else 'json'
    au = snap(n)
    raw = json.dumps(au, separators=(',', ':')) if fmt == 'json' else a.encode_keyring_secret(au)
    a.write_live_raw(raw); print(f'activated {n} ({fmt}) email#', H(a.identity(a.read_live_auth())[1]))
elif cmd == 'who':
    au = a.read_live_auth(); print('live email#', H(a.identity(au)[1]) if au else None)
elif cmd == 'run':
    prompt = sys.argv[2]; args = [a.agy_cmd()[0], '-p', prompt, '--output-format', 'json', '--print-timeout', '170s']
    if '--conv' in sys.argv: args += ['--conversation', sys.argv[sys.argv.index('--conv') + 1]]
    env = dict(os.environ); env.update(json.loads(os.environ.get('AGY_ENV_JSON', '{}')))
    r = subprocess.run(args, cwd=WORK, env=env, capture_output=True, text=True, encoding='utf-8', errors='replace', timeout=200)
    out = r.stdout.strip(); j = None
    for line in reversed(out.splitlines()):
        try: j = json.loads(line); break
        except Exception: pass
    if not j: print('NO JSON. exit', r.returncode, re.sub(r'\S+@\S+', '<email>', (out + r.stderr)[-400:])); sys.exit(1)
    err = re.sub(r'https://accounts\.google\.com\S+', '<verify-link>', j.get('error') or '')
    print(f"status={j.get('status')} conv={j.get('conversation_id')} response={(j.get('response') or '')[:80]!r} error={err[:160]!r}")
elif cmd == 'relaycred':
    n, out = sys.argv[2], sys.argv[3]
    src = open(AGM, encoding='utf-8').read()
    cid = re.search(r'const CLIENT_ID: &str = "([^"]+)"', src).group(1); sec = re.search(r'const CLIENT_SECRET: &str = "([^"]+)"', src).group(1)
    rt = snap(n)['token']['refresh_token']
    tok = json.loads(urllib.request.urlopen(urllib.request.Request('https://oauth2.googleapis.com/token', data=urllib.parse.urlencode(
        {'client_id': cid, 'client_secret': sec, 'refresh_token': rt, 'grant_type': 'refresh_token'}).encode()), timeout=30).read())
    at = tok['access_token']
    lca = json.loads(urllib.request.urlopen(urllib.request.Request('https://daily-cloudcode-pa.googleapis.com/v1internal:loadCodeAssist',
        data=b'{}', headers={'Authorization': 'Bearer ' + at, 'Content-Type': 'application/json', 'User-Agent': 'antigravity'}), timeout=30).read())
    proj = lca.get('cloudaicompanionProject')
    tier = (lca.get('paidTier') or lca.get('currentTier') or {}).get('id')
    json.dump({'tag': n, 'access_token': at, 'project_id': proj}, open(out, 'w'))
    print(f'{n}: refreshed ok, tier={tier}, project resolved={bool(proj)}')
