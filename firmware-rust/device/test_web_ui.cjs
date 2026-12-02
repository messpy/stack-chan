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
  let pending=false;
  const calls=[];
  const ctx=vm.createContext({document:{getElementById:id=>elements.get(id),querySelectorAll:()=>[]},
    TextEncoder,AbortSignal,setInterval:()=>{},setTimeout,fetch:async (url,options)=>{
      calls.push([url,options]);
      let data={};
      if(url==="/api/wifi/stage")data={available:true,state:pending?"pending":"idle",flash_commit_enabled:false};
      if(url==="/api/wifi/upsert"||url==="/api/wifi/remove"){pending=true;data={staged:true,persistent:false,flash_commit_enabled:false};}
      if(url==="/api/wifi/cancel"){pending=false;data={cancelled:true,persistent:false};}
      return {ok:true,json:async()=>data};
    }});
  vm.runInContext(source,ctx);
  return {elements,calls,ctx};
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
