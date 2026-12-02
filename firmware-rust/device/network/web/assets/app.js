"use strict";
const $=id=>document.getElementById(id);
let token="",busy=false,authenticated=false,speaker=false,headReady=false,irReady=false,irStored=false,micReady=false,micCaptured=false;
let wifiAvailable=false,wifiState="unknown";
const buttons=[...document.querySelectorAll("[data-emotion]")];
const headButtons=[...document.querySelectorAll("[data-head]")];
const names={neutral:"通常",happy:"笑顔",angry:"怒り",sad:"悲しい",sleepy:"眠い",unconfirmed:"未確認"};
function controls(){wifiControls();buttons.forEach(b=>b.disabled=busy||!authenticated);$("connect").disabled=busy;$("micRecord").disabled=busy||!authenticated||!micReady;$("micClear").disabled=busy||!authenticated||!micCaptured;$("micWav").disabled=busy||!authenticated||!micCaptured;$("irLearn").disabled=busy||!authenticated||!irReady;$("irClear").disabled=busy||!authenticated||!irReady;$("irSend").disabled=busy||!authenticated||!irReady||!irStored;headButtons.forEach(b=>b.disabled=busy||!authenticated||!headReady);for(const id of ["timerStart","timerStop"])$(id).disabled=busy||!authenticated;for(const id of ["volumeApply","soundTest"])$(id).disabled=busy||!authenticated||!speaker;}
function wifiControls(){
  const editable=authenticated&&!busy&&wifiAvailable&&["idle","saved","failed"].includes(wifiState);
  for(const id of ["wifiSsid","wifiPassword","wifiUpsert","wifiRemove"])$(id).disabled=!editable;
  $("wifiCancel").disabled=busy||!authenticated||!wifiAvailable||wifiState!=="pending";
}
async function request(path,method="GET",body){
  const headers={"X-Stackchan-Token":token};
  if(body!==undefined)headers["Content-Type"]="text/plain;charset=UTF-8";
  const response=await fetch(path,{method,headers,body,cache:"no-store",redirect:"error",signal:AbortSignal.timeout(7000)});
  if(!response.ok){const error=new Error("HTTP "+response.status);error.status=response.status;throw error;}

  return response.json();
}
function validWifiSsid(ssid){
  const length=new TextEncoder().encode(ssid).length;
  return length>=1&&length<=32&&!/[\u0000-\u001f\u007f-\u009f]/u.test(ssid);
}
function validWifiPassword(password){return /^[\x20-\x7e]{8,63}$/.test(password);}
async function wifiStatus(){
  const state=await request("/api/wifi/stage");
  wifiAvailable=state.available===true&&state.flash_commit_enabled===false;
  wifiState=state.state;
  const labels={idle:"変更候補なし",pending:"変更候補あり（RAMのみ・未保存）",saving:"処理中",saved:"既存状態を確認してください",failed:"処理失敗"};
  $("wifiStatus").textContent=wifiAvailable?(labels[wifiState]||"状態不明"):"設定変更機能は利用できません";
}
async function wifiAction(path,body){
  return run(async()=>{
    try{
      const result=await request(path,"POST",body);
      if(path==="/api/wifi/cancel"){
        if(result.cancelled!==true||result.persistent!==false)throw new Error("unexpected response");
        $("wifiResult").textContent="変更候補を取り消しました";
      }else{
        if(result.staged!==true||result.persistent!==false||result.flash_commit_enabled!==false)throw new Error("unexpected response");
        $("wifiResult").textContent="変更候補を受け付けました。未保存・未接続です";
      }
    }catch(error){
      if(![400,409,503].includes(error.status))throw error;
      $("wifiResult").textContent=({400:"入力内容またはSSIDを確認してください",409:"変更候補が残っているか、登録上限です",503:"設定機能が利用できません"})[error.status];
    }
    await wifiStatus();
  });
}
function stageWifi(remove){
  if(busy||!authenticated||!wifiAvailable||!["idle","saved","failed"].includes(wifiState))return;
  const ssid=$("wifiSsid").value,password=$("wifiPassword").value;
  $("wifiPassword").value="";
  if(!validWifiSsid(ssid)||(!remove&&!validWifiPassword(password))){
    $("wifiResult").textContent="SSIDまたはパスワードの形式が不正です";return;
  }
  return wifiAction(remove?"/api/wifi/remove":"/api/wifi/upsert",remove?ssid:ssid+"\n"+password);
}
$("wifiUpsert").addEventListener("click",()=>stageWifi(false));
$("wifiRemove").addEventListener("click",()=>stageWifi(true));
$("wifiCancel").addEventListener("click",()=>{
  if(authenticated&&!busy&&wifiAvailable&&wifiState==="pending")return wifiAction("/api/wifi/cancel");
});
async function status(){
  const state=await request("/api/status");
  speaker=state.speaker===true;
  micReady=["Ready","Captured"].includes(state.mic_state);micCaptured=state.mic_state==="Captured";
  $("micStatus").textContent=state.mic_state+" · L "+state.mic_left_peak+" / R "+state.mic_right_peak;
  irReady=!["Disabled","Learning","Sending"].includes(state.ir_state)&&typeof state.ir_state==="string";irStored=state.ir_count>0;
  $("irStatus").textContent=state.ir_state+" · パルス "+state.ir_count;
  headReady=["Ready","PositionReadback"].includes(state.head_state);
  $("headStatus").textContent=state.head_state+" · "+state.head_direction;
  $("timerStatus").textContent=state.timer+" · 残り "+state.remaining_seconds+" 秒";
  $("audioStatus").textContent=speaker?"音量 "+state.volume+" · "+state.sound:"スピーカー未検出";
  $("touchStatus").textContent=state.touch?"タッチ検出済み":"タッチ未検出";
  $("requested").textContent=names[state.requested]||"不明";
  $("applied").textContent=names[state.applied]||"不明";
  await wifiStatus();
  $("status").textContent=state.requested===state.applied?"接続中 · 描画確認済み":"接続中 · 描画反映待ち";
}
async function run(action){
  if(busy)return;busy=true;controls();
  try{await action();authenticated=true;}
  catch(error){authenticated=false;wifiAvailable=false;wifiState="unknown";$("wifiPassword").value="";$("wifiStatus").textContent="状態未確認";$("status").textContent="接続・認証エラー: "+error.message;$("applied").textContent="未確認";}
  finally{busy=false;controls();}
}
$("connect").addEventListener("click",()=>{
  if(busy)return;
  token=$("token").value.trim();$("token").value="";
  if(!/^[0-9a-f]{32}$/.test(token)){authenticated=false;$("status").textContent="32文字の16進トークンが必要です";controls();return;}
  run(async()=>{
    await status();
    const now=new Date();
    await request("/api/clock/sync/"+Math.floor(now.getTime()/1000)+"/"+(-now.getTimezoneOffset()),"POST");
    $("status").textContent="接続中 · スマホ時刻同期済み（RAM）";
  });
});
buttons.forEach(button=>button.addEventListener("click",()=>run(async()=>{
  await request("/api/expression/"+button.dataset.emotion,"POST");
  $("status").textContent="要求受付 · 描画反映待ち";
  await new Promise(resolve=>setTimeout(resolve,350));
  await status();
})));
function localAction(path){run(async()=>{await request(path,"POST");await status();});}
$("timerStart").addEventListener("click",()=>{const n=Number($("seconds").value);if(Number.isInteger(n)&&n>=10&&n<=7200)localAction("/api/timer/start/"+n);});
$("timerStop").addEventListener("click",()=>localAction("/api/timer/stop"));
$("volumeApply").addEventListener("click",()=>{const n=Number($("volume").value);if(Number.isInteger(n)&&n>=0&&n<=100)localAction("/api/volume/"+n);});
$("soundTest").addEventListener("click",()=>localAction("/api/sound/test"));
headButtons.forEach(b=>b.addEventListener("click",()=>localAction("/api/head/"+b.dataset.head)));
$("irLearn").addEventListener("click",()=>localAction("/api/ir/learn"));
$("irSend").addEventListener("click",()=>localAction("/api/ir/send"));
$("irClear").addEventListener("click",()=>localAction("/api/ir/clear"));
$("micRecord").addEventListener("click",()=>localAction("/api/mic/record"));
$("micClear").addEventListener("click",()=>localAction("/api/mic/clear"));
$("micWav").addEventListener("click",()=>run(async()=>{
  const response=await fetch("/api/mic/wav",{headers:{"X-Stackchan-Token":token},cache:"no-store",redirect:"error",signal:AbortSignal.timeout(7000)});
  if(!response.ok)throw new Error("HTTP "+response.status);
  const blob=await response.blob();
  if(blob.size!==16044)throw new Error("WAV size mismatch");
  const url=URL.createObjectURL(blob);const a=document.createElement("a");
  a.href=url;a.download="stackchan-mic.wav";a.click();setTimeout(()=>URL.revokeObjectURL(url),1000);
  await status();
}));
setInterval(()=>{if(authenticated&&!busy)run(status);},3000);

 // Category layout follows the stackchan-super on-device browser.
const categoryTabs=[...document.querySelectorAll("[data-category-link]")];
const categoryPanels=[...document.querySelectorAll("[data-category]")];
function showCategory(name){
  if(!categoryTabs.some(tab=>tab.dataset.categoryLink===name))return false;
  categoryTabs.forEach(tab=>{
    const selected=tab.dataset.categoryLink===name;
    tab.setAttribute("aria-selected",String(selected));
    tab.tabIndex=selected?0:-1;
  });
  categoryPanels.forEach(panel=>panel.hidden=panel.dataset.category!==name);
  return true;
}
categoryTabs.forEach((tab,index)=>{
  tab.addEventListener("click",()=>showCategory(tab.dataset.categoryLink));
  tab.addEventListener("keydown",event=>{
    let next;
    if(event.key==="ArrowRight")next=(index+1)%categoryTabs.length;
    else if(event.key==="ArrowLeft")next=(index+categoryTabs.length-1)%categoryTabs.length;
    else if(event.key==="Home")next=0;
    else if(event.key==="End")next=categoryTabs.length-1;
    else return;
    event.preventDefault();
    const target=categoryTabs[next];
    showCategory(target.dataset.categoryLink);
    target.focus();
  });
});
