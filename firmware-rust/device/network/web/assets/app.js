"use strict";
const $=id=>document.getElementById(id);
let token="",busy=false,authenticated=false,speaker=false,headReady=false,irReady=false,irStored=false,micReady=false,micCaptured=false;
const buttons=[...document.querySelectorAll("[data-emotion]")];
const headButtons=[...document.querySelectorAll("[data-head]")];
const names={neutral:"通常",happy:"笑顔",angry:"怒り",sad:"悲しい",sleepy:"眠い",unconfirmed:"未確認"};
function controls(){buttons.forEach(b=>b.disabled=busy||!authenticated);$("connect").disabled=busy;$("micRecord").disabled=busy||!authenticated||!micReady;$("micClear").disabled=busy||!authenticated||!micCaptured;$("micWav").disabled=busy||!authenticated||!micCaptured;$("irLearn").disabled=busy||!authenticated||!irReady;$("irClear").disabled=busy||!authenticated||!irReady;$("irSend").disabled=busy||!authenticated||!irReady||!irStored;headButtons.forEach(b=>b.disabled=busy||!authenticated||!headReady);for(const id of ["timerStart","timerStop"])$(id).disabled=busy||!authenticated;for(const id of ["volumeApply","soundTest"])$(id).disabled=busy||!authenticated||!speaker;}
async function request(path,method="GET"){
  const response=await fetch(path,{method,headers:{"X-Stackchan-Token":token},cache:"no-store",redirect:"error",signal:AbortSignal.timeout(7000)});
  if(!response.ok)throw new Error("HTTP "+response.status);
  return response.json();
}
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
  $("status").textContent=state.requested===state.applied?"接続中 · 描画確認済み":"接続中 · 描画反映待ち";
}
async function run(action){
  if(busy)return;busy=true;controls();
  try{await action();authenticated=true;}
  catch(error){authenticated=false;$("status").textContent="接続・認証エラー: "+error.message;$("applied").textContent="未確認";}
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
