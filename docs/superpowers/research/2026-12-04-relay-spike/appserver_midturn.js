// Test 2b: ONE running Codex process (app-server), two turns, relay credential swapped between them.
// Usage: node appserver_swap.js <relayUrl> <credCurrent> <credAfter> <outLog> [waitSecondsBeforeTurn2]
const { spawn } = require('child_process');
const fs = require('fs');
const [relayUrl, current, after, outLog, waitS] = process.argv.slice(2);
const log = s => fs.appendFileSync(outLog, `${new Date().toISOString()} ${s}\n`);

const cp = spawn('codex', ['-s', 'read-only', '-a', 'never', '-c', `openai_base_url="${relayUrl}"`, 'app-server'],
  { shell: true, cwd: __dirname + '/work' });
let buf = '', id = 0; const waiters = {}; const notif = [];
cp.stdout.on('data', d => {
  buf += d; let i;
  while ((i = buf.indexOf('\n')) >= 0) {
    const line = buf.slice(0, i); buf = buf.slice(i + 1);
    if (!line.trim()) continue;
    let m; try { m = JSON.parse(line); } catch { continue; }
    if (m.id != null && waiters[m.id]) { waiters[m.id](m); delete waiters[m.id]; }
    else if (m.method) {
      notif.push(m);
      if (m.method === 'error' || /error/i.test(m.method)) log(`NOTIF ${m.method} ${JSON.stringify(m.params).slice(0, 400)}`);
    }
  }
});
cp.stderr.on('data', () => {});
const req = (method, params) => new Promise(r => { const i = ++id; waiters[i] = r; cp.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: i, method, params }) + '\n'); });
const until = (pred, ms = 240000) => new Promise((res, rej) => {
  const t0 = Date.now(); const h = setInterval(() => {
    const n = notif.find(pred); if (n) { clearInterval(h); res(n); } else if (Date.now() - t0 > ms) { clearInterval(h); rej(new Error('timeout')); }
  }, 200);
});
const agentText = turnId => notif.filter(n => n.method === 'item/completed' && n.params?.item?.type === 'agentMessage' && (!turnId || n.params.turnId === turnId)).map(n => n.params.item.text).join(' | ');

(async () => {
  try {
    const init = await req('initialize', { clientInfo: { name: 'switchboard-test', version: '0.0.1' } });
    log(`initialize ok=${!init.error}`);
    cp.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'initialized' }) + '\n');
    const th = await req('thread/start', {});
    if (th.error) { log(`thread/start error ${JSON.stringify(th.error)}`); process.exit(1); }
    const threadId = th.result.thread.id; log(`thread ${threadId}`);

    const t1 = await req('turn/start', { threadId, input: [{ type: 'text', text: "Remember the secret word 'marigold'. Reply with just: ok" }] });
    const t1id = t1.result?.turn?.id; log(`turn1 start ${t1.error ? JSON.stringify(t1.error) : 'ok'}`);
    const c1 = await until(n => n.method === 'turn/completed' && n.params?.turn?.id === t1id);
    log(`turn1 completed status=${c1.params.turn.status} text=${agentText(t1id)}`);

    const t2 = await req('turn/start', { threadId, input: [{ type: 'text', text: 'What was the secret word? Then write the numbers 1 to 400 separated by spaces.' }] });
    const t2id = t2.result?.turn?.id; log(`turn2 start ${t2.error ? JSON.stringify(t2.error) : 'ok'}`);
    await new Promise(r => setTimeout(r, +waitS * 1000)); fs.copyFileSync(after, current); log('SWAPPED relay credential MID-TURN');
    const c2 = await until(n => n.method === 'turn/completed' && n.params?.turn?.id === t2id);
    log(`turn2 completed status=${c2.params.turn.status} error=${JSON.stringify(c2.params.turn.error || null).slice(0, 300)} text=${agentText(t2id).slice(0,60)}...${agentText(t2id).slice(-30)}`); log('notif methods: '+[...new Set(notif.map(n=>n.method))].filter(m=>/retry|error|reconnect|stream/i.test(m)).join(','));
  } catch (e) { log(`FAILED ${e.message}`); }
  cp.kill(); process.exit(0);
})();
