// Test D/E: ONE running agy process (ACP over stdio), two prompts, relay credential swapped between
// or during them.  Usage: node acp_swap.js <relayUrl> <credCurrent> <credAfter> <outLog> <between|midturn> [delayS]
const { spawn } = require('child_process');
const fs = require('fs');
const [relayUrl, current, after, outLog, mode, delayS] = process.argv.slice(2);
const log = s => fs.appendFileSync(outLog, `${new Date().toISOString()} ${s}\n`);

const env = { ...process.env, CLOUD_CODE_URL: relayUrl };
const cp = spawn('agy', ['acp', '--dangerously-skip-permissions'], { shell: true, cwd: __dirname + '/work', env });
let buf = '', id = 0; const waiters = {}; let chunks = [];
cp.stdout.on('data', d => {
  buf += d; let i;
  while ((i = buf.indexOf('\n')) >= 0) {
    const line = buf.slice(0, i); buf = buf.slice(i + 1);
    if (!line.trim()) continue;
    let m; try { m = JSON.parse(line); } catch { continue; }
    if (m.id != null && waiters[m.id] && !m.method) { waiters[m.id](m); delete waiters[m.id]; }
    else if (m.method === 'session/update') {
      const u = m.params?.update;
      if (u?.sessionUpdate === 'agent_message_chunk' && u.content?.text) chunks.push(u.content.text);
    } else if (m.method === 'session/request_permission' && m.id != null) {
      cp.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: m.id, result: { outcome: { outcome: 'cancelled' } } }) + '\n');
    }
  }
});
cp.stderr.on('data', () => {});
const req = (method, params) => new Promise(r => { const i = ++id; waiters[i] = r; cp.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: i, method, params }) + '\n'); });
const short = s => (s.length > 90 ? s.slice(0, 50) + ' … ' + s.slice(-30) : s).replace(/\n/g, ' ');

(async () => {
  try {
    const init = await req('initialize', { protocolVersion: 1, clientCapabilities: {} });
    log(`initialize ${init.error ? JSON.stringify(init.error) : 'ok'}`);
    const s = await req('session/new', { cwd: __dirname + '/work', mcpServers: [] });
    if (s.error) { log(`session/new error ${JSON.stringify(s.error)}`); process.exit(1); }
    const sessionId = s.result.sessionId; log(`session ${sessionId}`);

    chunks = [];
    const p1 = await req('session/prompt', { sessionId, prompt: [{ type: 'text', text: "Remember the secret word 'cardamom'. Reply with just: ok" }] });
    log(`turn1 ${p1.error ? 'ERROR ' + JSON.stringify(p1.error).slice(0, 300) : 'stop=' + p1.result?.stopReason} text=${short(chunks.join(''))}`);

    let p2promise;
    chunks = [];
    if (mode === 'between') {
      fs.copyFileSync(after, current); log('SWAPPED relay credential');
      p2promise = req('session/prompt', { sessionId, prompt: [{ type: 'text', text: 'What was the secret word? Reply with just the word.' }] });
    } else {
      p2promise = req('session/prompt', { sessionId, prompt: [{ type: 'text', text: 'What was the secret word? Then write the numbers 1 to 300 separated by spaces.' }] });
      await new Promise(r => setTimeout(r, (+delayS || 4) * 1000));
      fs.copyFileSync(after, current); log('SWAPPED relay credential MID-TURN');
    }
    const p2 = await p2promise;
    log(`turn2 ${p2.error ? 'ERROR ' + JSON.stringify(p2.error).slice(0, 300) : 'stop=' + p2.result?.stopReason} text=${short(chunks.join(''))}`);
  } catch (e) { log(`FAILED ${e.message}`); }
  cp.kill(); process.exit(0);
})();
setTimeout(() => { log('TIMEOUT'); cp.kill(); process.exit(1); }, 380000);
