"use strict";
const $=id=>document.getElementById(id);
let token="",busy=false,authenticated=false,speaker=false,headReady=false,irReady=false,irStored=false,micReady=false,micCaptured=false;
let wifiAvailable=false,wifiState="unknown",wifiCommit=false;
const buttons=[...document.querySelectorAll("[data-emotion]")];
const headButtons=[...document.querySelectorAll("[data-head]")];
const names={neutral:"通常",happy:"笑顔",angry:"怒り",sad:"悲しい",sleepy:"眠い",unconfirmed:"未確認"};
function controls(){sdControls();appearanceControls();jogControls();wavControls();reminderControls();aiControls();cameraControls();wifiControls();buttons.forEach(b=>b.disabled=busy||!authenticated);$("connect").disabled=busy;$("micRecord").disabled=busy||!authenticated||!micReady;$("micClear").disabled=busy||!authenticated||!micCaptured;$("micWav").disabled=busy||!authenticated||!micCaptured;$("irLearn").disabled=busy||!authenticated||!irReady;$("irClear").disabled=busy||!authenticated||!irReady;$("irSend").disabled=busy||!authenticated||!irReady||!irStored;headButtons.forEach(b=>b.disabled=busy||!authenticated||!headReady||!monitorActive||(cameraRunning&&(!cameraLastFrameAt||Date.now()-cameraLastFrameAt>3000)));for(const id of ["timerStart","timerStop"])$(id).disabled=busy||!authenticated;for(const id of ["volumeApply","soundTest"])$(id).disabled=busy||!authenticated||!speaker;}
function wifiControls(){
  const editable=authenticated&&!busy&&wifiAvailable&&["idle","saved","failed"].includes(wifiState);
  for(const id of ["wifiSsid","wifiPassword","wifiUpsert","wifiRemove"])$(id).disabled=!editable;
  $("wifiCancel").disabled=busy||!authenticated||!wifiAvailable||wifiState!=="pending";
  $("wifiConsent").disabled=busy||!authenticated||!wifiCommit||wifiState!=="pending";
  $("settingsSave").disabled=busy||!authenticated||!wifiCommit||wifiState==="saving"||(wifiState==="pending"&&!$("wifiConsent").checked);
}
async function request(path,method="GET",body){
  const headers={"X-Stackchan-Token":token};
  if(body!==undefined)headers["Content-Type"]=typeof body==="string"?"text/plain;charset=UTF-8":"application/octet-stream";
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
  wifiAvailable=state.available===true;wifiCommit=wifiAvailable&&state.flash_commit_enabled===true;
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
        if(result.staged!==true||result.persistent!==false)throw new Error("unexpected response");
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
  $("wifiPassword").value="";$("wifiConsent").checked=false;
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
  $("headState").textContent=state.head_state+" · "+state.head_direction;
  $("timerStatus").textContent=state.timer+" · 残り "+state.remaining_seconds+" 秒";
  $("audioStatus").textContent=speaker?"音量 "+state.volume+" · "+state.sound:"スピーカー未検出";
  $("touchStatus").textContent=state.touch?"タッチ検出済み":"タッチ未検出";
  $("touchStatus").textContent+=" · SD起動時検出: "+(state.sd||"未確認")+"（未マウント）";
  $("requested").textContent=names[state.requested]||"不明";
  $("applied").textContent=names[state.applied]||"不明";
  await wifiStatus();
  $("status").textContent=state.requested===state.applied?"接続中 · 描画確認済み":"接続中 · 描画反映待ち";
}
async function run(action){
  if(busy)return;busy=true;controls();
  try{await action();authenticated=true;}
  catch(error){endMonitor();authenticated=false;wifiAvailable=false;wifiState="unknown";$("wifiPassword").value="";$("wifiStatus").textContent="状態未確認";$("status").textContent="接続・認証エラー: "+error.message;$("applied").textContent="未確認";}
  finally{busy=false;controls();}
}
$("connect").addEventListener("click",()=>{
  if(busy)return;
  endMonitor();token=$("token").value.trim();$("token").value="";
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
$("timerStart").addEventListener("click",()=>{const n=Number($("seconds").value);if(Number.isInteger(n)&&n>=10&&n<=7200)reminderAction("/api/timer/start/"+n);});
$("timerStop").addEventListener("click",()=>reminderAction("/api/timer/stop"));
$("volumeApply").addEventListener("click",()=>{const n=Number($("volume").value);if(Number.isInteger(n)&&n>=0&&n<=100)localAction("/api/volume/"+n);});
$("soundTest").addEventListener("click",()=>localAction("/api/sound/test"));
headButtons.forEach(b=>b.addEventListener("click",()=>{if(monitorActive&&headReady&&(!cameraRunning||(cameraLastFrameAt&&Date.now()-cameraLastFrameAt<=3000)))localAction("/api/head/"+b.dataset.head);}));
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
setInterval(()=>{if(authenticated&&!busy&&!cameraRunning)run(status);},3000);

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
  if(name!=="control")endMonitor();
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

let cameraRunning=false,cameraGeneration=0,cameraAbort=null,cameraLastFrameAt=0,monitorActive=false;
function cameraControls(){
  $("monitorBegin").disabled=!authenticated||busy||monitorActive;
  $("monitorEnd").disabled=!monitorActive;
  $("liveCamera").disabled=!authenticated||cameraRunning;
  $("liveStart").disabled=!authenticated||busy||cameraRunning;
  $("liveStop").disabled=!cameraRunning;
  $("photoLocal").disabled=!authenticated||busy||cameraRunning;
}
function beginMonitor(){
  if(!authenticated||busy)return false;
  monitorActive=true;
  $("monitorState").textContent="動作確認中";
  controls();return true;
}
function stopCamera(message="停止中"){
  cameraRunning=false;cameraGeneration++;cameraLastFrameAt=0;
  if(cameraAbort){cameraAbort.abort();cameraAbort=null;}
  const canvas=$("cameraPreview");
  canvas.hidden=true;
  const context=canvas.getContext?.("2d");
  if(context)context.clearRect(0,0,128,96);
  $("liveState").textContent=message;
  controls();
}
function endMonitor(){
  monitorActive=false;stopCamera();
  $("monitorState").textContent="停止中";
}
function rgb565(raw,target){
  if(raw.length!==24576||target.length!==49152)throw new Error("frame size mismatch");
  for(let i=0,j=0;i<raw.length;i+=2,j+=4){
    const n=raw[i]*256+raw[i+1];
    const r=n>>11,g=(n>>5)&63,b=n&31;
    target[j]=(r<<3)|(r>>2);target[j+1]=(g<<2)|(g>>4);target[j+2]=(b<<3)|(b>>2);target[j+3]=255;
  }
}
async function cameraLoop(){
  if(!authenticated||busy||cameraRunning)return;
  if(!$("liveCamera").checked){$("liveState").textContent="カメラにチェックを入れてください。";return;}
  if(!monitorActive&&!beginMonitor())return;
  cameraRunning=true;const generation=++cameraGeneration;cameraControls();
  $("liveState").textContent="LIVEに接続中…";
  try{
    const state=await request("/api/camera/status");
    if(generation!==cameraGeneration)return;
    if(state.available!==true)throw new Error("カメラ未検出または無効");
    const canvas=$("cameraPreview"),context=canvas.getContext("2d");
    const image=context.createImageData(128,96);
    while(cameraRunning&&generation===cameraGeneration&&authenticated){
      if(busy){await new Promise(r=>setTimeout(r,250));continue;}
      busy=true;controls();
      try{
        const controller=new AbortController();cameraAbort=controller;
        const deadline=setTimeout(()=>controller.abort(),4500);
        try{
          const response=await fetch("/api/camera/frame",{method:"POST",headers:{"X-Stackchan-Token":token},cache:"no-store",redirect:"error",signal:controller.signal});
          if(!response.ok){if(response.status===409){if(cameraLastFrameAt&&Date.now()-cameraLastFrameAt>3000)throw new Error("映像の更新が止まりました");await new Promise(r=>setTimeout(r,500));continue;}throw new Error("HTTP "+response.status);}
          const raw=new Uint8Array(await response.arrayBuffer());
          if(generation!==cameraGeneration||!cameraRunning)return;
          rgb565(raw,image.data);context.putImageData(image,0,0);canvas.hidden=false;
          cameraLastFrameAt=Date.now();$("liveState").textContent="LIVE中：カメラのみ · 128×96";
        }finally{clearTimeout(deadline);if(cameraAbort===controller)cameraAbort=null;}
      }finally{busy=false;controls();}
      await new Promise(r=>setTimeout(r,1000));
    }
  }catch(error){if(generation===cameraGeneration)stopCamera("映像取得失敗: "+error.message);}
  finally{if(generation===cameraGeneration)stopCamera();}
}
$("monitorBegin").addEventListener("click",beginMonitor);
$("monitorEnd").addEventListener("click",endMonitor);
$("liveStart").addEventListener("click",cameraLoop);
$("liveStop").addEventListener("click",()=>stopCamera());
document.addEventListener?.("visibilitychange",()=>{if(document.hidden)endMonitor();});

function aiControls(){
  for(const id of ["aiPrompt","aiSend","aiCheck"])$(id).disabled=busy||!authenticated;
}
$("aiCheck").addEventListener("click",()=>{
  if(!authenticated||busy)return;
  return run(async()=>{
    const state=await request("/api/ai/status");
    $("aiStatus").textContent=state.provider==="offline"&&state.generative===false?"オフライン定型応答・クラウド未接続":"状態不明";
  });
});
$("aiSend").addEventListener("click",()=>{
  if(!authenticated||busy)return;
  const prompt=$("aiPrompt").value.trim();
  if(!prompt||new TextEncoder().encode(prompt).length>192||/[\u0000-\u001f\u007f-\u009f]/u.test(prompt)){
    $("aiReply").textContent="192バイト以内のメッセージを入力してください";return;
  }
  $("aiPrompt").value="";
  $("aiReply").textContent="本体で処理中…";
  return run(async()=>{
    try{
      const result=await request("/api/ai/text","POST",prompt);
      if(result.provider!=="offline"||result.generative!==false||typeof result.reply!=="string")throw new Error("unexpected AI response");
      $("aiReply").textContent=result.reply;
    }catch(error){$("aiReply").textContent="応答を取得できませんでした";throw error;}
  });
});

let sdItems=[],sdAvailable=false,sdRtc=false;
function sdControls(){
  for(const id of ["sdRefresh","sdIndex","sdPreview","sdStop","sdTime","sdDaily","sdSave","sdDisable","sdCheck"]){
    $(id).disabled=busy||!authenticated||(["sdSave","sdDisable"].includes(id)&&!sdAvailable)||(id==="sdSave"&&!sdRtc);
  }
}
async function sdStatus(){
  const s=await request("/api/sd-alarm");sdAvailable=s.settings_available===true;sdRtc=s.rtc_persisted===true;
  $("sdStatus").textContent="状態: "+s.state+"\n音源: "+(s.filename||"なし")+"\n保存元: "+s.source+"\n次回: "+(s.next_due_ms?new Date(s.next_due_ms).toLocaleString("ja-JP",{timeZone:"Asia/Tokyo"}):"なし")+"\n設定領域: "+(sdAvailable?"利用可能":"未準備")+"\nRTC: "+(sdRtc?"保存確認済み":"未確認")+"\n音源有効: "+s.media_valid;
}
async function sdList(){
  let offset=0,items=[],partial=false,mounted=false;
  for(let page=0;page<12;page++){
    const r=await request("/api/sd/files/"+offset);
    if(!Array.isArray(r.items))throw Error("SD一覧不正");
    items.push(...r.items);partial=r.partial;mounted=r.mounted;
    if(r.next===null)break;
    if(!Number.isInteger(r.next)||r.next<=offset||r.next>48)throw Error("SD一覧不正");
    offset=r.next;
  }
  sdItems=items;
  $("sdFiles").textContent=(items.map(m=>m.index+"  "+m.path+" ("+m.seconds+"秒)").join("\n")||"対応WAVなし")+(partial?"\n一部のみ取得":"")+(mounted?"":"\nSD未マウント");
  await sdStatus();
}
function selectedSd(){const raw=$("sdIndex").value;if(raw===""||!/^\d+$/.test(raw))return null;return sdItems.find(m=>m.index===Number(raw));}
$("sdRefresh").addEventListener("click",()=>{if(authenticated&&!busy)return run(sdList);});
$("sdCheck").addEventListener("click",()=>{if(authenticated&&!busy)return run(sdStatus);});
$("sdPreview").addEventListener("click",()=>{const m=selectedSd();if(authenticated&&!busy&&m)return run(async()=>{await request("/api/sd/preview/"+m.index,"POST");$("sdStatus").textContent="試聴受付: "+m.path;});});
$("sdStop").addEventListener("click",()=>{if(authenticated&&!busy)return run(async()=>{await request("/api/reminders/stop-ringing","POST");await sdStatus();});});
$("sdSave").addEventListener("click",()=>{
  const m=selectedSd(),at=$("sdTime").value,daily=$("sdDaily").checked;
  if(!authenticated||busy||!sdAvailable||!sdRtc||!m||!/^\d{2}:\d{2}$/.test(at))return;
  if(!confirm(at+" JST "+(daily?"毎日":"次回1回")+"\n"+m.path+"\n保存して再起動しますか？"))return;
  return run(async()=>{
    const c=await request("/api/clock");
    if(!Number.isInteger(c.epoch)||!c.rtc_persisted)throw Error("本体RTC未確認");
    const [h,min]=at.split(":").map(Number);
    if(h>23||min>59)throw Error("時刻不正");
    const localDay=Math.floor((c.epoch+32400)/86400)*86400-32400;
    let due=localDay+h*3600+min*60;if(due<=c.epoch)due+=86400;
    if(due-c.epoch<60)throw Error("60秒以上先を指定してください");
    await request("/api/sd-alarm/save","POST",(daily?"daily "+at:"once "+due)+"\n"+m.path+"\n");
    $("sdStatus").textContent="保存受付。再起動後APへ再接続し登録状態を確認してください（未確認）";
    authenticated=false;sdAvailable=false;sdRtc=false;
  });
});
$("sdDisable").addEventListener("click",()=>{
  if(!authenticated||busy||!sdAvailable||!confirm("音楽アラームを解除して保存しますか？"))return;
  return run(async()=>{await request("/api/sd-alarm/disable","POST");$("sdStatus").textContent="解除受付。再起動後に確認してください（未確認）";sdAvailable=false;sdRtc=false;});
});
function reminderControls(){
  for(const id of ["alarmTime","alarmDaily","alarmAdd","reminderId","reminderCancel","reminderRefresh","toneTarget","toneChoice","toneApply","toneCheck"])$(id).disabled=busy||!authenticated;
}
async function reminderList(){
  const s=await request("/api/reminders");
  $("reminderList").textContent=s.items.map(r=>"#"+r.id+" "+(r.kind==="timer"?"タイマー 残り"+r.remaining+"秒":"アラーム "+String(r.hour).padStart(2,"0")+":"+String(r.minute).padStart(2,"0")+(r.daily?" 毎日":" 1回"))+(r.ringing?" 鳴動中":"")).join("\n")||"予約なし";
}
async function reminderAction(path){
  if(!authenticated||busy)return;
  return run(async()=>{
    try{await request(path,"POST");$("reminderResult").textContent="処理受付";await reminderList();}
    catch(e){if(e.status===400||e.status===409){$("reminderResult").textContent="入力・予約上限・時計を確認してください";}else throw e;}
  });
}
$("alarmAdd").addEventListener("click",()=>{const t=$("alarmTime").value;if(!/^\d{2}:\d{2}$/.test(t))return;const [h,m]=t.split(":").map(Number);return reminderAction("/api/reminders/alarm/"+h+"/"+m+"/"+($("alarmDaily").checked?"daily":"once"));});
$("reminderCancel").addEventListener("click",()=>{const id=Number($("reminderId").value);if(Number.isInteger(id)&&id>0&&id<=4294967295)return reminderAction("/api/reminders/cancel/"+id);});
$("reminderRefresh").addEventListener("click",()=>{if(authenticated&&!busy)return run(reminderList);});
async function toneStatus(){const s=await request("/api/reminders/sounds");const names=["標準","低音","高音"];$("toneStatus").textContent="アラーム: "+names[s.alarm]+" / タイマー: "+names[s.timer]+"（RAM）";}
$("toneApply").addEventListener("click",()=>{if(!authenticated||busy)return;const target=$("toneTarget").value,tone=$("toneChoice").value;if(!["both","alarm","timer"].includes(target)||!["0","1","2"].includes(tone))return;return run(async()=>{await request("/api/reminders/sound/"+target+"/"+tone,"POST");await toneStatus();});});
$("toneCheck").addEventListener("click",()=>{if(authenticated&&!busy)return run(toneStatus);});

function wavControls(){
  for(const id of ["wavFile","wavUpload","wavPlay","wavStop","wavCheck"])$(id).disabled=busy||!authenticated||!speaker;
}
async function wavStatus(){const s=await request("/api/audio/status");$("wavStatus").textContent=s.state+" · "+s.received+"/"+s.expected+" バイト（RAM）";}
$("wavUpload").addEventListener("click",()=>{
  if(!authenticated||busy||!speaker)return;
  const file=$("wavFile").files?.[0];
  if(!file||file.size<46||file.size>48044){$("wavStatus").textContent="最大48044バイトのPCM WAVを選択してください";return;}
  return run(async()=>{
    const bytes=new Uint8Array(await file.arrayBuffer());
    await request("/api/audio/begin/"+bytes.length,"POST");
    for(let i=0;i<bytes.length;i+=1024){await request("/api/audio/chunk/"+i,"POST",bytes.subarray(i,i+1024));$("wavStatus").textContent=Math.min(i+1024,bytes.length)+"/"+bytes.length+" バイト";}
    await wavStatus();$("wavFile").value="";
  });
});
$("wavPlay").addEventListener("click",()=>{if(authenticated&&!busy&&speaker)return run(async()=>{await request("/api/audio/play","POST");await wavStatus();});});
$("wavStop").addEventListener("click",()=>{if(authenticated&&!busy&&speaker)return run(async()=>{await request("/api/audio/stop","POST");await wavStatus();});});
$("wavCheck").addEventListener("click",()=>{if(authenticated&&!busy&&speaker)return run(wavStatus);});
$("photoLocal").addEventListener("click",()=>{
  if(!authenticated||busy||cameraRunning)return;
  return run(async()=>{
    const response=await fetch("/api/camera/frame",{method:"POST",headers:{"X-Stackchan-Token":token},cache:"no-store",redirect:"error",signal:AbortSignal.timeout(5000)});
    if(!response.ok)throw new Error("HTTP "+response.status);
    const raw=new Uint8Array(await response.arrayBuffer());
    const canvas=document.createElement("canvas");canvas.width=128;canvas.height=96;
    const context=canvas.getContext("2d"),image=context.createImageData(128,96);
    rgb565(raw,image.data);context.putImageData(image,0,0);
    const blob=await new Promise(resolve=>canvas.toBlob(resolve,"image/png"));
    if(!blob)throw new Error("PNG conversion failed");
    const url=URL.createObjectURL(blob),a=document.createElement("a");
    a.href=url;a.download="stackchan-photo.png";a.click();setTimeout(()=>URL.revokeObjectURL(url),1000);
  });
});

function jogControls(){
  for(const id of ["jogLeft","jogRight","jogUp","jogDown"])$(id).disabled=busy||!authenticated||!headReady||!monitorActive||(cameraRunning&&(!cameraLastFrameAt||Date.now()-cameraLastFrameAt>3000));
}
for(const [id,d] of [["jogLeft","left"],["jogRight","right"],["jogUp","up"],["jogDown","down"]]){
  $(id).addEventListener("click",()=>{
    if(!busy&&authenticated&&headReady&&monitorActive&&(!cameraRunning||(cameraLastFrameAt&&Date.now()-cameraLastFrameAt<=3000)))localAction("/api/head/jog/"+d);
  });
}

$("wifiConsent").addEventListener("change",wifiControls);
$("settingsSave").addEventListener("click",()=>{
  if(!authenticated||busy||!wifiCommit||wifiState==="saving")return;
  const wifi=wifiState==="pending";
  if(wifi&&!$("wifiConsent").checked)return;
  if(!confirm("設定を保存して再起動します。AP接続は切断されます。実行しますか？"))return;
  return run(async()=>{
    try{
      const r=await request(wifi?"/api/settings/save/wifi":"/api/settings/save","POST");
      if(r.accepted!==true||r.reboot_expected!==true)throw new Error("unexpected response");
      wifiState="saving";$("wifiConsent").checked=false;
      $("saveStatus").textContent="保存要求を受け付けました。本体ログと再起動後の設定で確認してください。";
    }catch(e){if(e.status===409||e.status===503){$("saveStatus").textContent="動作中のタイマー・音声・予約、設定領域を確認してください";}else throw e;}
  });
});

function appearanceControls(){
  for(const id of ["idleDrowsy","idleSleep","statusBar","appearanceApply","appearanceRead","wakeFace","healthCheck","apStop"])$(id).disabled=busy||!authenticated;
}
async function readAppearance(){
  const a=await request("/api/v1/display/status");
  $("idleDrowsy").value=String(a.drowsy_seconds);
  $("idleSleep").value=String(a.sleep_seconds);
  $("statusBar").checked=a.status_bar===true;
  $("appearanceStatus").textContent="現在: "+a.stage+" / 無操作 "+Math.floor(a.idle_ms/1000)+"秒";
}
$("appearanceRead").addEventListener("click",()=>{if(authenticated&&!busy)return run(readAppearance);});
$("appearanceApply").addEventListener("click",()=>{
  if(!authenticated||busy)return;
  const d=Number($("idleDrowsy").value),s=Number($("idleSleep").value);
  const valid=n=>Number.isInteger(n)&&(n===0||(n>=10&&n<=86400));
  if(!$("idleDrowsy").value||!$("idleSleep").value||!valid(d)||!valid(s)||(d&&s&&d>=s)){
    $("appearanceStatus").textContent="0または10〜86400秒、寝顔は眠そうな顔より後に設定";return;
  }
  return run(async()=>{await request("/api/v1/display/config/"+d+"/"+s+"/"+($("statusBar").checked?"show":"hide"),"POST");await readAppearance();});
});
$("wakeFace").addEventListener("click",()=>{if(authenticated&&!busy)return run(async()=>{await request("/api/v1/system/wake","POST");$("appearanceStatus").textContent="起床要求を受付";});});
$("healthCheck").addEventListener("click",()=>{if(authenticated&&!busy)return run(async()=>{$("healthStatus").textContent=JSON.stringify(await request("/api/v1/system/health"),null,2);});});
$("apStop").addEventListener("click",()=>{if(!authenticated||busy||!confirm("APを停止します。再接続は本体から行ってください。"))return;return run(async()=>{await request("/api/v1/wifi/ap/stop","POST");$("apResult").textContent="停止要求を受付。接続が切断されます。";});});
