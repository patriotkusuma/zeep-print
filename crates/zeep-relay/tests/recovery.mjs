// Node 22+, after cargo build -p zeep-relay. No physical printer needed.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {createServer} from 'node:net';

const dir = mkdtempSync(join(tmpdir(), 'zeep-test-'));
const server = createServer().listen(0, '127.0.0.1');
await once(server,'listening');
const {port} = server.address();
await new Promise(resolve => server.close(resolve));
const url = 'http://127.0.0.1:' + port;
let relay;
async function until(check) {
  for (let i=0; i<100; i++) {
    if (await check()) return;
    await delay(40);
  }
  throw Error('Timed out: ' + check);
}
async function start() {
  relay = spawn(process.argv[2] || 'target/debug/zeep-relay',['--port',String(port)],
    {env:{...process.env,ZEEP_DATA_DIR:dir,ZEEP_API_KEY:'test'},stdio:'inherit'});
  await until(() => fetch(url+'/health').then(r=>r.ok,()=>false));
}
async function stop() {
  if (relay && relay.exitCode===null && !relay.signalCode) {
    const exited = once(relay,'exit');
    relay.kill('SIGKILL');
    await exited;
  }
}
async function api(path='',body,status=200) {
  const res=await fetch(url+'/v1/print-jobs'+path,{
    headers:{'X-API-Key':'test','Content-Type':'application/json'},
    method:body?'POST':'GET',body: JSON.stringify(body)
  });
  const data=await res.json();
  assert.equal(res.status,status,JSON.stringify(data));
  return data;
}
const sent=[];
async function connect() {
  const ws=new WebSocket(url.replace('http','ws')+'/v1/ws?token=test');
  ws.onmessage=e=>sent.push(JSON.parse(e.data));
  await once(ws,'open');
  ws.send(JSON.stringify({type:'hello',agent_id:'agent-a',alias:'a',printers:[
    {id:'p',name:'sim',target:'fake',kind:'usb',paper_width_mm:58}
  ]}));
  await until(async()=> (await (await fetch(url+'/health')).json()).agents_online===1);
  return ws;
}
const req={printer_id:'a:p',content_type:'text_plain',payload:'sample',idempotency_key:'original'};
try {
  writeFileSync(join(dir,'state.json'),JSON.stringify({agents:{},printers:{},jobs:[],idempotency:{}}));
  await start();
  await api('',{...req,content_type:'typo'},422);
  await api('',{...req,options:{copies:11}},422);
  const ws=await connect();
  const job=(await api('',req,201)).job;
  await until(()=>sent.length===1);
  assert.equal((await api('',req)).job.id,job.id);
  await api('',{...req,payload:'changed'},409);
  await api('/'+job.id+'/cancel',{},409);
  ws.close();
  await until(async()=> (await api('/'+job.id)).status==='unknown');
  const cancelled=(await api('',{...req,idempotency_key:'cancel'},201)).job;
  await api('/'+cancelled.id+'/cancel',{});
  const expiry=(await api('',{...req,idempotency_key:'expires',ttl_seconds:1},201)).job;
  await until(async()=> (await api('/'+expiry.id)).status==='expired');
  const copyPath='/'+job.id+'/reprint';
  const copy=(await api(copyPath,{idempotency_key:'copy'},201)).job;
  assert.equal(copy.reprint_of,job.id);
  assert.equal(copy.status,'queued');
  await stop();
  await start();
  const next=await connect();
  await until(()=>sent.length===2);
  assert.equal(sent[1].job_id,copy.id);
  assert.equal((await api(copyPath,{idempotency_key:'copy'})).job.id,copy.id);
  next.send(JSON.stringify({type:'job_ack',job_id:copy.id,ok:true,message:'OK'}));
  await until(async()=> (await api('/'+copy.id)).status==='printed');
  const interrupted=(await api('',{...req,idempotency_key:'crash'},201)).job;
  await until(()=>sent.length===3);
  await stop();
  await start();
  const last=await connect();
  assert.equal((await api('/'+interrupted.id)).status,'unknown');
  assert.equal((await api('/'+cancelled.id)).status,'cancelled');
  assert.equal((await api('',req)).job.id,job.id);
  last.send(JSON.stringify({type:'job_ack',job_id:interrupted.id,ok:true,message:'late'}));
  await until(async()=> (await api('/'+interrupted.id)).status==='printed');
  await delay(1100);
  assert.equal(sent.length,3);
  console.log('Recovery checks passed');
} finally {
  await stop();
  rmSync(dir,{recursive:true,force:true});
}
