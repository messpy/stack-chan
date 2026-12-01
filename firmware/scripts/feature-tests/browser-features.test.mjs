import {test} from 'node:test';import assert from 'node:assert/strict';import fs from 'node:fs';import vm from 'node:vm';
const root=new URL('../../../',import.meta.url),app=new URL('firmware/host/app/',root);
async function page(){const context=vm.createContext({}),cache=new Map();async function get(name){if(cache.has(name))return cache.get(name);const m=new vm.SourceTextModule(fs.readFileSync(new URL(name+'.js',app),'utf8'),{context});cache.set(name,m);await m.link(get);return m;}const m=await get('archive-web-page');await m.evaluate();return m.namespace.default;}
test('rendered page has unique controls, scripts parse, text form sends and displays text safely',async()=>{const html=await page(),ids=[...html.matchAll(/\bid="([^"]+)"/g)].map(m=>m[1]);assert.equal(ids.length,new Set(ids).size);for(const id of ['aiText','watchStart','scheduleSave','irLearn','libraryPlayFull'])assert.ok(ids.includes(id));assert.ok(html.indexOf('id="aiText"')>html.indexOf('id="view-talk"')&&html.indexOf('id="aiText"')<html.indexOf('id="view-control"'),'AI text belongs to the conversation tab');const scripts=[...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(m=>m[1]);for(const code of scripts)new vm.Script(code);const code=scripts.at(-1);const elements=new Map(ids.map(id=>[id,{value:'',textContent:'',checked:false,disabled:false,classList:{toggle(){},remove(){}},appendChild(){}}])),calls=[];elements.get('aiText').value='こんにちは';const rpc=async(op,args)=>{calls.push({op,args});if(op==='/ir/status')return {configured:false,commands:[]};if(op==='/ai-schedule/status')return {on:480,off:1380,enabled:false};if(op==='/camera-watch/status')return {enabled:false,ratio:0,events:[]};if(op==='/chat/text')return {state:'pending'};if(op==='/chat/text/status')return {state:'completed',answer:'<img src=x onerror=bad()>',spoken:false};throw Error(op);};const c=vm.createContext({document:{getElementById:id=>elements.get(id),createElement:()=>({})},rpc,Date,Math,Number,Error,setTimeout:(fn,ms)=>setTimeout(fn,ms).unref(),clearTimeout,confirm:()=>false});vm.runInContext(code,c);await new Promise(r=>setImmediate(r));await elements.get('aiTextSend').onclick();assert.equal(calls.filter(c=>c.op==='/chat/text').length,1);assert.equal(elements.get('aiTextAnswer').textContent,'<img src=x onerror=bad()>');assert.equal(elements.get('aiTextSend').disabled,false);assert.equal(elements.get('aiTextCancel').disabled,true);});

test('IR built-in mode hides wiring and can replace a saved external selection',async()=>{
 const html=await page(),ids=[...html.matchAll(/\bid="([^"]+)"/g)].map(m=>m[1]);
 const elements=new Map(ids.map(id=>[id,{value:'',textContent:'',classList:{toggle(){},remove(){}},appendChild(){}}]));
 const calls=[];let mode='builtin';
 const rpc=async(op,args)=>{
  calls.push({op,args});
  if(op==='/ir/status')return {builtIn:true,configured:true,mode,commands:[]};
  if(op==='/ir/configure'){mode=args.mode;return {};}
  if(op==='/ir/learn/start')return {};
  if(op==='/ai-schedule/status')return {on:480,off:1380,enabled:false};
  if(op==='/camera-watch/status')return {enabled:false,ratio:0,events:[]};
  throw Error(op);
 };
 const code=[...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].at(-1)[1];
 const doc={getElementById:id=>elements.get(id),createElement:()=>({})};
 vm.runInNewContext(code,{document:doc,rpc,setTimeout:(fn,ms)=>setTimeout(fn,ms).unref(),clearTimeout});
 await new Promise(r=>setImmediate(r));
 assert.equal(elements.get('irExternal').hidden,true);
 assert.equal(elements.get('irBuiltin').hidden,true);
 await elements.get('irLearn').onclick();
 assert.equal(calls.some(call=>call.op==='/ir/configure'),false);
 mode='external';
 await elements.get('irLearn').onclick();
 assert.equal(elements.get('irExternal').hidden,true);
 assert.equal(elements.get('irBuiltin').hidden,false);
 await elements.get('irBuiltin').onclick();
 assert.equal(calls.findLast(call=>call.op==='/ir/configure').args.mode,'builtin');
 assert.equal(elements.get('irBuiltin').hidden,true);
});

test('browser picks up receive waiting started outside the page',async()=>{
 const html=await page(),elements=new Map(),blink=new Set(),timers=new Map();let id=0,learning=null;
 for(const match of html.matchAll(/\bid="([^"]+)"/g))
  elements.set(match[1],{value:'',hidden:false,appendChild(){},classList:{
   toggle(name,on){if(on)blink.add(name);else blink.delete(name);},remove(name){blink.delete(name);}
  }});
 const rpc=async op=>{
  if(op==='/ir/status')return {builtIn:true,configured:true,mode:'builtin',commands:[],learning};
  if(op==='/ai-schedule/status')return {on:480,off:1380};
  if(op==='/camera-watch/status')return {enabled:false,ratio:0,events:[]};
  throw Error(op);
 };
 const code=[...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].at(-1)[1];
 vm.runInNewContext(code,{
  document:{getElementById:key=>elements.get(key),createElement:()=>({}),hidden:false},rpc,
  setTimeout(fn,delay){timers.set(++id,{fn,delay});return id;},clearTimeout(key){timers.delete(key);}
 });
 const flush=()=>new Promise(resolve=>setImmediate(resolve));
 await flush();
 assert.match(elements.get('irState').textContent,/待機していません/);
 learning={remainingSeconds:8};
 [...timers.values()].find(t=>t.delay===2000).fn();await flush();
 assert.match(elements.get('irState').textContent,/受信待機中.*残り8秒/);
 assert.ok(blink.has('ir-waiting'));
 learning=null;
 [...timers.values()].find(t=>t.delay===500).fn();await flush();
 assert.equal(blink.has('ir-waiting'),false);
});
