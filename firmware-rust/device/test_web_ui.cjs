const {test}=require("node:test");
const assert=require("node:assert/strict");
const {readFileSync}=require("node:fs");
const vm=require("node:vm");
const path=require("node:path");
const assets=path.join(__dirname,"network/web/assets");
const source=readFileSync(path.join(assets,"app.js"),"utf8");
const html=readFileSync(path.join(assets,"index.html"),"utf8");
function browser(){
  const elements=new Map([...html.matchAll(/\bid="([^"]+)"/g)].map(m=>[m[1],{value:"",disabled:true,textContent:"",addEventListener(name,fn){this[name]=fn;}}]));
  const tabs=[...html.matchAll(/data-category-link="([^"]+)"/g)].map(m=>({dataset:{categoryLink:m[1]},attrs:{},setAttribute(k,v){this.attrs[k]=v;},addEventListener(k,fn){this[k]=fn;},focus(){}}));
  const panels=[...html.matchAll(/data-category="([^"]+)"/g)].map(m=>({dataset:{category:m[1]},hidden:m[1]!=="talk"}));
  let pending=false;
  const calls=[];
  const ctx=vm.createContext({document:{getElementById:id=>elements.get(id),querySelectorAll:selector=>selector==="[data-category-link]"?tabs:selector==="[data-category]"?panels:[]},
    TextEncoder,AbortSignal,confirm:()=>true,setInterval:()=>{},setTimeout,fetch:async (url,options)=>{
      calls.push([url,options]);
      let data={};
      if(url==="/api/v1/display/status")data={drowsy_seconds:60,sleep_seconds:300,status_bar:false,stage:"Awake",idle_ms:0};
      if(url==="/api/sd/files/0")data={items:[{index:0,path:"/stackchan/actual.wav",seconds:180}],next:null,partial:false,mounted:true};
      if(url==="/api/sd-alarm")data={state:"Unconfigured",settings_available:true,rtc_persisted:true,source:"none"};
      if(url==="/api/clock")data={epoch:1796240100,rtc_persisted:true};
      if(url==="/api/sd-alarm/save")data={accepted:true,persistent:false,reboot_expected:true};
      if(url==="/api/reminders")data={items:[{id:1,kind:"timer",remaining:20}],capacity:8,persistent:false};
      if(url==="/api/reminders/sounds")data={timer:2,alarm:1,persistent:false};
      if(url==="/api/ai/text")data={provider:"offline",generative:false,handled:true,reply:"こんにちは。"};
      if(url==="/api/ai/status")data={provider:"offline",generative:false};
      if(url==="/api/wifi/stage")data={available:true,state:pending?"pending":"idle",flash_commit_enabled:true};
      if(url==="/api/wifi/upsert"||url==="/api/wifi/remove"){pending=true;data={staged:true,persistent:false,flash_commit_enabled:false};}
      if(url.startsWith("/api/settings/save"))data={accepted:true,persistent:false,reboot_expected:true};
      if(url==="/api/wifi/cancel"){pending=false;data={cancelled:true,persistent:false};}
      return {ok:true,json:async()=>data};
    }});
  vm.runInContext(source,ctx);
  return {elements,calls,ctx,tabs,panels};
}
test("SSID bytes and WPA2 password limits",()=>{
  const {ctx}=browser();
  assert.equal(vm.runInContext('validWifiSsid("自".repeat(11))',ctx),false);
  assert.equal(vm.runInContext('validWifiSsid("自".repeat(10))',ctx),true);
  assert.equal(vm.runInContext('validWifiSsid("a\\nb")',ctx),false);
  assert.equal(vm.runInContext('validWifiPassword("12345678")',ctx),true);
  assert.equal(vm.runInContext('validWifiPassword("１２３４５６７８")',ctx),false);
});
test("authenticated staging clears password, blocks another edit, then cancels",async()=>{
  const {elements,calls,ctx}=browser();
  const ssid=elements.get("wifiSsid"),password=elements.get("wifiPassword");
  assert.equal(elements.get("wifiUpsert").disabled,true);
  vm.runInContext('authenticated=true;token="0123456789abcdef0123456789abcdef";wifiAvailable=true;wifiState="idle";controls()',ctx);
  ssid.value="test";password.value="test-only";
  await elements.get("wifiUpsert").click();
  assert.equal(password.value,"");
  assert.equal(calls[0][0],"/api/wifi/upsert");
  assert.equal(calls[0][1].method,"POST");
  assert.equal(calls[0][1].body,"test\ntest-only");
  assert.equal(calls[0][1].headers["X-Stackchan-Token"].length,32);
  assert.match(elements.get("wifiStatus").textContent,/未保存/);
  assert.equal(elements.get("wifiUpsert").disabled,true);
  assert.equal(elements.get("wifiCancel").disabled,false);
  await elements.get("wifiCancel").click();
  assert.equal(calls[2][0],"/api/wifi/cancel");
  assert.equal(elements.get("wifiUpsert").disabled,false);
});

test("five stackchan-super categories switch independently of API and auth",()=>{
  const {ctx,tabs,panels,calls,elements}=browser();
  assert.deepEqual(tabs.map(t=>t.dataset.categoryLink),["talk","control","records","audio","settings"]);
  tabs[4].click();
  assert.deepEqual(panels.map(p=>p.hidden),[true,true,true,true,false]);
  assert.equal(tabs[4].attrs["aria-selected"],"true");
  assert.equal(tabs[0].attrs["aria-selected"],"false");
  assert.equal(elements.get("wifiUpsert").disabled,true);
  assert.equal(vm.runInContext('showCategory("unknown")',ctx),false);
  assert.equal(calls.length,0);
  tabs[4].keydown({key:"ArrowRight",preventDefault(){}});
  assert.equal(panels[0].hidden,false);
});
test("unimplemented feature buttons are explicitly disabled",()=>{
  const pending=[...html.matchAll(/<section class="pending">[\s\S]*?<\/section>/g)];
  assert.ok(pending.length>=5);
  for(const [section] of pending)assert.match(section,/<button type="button" disabled>/);
  const ids=[...html.matchAll(/\bid="([^"]+)"/g)].map(m=>m[1]);
  assert.equal(new Set(ids).size,ids.length);
});

test("camera conversion checks exact size and RGB565 colors",()=>{
  const {ctx}=browser();
  assert.equal(vm.runInContext('(()=>{let a=new Uint8Array(24576),b=new Uint8Array(49152);a[0]=248;a[2]=7;a[3]=224;a[5]=31;rgb565(a,b);return Array.from(b.slice(0,12)).join(",")})()',ctx),"255,0,0,255,0,255,0,255,0,0,255,255");
  assert.throws(()=>vm.runInContext('rgb565(new Uint8Array(1),new Uint8Array(4))',ctx),/frame size/);
});
test("camera starts disabled and stops on category exit",()=>{
  const {ctx,elements,tabs,calls}=browser();
  assert.equal(elements.get("liveStart").disabled,true);
  vm.runInContext('authenticated=true;controls();beginMonitor();cameraRunning=true;cameraControls()',ctx);
  assert.equal(elements.get("liveStop").disabled,false);
  tabs[0].click();
  assert.equal(elements.get("liveStop").disabled,true);
  assert.equal(elements.get("cameraPreview").hidden,true);
  assert.equal(calls.length,0);
});

test("monitor panel follows original IDs and unsupported controls stay disabled",()=>{
  const {ctx,elements,calls}=browser();
  for(const id of ["monitorBegin","monitorEnd","monitorState","liveCamera","liveAudio","liveStart","liveStop","liveState","cameraPreview","pose-up","pose-left","pose-center","pose-right","pose-down","monitorLED","monitorRainbow","monitorLEDOff","monitorSpeak","photo","photoLocal","record","audio","sendImage"])assert.ok(elements.has(id),id);
  vm.runInContext('authenticated=true;controls()',ctx);
  elements.get("monitorBegin").click();
  assert.equal(elements.get("monitorState").textContent,"動作確認中");
  assert.equal(elements.get("monitorEnd").disabled,false);
  elements.get("monitorEnd").click();
  assert.equal(elements.get("monitorState").textContent,"停止中");
  assert.equal(elements.get("monitorSpeak").disabled,true);
  assert.equal(calls.length,0);
});

test("offline conversation requires authentication and sends one bounded request",async()=>{
  const {elements,calls,ctx}=browser();
  const prompt=elements.get("aiPrompt");
  assert.equal(elements.get("aiSend").disabled,true);
  prompt.value="こんにちは";
  await elements.get("aiSend").click();
  assert.equal(calls.length,0);
  vm.runInContext('authenticated=true;token="0123456789abcdef0123456789abcdef";controls()',ctx);
  prompt.value="あ".repeat(65);
  await elements.get("aiSend").click();
  assert.equal(calls.length,0);
  prompt.value="こんにちは";
  await elements.get("aiSend").click();
  assert.equal(calls[0][0],"/api/ai/text");
  assert.equal(calls[0][1].body,"こんにちは");
  assert.equal(prompt.value,"");
  assert.equal(elements.get("aiReply").textContent,"こんにちは。");
  await elements.get("aiCheck").click();
  assert.equal(calls[1][0],"/api/ai/status");
  assert.match(elements.get("aiStatus").textContent,/クラウド未接続/);
});

test("shared reminders and sound selection use authenticated endpoints",async()=>{
  const {elements,calls,ctx}=browser();
  vm.runInContext('authenticated=true;token="0123456789abcdef0123456789abcdef";controls()',ctx);
  elements.get("alarmTime").value="07:30";elements.get("alarmDaily").checked=true;
  await elements.get("alarmAdd").click();
  assert.equal(calls[0][0],"/api/reminders/alarm/7/30/daily");
  assert.match(elements.get("reminderList").textContent,/#1/);
  elements.get("toneTarget").value="both";elements.get("toneChoice").value="2";
  await elements.get("toneApply").click();
  assert.equal(calls[2][0],"/api/reminders/sound/both/2");
});

test("settings save requires explicit consent for staged Wi-Fi",async()=>{
  const {elements,calls,ctx}=browser();
  vm.runInContext('authenticated=true;token="0123456789abcdef0123456789abcdef";wifiAvailable=true;wifiCommit=true;wifiState="pending";controls()',ctx);
  assert.equal(elements.get("settingsSave").disabled,true);
  await elements.get("settingsSave").click();
  assert.equal(calls.length,0);
  elements.get("wifiConsent").checked=true;
  elements.get("wifiConsent").change();
  assert.equal(elements.get("settingsSave").disabled,false);
  await elements.get("settingsSave").click();
  assert.equal(calls[0][0],"/api/settings/save/wifi");
  assert.match(elements.get("saveStatus").textContent,/保存要求/);
});

test("appearance applies only bounded validated settings over authenticated API",async()=>{
  const {elements,calls,ctx}=browser();
  assert.equal(elements.get("appearanceApply").disabled,true);
  vm.runInContext('authenticated=true;token="0123456789abcdef0123456789abcdef";controls()',ctx);
  elements.get("idleDrowsy").value="300";elements.get("idleSleep").value="60";
  await elements.get("appearanceApply").click();assert.equal(calls.length,0);
  elements.get("idleDrowsy").value="60";elements.get("idleSleep").value="300";elements.get("statusBar").checked=false;
  await elements.get("appearanceApply").click();
  assert.equal(calls[0][0],"/api/v1/display/config/60/300/hide");
  assert.equal(calls[1][0],"/api/v1/display/status");
  assert.equal(elements.get("statusBar").checked,false);
});

test("onboard music list, preview and exact path save are authenticated",async()=>{
  const {ctx,elements,calls}=browser();
  vm.runInContext('authenticated=true;token="0123456789abcdef0123456789abcdef";controls()',ctx);
  assert.equal(elements.get("sdSave").disabled,true);
  await elements.get("sdRefresh").click();
  assert.match(elements.get("sdFiles").textContent,/actual.wav/);
  elements.get("sdIndex").value="0";
  await elements.get("sdPreview").click();
  assert.equal(calls[2][0],"/api/sd/preview/0");
  elements.get("sdTime").value="07:10";elements.get("sdDaily").checked=true;
  await elements.get("sdSave").click();
  const save=calls.find(([url])=>url==="/api/sd-alarm/save");
  assert.ok(save);assert.equal(save[1].body,"daily 07:10\n/stackchan/actual.wav\n");
  assert.match(elements.get("sdStatus").textContent,/未確認/);
});
