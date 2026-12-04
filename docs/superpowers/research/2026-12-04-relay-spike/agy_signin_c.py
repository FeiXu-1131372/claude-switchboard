# Test C: Switchboard-style Google sign-in for Antigravity, with a forced account chooser.
# Does NOT touch the live agy login until the validation step, which backs it up and restores it.
# Prints only hashed emails, status codes and agy's pong.
import base64, hashlib, http.server, json, os, re, secrets, socket, subprocess, sys, threading, urllib.parse, urllib.request, webbrowser
from datetime import datetime, timedelta, timezone
sys.path.insert(0, r'C:\Users\xue\dev\AI\shared-skills\agy-acct\scripts')
import agy_acct as a

HERE = os.path.dirname(os.path.abspath(__file__))
src = open(os.path.join(HERE, '..', 'agm', 'modules_oauth.rs'), encoding='utf-8').read()
CID = re.search(r'const CLIENT_ID: &str = "([^"]+)"', src).group(1)
SEC = re.search(r'const CLIENT_SECRET: &str = "([^"]+)"', src).group(1)
SCOPES = ' '.join(['openid', 'https://www.googleapis.com/auth/cloud-platform', 'https://www.googleapis.com/auth/userinfo.email',
                   'https://www.googleapis.com/auth/userinfo.profile', 'https://www.googleapis.com/auth/cclog',
                   'https://www.googleapis.com/auth/experimentsandconfigs', 'https://www.googleapis.com/auth/aicode'])
H = lambda s: hashlib.sha256((s or '').lower().encode()).hexdigest()[:8] if s else None

s = socket.socket(); s.bind(('127.0.0.1', 0)); port = s.getsockname()[1]; s.close()
redirect = f'http://localhost:{port}/oauth-callback'
verifier = base64.urlsafe_b64encode(secrets.token_bytes(48)).rstrip(b'=').decode()
challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b'=').decode()
state = secrets.token_urlsafe(24)
url = 'https://accounts.google.com/o/oauth2/v2/auth?' + urllib.parse.urlencode({
    'client_id': CID, 'redirect_uri': redirect, 'response_type': 'code', 'scope': SCOPES, 'access_type': 'offline',
    'prompt': 'select_account consent', 'include_granted_scopes': 'true', 'state': state,
    'code_challenge': challenge, 'code_challenge_method': 'S256'})
got = {}
class Hd(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        q = urllib.parse.parse_qs(urllib.parse.urlparse(self.path).query)
        if q.get('state', [''])[0] == state: got.update({k: v[0] for k, v in q.items()})
        self.send_response(200); self.send_header('Content-Type', 'text/html'); self.end_headers()
        self.wfile.write(b'<h3>Switchboard test: sign-in received. You can close this tab.</h3>')
    def log_message(self, *a): pass
srv = http.server.HTTPServer(('127.0.0.1', port), Hd)
threading.Thread(target=srv.serve_forever, daemon=True).start()
open(os.path.join(HERE, 'agy_c_url.txt'), 'w').write(url)
print('SIGN-IN URL written to agy_c_url.txt; opening browser', flush=True)
webbrowser.open(url)
import time
for _ in range(600):
    if got: break
    time.sleep(0.5)
srv.shutdown()
if 'code' not in got: print('no code received:', {k: v for k, v in got.items() if k != 'code'} or 'timeout'); sys.exit(1)

tok = json.loads(urllib.request.urlopen(urllib.request.Request('https://oauth2.googleapis.com/token', data=urllib.parse.urlencode({
    'client_id': CID, 'client_secret': SEC, 'code': got['code'], 'code_verifier': verifier, 'grant_type': 'authorization_code',
    'redirect_uri': redirect}).encode()), timeout=30).read())
p = tok['id_token'].split('.')[1]; p += '=' * (-len(p) % 4); email = json.loads(base64.urlsafe_b64decode(p)).get('email')
print('token exchange OK | email#', H(email), '| has refresh_token:', bool(tok.get('refresh_token')), '| granted scopes ok:', 'aicode' in tok.get('scope', ''))

exp = datetime.now(timezone.utc).astimezone() + timedelta(seconds=int(tok['expires_in']))
blob = {'token': {'access_token': tok['access_token'], 'token_type': 'Bearer', 'refresh_token': tok['refresh_token'],
                  'expiry': exp.isoformat(timespec='microseconds'), 'expires_in': int(tok['expires_in'])},
        'auth_method': 'consumer', 'id_token_email': email}
json.dump(blob, open(os.path.join(HERE, 'agy-c-login.json'), 'w'))

orig = a.read_live_raw()
print('live agy login before validation: email#', H(a.identity(a.read_live_auth())[1]))
try:
    a.write_live_raw(json.dumps(blob, separators=(',', ':')))
    r = subprocess.run([a.agy_cmd()[0], '-p', 'Reply with exactly the word: pong', '--output-format', 'json', '--print-timeout', '150s'],
                       cwd=os.path.join(HERE, 'work'), capture_output=True, text=True, encoding='utf-8', errors='replace', timeout=200)
    j = None
    for line in reversed(r.stdout.strip().splitlines()):
        try: j = json.loads(line); break
        except Exception: pass
    print('agy with the new login:', (j or {}).get('status'), repr(((j or {}).get('response') or '')[:20]), ((j or {}).get('error') or '')[:120])
finally:
    a.write_live_raw(orig)
    print('restored live agy login: email#', H(a.identity(a.read_live_auth())[1]))
