// Node 22+. Exercises the actual relay and agent against a loopback printer.
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdtempSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {createServer} from 'node:net';
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';

const dir=mkdtempSync(join(tmpdir(),'zeep-inventory-'));
const bin=process.argv[2] || 'target/debug';
const env={...process.env,ZEEP_DATA_DIR:dir,ZEEP_API_KEY:'test',ZEEP_PRINTERS_FILE:join(dir,'printers.json')};
const children=[];
function run(name,...args){
  const proc=spawn(join(bin,name),args,{env,stdio:'inherit'});
  children.push(proc);
  return proc;
}
async function stop(proc){
  if(proc.exitCode!==null || proc.signalCode) return;
  const done=once(proc,'exit');
  proc.kill();
  await done;
}
async function wait(fn){
  for(let i=0;i<110;i++){
    if(await fn()) return;
    await delay(100);
  }
  throw Error('Timed out: '+fn);
}
async function freePort(){
  const s=createServer().listen(0,'127.0.0.1');
  await once(s,'listening');
  const port=s.address().port;
  await new Promise(resolve=>s.close(resolve));
  return port;
}
const port=await freePort();
const url='http://127.0.0.1:'+port;
const addr='127.0.0.1:'+await freePort();
const id='lan-'+addr;
const printer_id='test:'+id;
const headers={'X-API-Key':'test','Content-Type':'application/json'};
const agent=()=>run('zeep','--connect',url.replace('http','ws')+'/v1/ws','--alias','test');
const config=(alias)=>writeFileSync(env.ZEEP_PRINTERS_FILE,JSON.stringify({
  lan:[addr],default:id,settings:{[id]:{alias,group:'Kitchen',width:80}}
}));
async function printer(){
  const {printers}=await (await fetch(url+'/v1/printers',{headers})).json();
  return printers.find(p=>p.printer_id===printer_id);
}
let bytes='';
const tcp=createServer(socket=>socket.on('data',b=>{bytes+=b.toString()}));
try{
  run('zeep-relay','--port',String(port));
  await wait(()=>fetch(url+'/health').then(r=>r.ok,()=>false));
  config('Kitchen A');
  const first=agent();
  await wait(async()=> (await printer())?.online===false);
  const res=await fetch(url+'/v1/print-jobs',{method:'POST',headers,body:JSON.stringify({
    printer_id,content_type:'text_plain',payload:'kitchen-123',idempotency_key:'kitchen-123'
  })});
  const {job}=await res.json();
  assert.equal(job.status,'queued');
  tcp.listen(Number(addr.split(':')[1]),'127.0.0.1');
  await once(tcp,'listening');
  await wait(async()=> (await (await fetch(url+'/v1/print-jobs/'+job.id,{headers})).json()).status==='printed');
  assert.ok(bytes.includes('kitchen-123'));
  config('Kitchen B');
  await wait(async()=> (await printer())?.name==='Kitchen B');
  const p=await printer();
  assert.equal(p.group,'Kitchen');
  assert.equal(p.paper_width_mm,80);
  assert.equal(p.is_default,true);
  await stop(first);
  await wait(async()=> !(await printer()).online);
  agent();
  await wait(async()=> (await printer()).online);
  assert.equal((await printer()).name,'Kitchen B');
  assert.equal(bytes.split('kitchen-123').length,2);
  console.log('Inventory checks passed');
}finally{
  for(const child of children.reverse()) await stop(child);
  tcp.close();
  rmSync(dir,{recursive:true,force:true});
}
