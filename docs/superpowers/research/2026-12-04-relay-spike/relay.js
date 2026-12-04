// Throwaway test relay. Forwards HTTP + WebSocket upgrades to UPSTREAM over TLS.
// Optional credential injection, re-read on EVERY request (so a "swap" = rewrite CRED_FILE):
//   MODE=codex : CRED_FILE is a codex auth.json -> Authorization + chatgpt-account-id
//   MODE=agy   : CRED_FILE is {"access_token","project_id"} -> Authorization + JSON body "project"
// Logs method, path, status, and short error snippets. Never logs header values or tokens
// (LOG_HEADERS=1 adds request header names and the user-agent value only).
const http = require('http');
const https = require('https');
const tls = require('tls');
const fs = require('fs');

const PORT = +process.env.PORT;
const UP = new URL(process.env.UPSTREAM);
const MODE = process.env.MODE || 'pass';
const CRED_FILE = process.env.CRED_FILE || '';
const LOG = process.env.LOG;
const STRIP_REASONING = process.env.STRIP_REASONING === '1';
const LOG_HEADERS = process.env.LOG_HEADERS === '1';

function log(s) { fs.appendFileSync(LOG, `${new Date().toISOString()} ${s}\n`); }
function redact(s) { return s.replace(/(ya29\.|eyJ)[A-Za-z0-9._\-]{20,}/g, '<tok>').replace(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[a-z]{2,}/gi, '<email>'); }

// LOG_HEADERS=1: log request header NAMES (never values) plus the user-agent value, for HTTP and WS upgrades.
function logHeaderNames(kind, req) {
  if (!LOG_HEADERS) return;
  log(`  HEADERS ${kind} ${req.method} ${req.url.split('?')[0]} names=[${Object.keys(req.headers).join(',')}] origin_present=${'origin' in req.headers} UA: ${req.headers['user-agent']}`);
}

function cred() {
  if (!CRED_FILE || !fs.existsSync(CRED_FILE)) return null;
  const j = JSON.parse(fs.readFileSync(CRED_FILE, 'utf8'));
  if (MODE === 'codex') return { bearer: j.tokens.access_token, account: j.tokens.account_id, tag: j.tag || 'cred' };
  if (MODE === 'agy') return { bearer: j.access_token, project: j.project_id, tag: j.tag || 'cred' };
  return null;
}

function rewriteHeaders(h, c) {
  const out = { ...h, host: UP.host };
  delete out['content-length'];
  if (c) {
    out['authorization'] = `Bearer ${c.bearer}`;
    if (MODE === 'codex') {
      for (const k of Object.keys(out)) if (k.toLowerCase() === 'chatgpt-account-id') delete out[k];
      out['chatgpt-account-id'] = c.account;
    }
  }
  return out;
}

function stripReasoning(body) {
  // Remove encrypted reasoning carried over from earlier turns.
  try {
    const j = JSON.parse(body);
    if (Array.isArray(j.input)) {
      const before = j.input.length;
      j.input = j.input.filter(it => it.type !== 'reasoning');
      log(`  strip: removed ${before - j.input.length} reasoning items`);
    }
    delete j.previous_response_id;
    return JSON.stringify(j);
  } catch { return body; }
}

const server = http.createServer((req, res) => {
  const chunks = [];
  req.on('data', d => chunks.push(d));
  req.on('end', () => {
    let body = Buffer.concat(chunks).toString('utf8');
    logHeaderNames('http', req);
    const c = cred();
    if (c && MODE === 'agy' && body && c.project) {
      try { const j = JSON.parse(body); if ('project' in j) { j.project = c.project; body = JSON.stringify(j); } } catch {}
    }
    if (STRIP_REASONING && MODE === 'codex' && req.url.includes('/responses')) body = stripReasoning(body);
    if (process.env.LOG_BODY_FOR && req.url.includes(process.env.LOG_BODY_FOR)) log(`  BODY ${req.url.split('?')[0]}: ${redact(body).slice(0, 500)}  | UA: ${req.headers['user-agent']}`);
    const headers = rewriteHeaders(req.headers, c);
    headers['content-length'] = Buffer.byteLength(body);
    const up = https.request({ host: UP.hostname, port: 443, method: req.method, path: req.url, headers }, upRes => {
      log(`HTTP ${req.method} ${req.url.split('?')[0]} -> ${upRes.statusCode} [${c ? c.tag : 'passthrough'}]`);
      res.writeHead(upRes.statusCode, upRes.headers);
      if (upRes.statusCode >= 400) {
        const e = []; upRes.on('data', d => { e.push(d); res.write(d); });
        upRes.on('end', () => { log(`  error body: ${redact(Buffer.concat(e).toString('utf8').slice(0, 600))}`); res.end(); });
      } else {
        upRes.on('data', d => {
          const s = d.toString('utf8');
          if (/"error"|organization_id|PERMISSION_DENIED|INVALID_ARGUMENT/.test(s)) log(`  stream error snippet: ${redact(s.slice(0, 600))}`);
          res.write(d);
        });
        upRes.on('end', () => res.end());
      }
    });
    up.on('error', e => { log(`HTTP upstream error ${e.message}`); res.writeHead(502); res.end(); });
    up.end(body);
  });
});

const live = new Set();
if (CRED_FILE && process.env.DROP_ON_SWAP === '1') {
  fs.watchFile(CRED_FILE, { interval: 200 }, () => {
    log(`cred file changed -> closing ${live.size} open websocket(s)`);
    for (const [a, b] of live) { a.destroy(); b.destroy(); }
    live.clear();
  });
}
server.on('upgrade', (req, socket, head) => {
  logHeaderNames('ws-upgrade', req);
  const c = cred();
  const headers = rewriteHeaders(req.headers, c);
  log(`  ws extensions offered: ${req.headers['sec-websocket-extensions'] || 'none'}`);
  if (process.env.NO_WS_COMPRESSION === '1') delete headers['sec-websocket-extensions'];
  const upSock = tls.connect({ host: UP.hostname, port: 443, servername: UP.hostname }, () => {
    let raw = `${req.method} ${req.url} HTTP/1.1\r\n`;
    for (const [k, v] of Object.entries(headers)) raw += `${k}: ${v}\r\n`;
    upSock.write(raw + '\r\n');
    if (head && head.length) upSock.write(head);
  });
  const pair = [socket, upSock]; live.add(pair); socket.on('close', () => live.delete(pair));
  let first = true;
  upSock.on('data', d => {
    const s = d.toString('latin1');
    if (first) { log(`WS ${req.url.split('?')[0]} -> ${s.split('\r\n')[0]} [${c ? c.tag : 'passthrough'}]`); first = false; }
    else if (/"error"|organization_id|invalid_encrypted/.test(s)) log(`  ws error snippet: ${redact(s.slice(0, 600))}`);
    socket.write(d);
  });
  let cbuf = Buffer.alloc(0);
  socket.on('data', d => {
    upSock.write(d);
    cbuf = Buffer.concat([cbuf, d]);
    while (cbuf.length >= 6) {
      const b1 = cbuf[1]; let len = b1 & 0x7f, off = 2;
      if (len === 126) { if (cbuf.length < 4) break; len = cbuf.readUInt16BE(2); off = 4; }
      else if (len === 127) { if (cbuf.length < 10) break; len = Number(cbuf.readBigUInt64BE(2)); off = 10; }
      const masked = b1 & 0x80; const mk = masked ? cbuf.slice(off, off + 4) : null; if (masked) off += 4;
      if (cbuf.length < off + len) break;
      const payload = Buffer.from(cbuf.slice(off, off + len)); if (masked) for (let i = 0; i < payload.length; i++) payload[i] ^= mk[i % 4];
      cbuf = cbuf.slice(off + len);
      const txt = payload.toString('utf8');
      if (txt.includes('response.create') || txt.includes('"input"')) {
        let n = 0, enc = 0, prev = /"previous_response_id":"[^"]+"/.test(txt);
        try { const j = JSON.parse(txt); const inp = j.input || (j.response && j.response.input) || [];
              for (const it of inp) if (it.type === 'reasoning') { n++; if (it.encrypted_content) enc++; } } catch {}
        log(`  WS client frame: input reasoning items=${n} with_encrypted_content=${enc} previous_response_id=${prev} [${c ? c.tag : 'passthrough'}]`);
      }
    }
  });
  upSock.on('end', () => socket.end()); socket.on('end', () => upSock.end());
  upSock.on('error', e => { log(`WS upstream error ${e.message}`); socket.destroy(); });
  socket.on('error', () => upSock.destroy());
});

server.listen(PORT, '127.0.0.1', () => log(`relay up mode=${MODE} port=${PORT} upstream=${UP.host}`));
