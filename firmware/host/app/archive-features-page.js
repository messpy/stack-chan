export const CHAT_TEXT_HTML=`<section><h2>文章でAIに話しかける</h2><p>選択中のAIサービスへ文章を送ります。マイクは使いません。回答から家電・サーボ・カメラは操作しません。</p><textarea id="aiText" rows="3" maxlength="2000" style="width:100%;box-sizing:border-box" aria-label="AIへの文章"></textarea><p><label><input id="aiTextSpeak" type="checkbox">本体で回答を読み上げる</label></p><button id="aiTextSend">送信</button><button id="aiTextCancel" disabled>キャンセル</button><p id="aiTextState" role="status"></p><p id="aiTextAnswer" style="white-space:pre-wrap"></p></section>`;
export const FEATURE_HTML=`<section><h2>オフライン音声操作</h2><p>KoeAct-JPを本体で実行します。「音量を上げて」「右を向いて」など、音量・首の向き・表情・LEDの操作に対応。ボタンを押して4秒以内に話してください。</p><button id="voiceListen">本体で4秒間聞き取る</button><button id="voiceCancel">中止</button><p id="voiceState" role="status"></p></section><section><h2>赤外線リモコン</h2><p id="irHardware"></p><button id="irBuiltin" hidden>本体内蔵IRに切替</button><fieldset id="irExternal" hidden><legend>外付けIRの接続設定</legend><label>送信 <select id="irTX"><option value="1">GPIO1</option><option value="2">GPIO2</option></select></label><label>受信 <select id="irRX"><option value="2">GPIO2</option><option value="1">GPIO1</option></select></label><label><input id="irWired" type="checkbox">配線・3.3V信号対応を確認した</label><button id="irConfigure">接続設定を保存</button></fieldset><p><input id="irID" maxlength="32" placeholder="登録ID（例 tv-power）"><input id="irLabel" maxlength="40" placeholder="ボタン名（例 テレビ電源）"><input id="irPhrase" maxlength="60" placeholder="音声命令（例 テレビの電源を操作して）"></p><button id="irLearn">10秒間学習</button><button id="irCancel">学習中止</button><p><select id="irCommands"></select><button id="irSend">試送信</button><button id="irDelete">削除</button></p><p id="irState" role="status">赤外線の状態を確認中…</p></section><section><h2>AIスケジュール</h2><p>毎日、日本時間で切り替えます。手動変更は次の予約時刻まで優先。時計未設定では動きません。</p><label><input id="scheduleEnabled" type="checkbox">有効</label> <label>ON <input id="scheduleOn" type="time" value="08:00"></label> <label>OFF <input id="scheduleOff" type="time" value="23:00"></label><button id="scheduleSave">保存</button><p id="scheduleState" role="status"></p></section><section><h2>見守りカメラ</h2><p>本体だけで画像の変化を検知します。起動時は停止。会話・撮影中は見送ります。画像の保存・外部送信は行いません。</p><label>間隔 <select id="watchInterval"><option value="30">30秒</option><option value="60" selected>60秒</option><option value="300">5分</option></select></label> <label>感度 <select id="watchSensitivity"><option value="low">低</option><option value="medium" selected>中</option><option value="high">高</option></select></label> <label>範囲 <select id="watchROI"><option value="all">全体</option><option value="center">中央</option></select></label><p><button id="watchStart">設定して開始</button><button id="watchStop">停止</button><button id="watchTest">本体通知テスト</button><button id="watchRefresh">状態更新</button></p><p id="watchState" role="status"></p><div id="watchEvents"></div></section>`;
export default `(()=>{
 const node=id=>document.getElementById(id);let pending='',poll,playing=false,irPoll;
 const showError=(id,e)=>{node(id).textContent=e.message;};
 let voiceTimer;
 async function voice(){const s=await rpc('/voice/status');node('voiceState').textContent=s.error||({recording:'4秒間聞いています…',thinking:'本体で認識中…',completed:'操作しました',rejected:'対応する命令として認識できませんでした',idle:'待機中'}[s.state]||s.state);clearTimeout(voiceTimer);if(['recording','thinking','acting'].includes(s.state))voiceTimer=setTimeout(()=>voice().catch(e=>showError('voiceState',e)),1000);}
 node('voiceListen').onclick=async()=>{try{await rpc('/voice/listen');await voice();}catch(e){showError('voiceState',e);}};
 node('voiceCancel').onclick=async()=>{try{await rpc('/voice/cancel');await voice();}catch(e){showError('voiceState',e);}};
 function scheduleIR(delay){
  clearTimeout(irPoll);
  irPoll=setTimeout(()=>{
   if(document.hidden||node('view-settings').hidden){scheduleIR(2000);return;}
   ir().catch(e=>{node('irState').classList.remove('ir-waiting');showError('irState',e);scheduleIR(2000);});
  },delay);
 }
 async function ir(){
  clearTimeout(irPoll);
  const s=await rpc('/ir/status');
  node('irExternal').hidden=!!s.builtIn;
  node('irBuiltin').hidden=!s.builtIn||s.mode==='builtin';
  node('irHardware').textContent=s.mode==='builtin'?'本体内蔵IRで学習・送信できます。':s.configured?'外付けIRを使用中です。':'外付けIR送受信モジュールをPort Aに接続してください。';
  const select=node('irCommands'),previous=select.value;
  select.textContent='';
  for(const c of s.commands){const option=document.createElement('option');option.value=c.id;option.textContent=c.label+(c.repeatOnly?'（再学習が必要）':'');select.appendChild(option);}
  if(s.commands.some(c=>c.id===previous))select.value=previous;
  const state=node('irState');
  state.classList.toggle('ir-waiting',!!s.learning);
  if(s.learning){
   const remaining=s.learning.remainingSeconds;
   state.textContent='赤外線を受信待機中'+(Number.isInteger(remaining)?'（残り'+remaining+'秒）':'')+'。リモコンを本体に向けてボタンを1回押してください。';
  }else if(s.error)state.textContent=s.error;
  else if(s.lastReception?.state==='saved')state.textContent='赤外線を受信し、登録しました。';
  else state.textContent='赤外線は待機していません。';
  scheduleIR(s.learning?500:2000);
 }
 for(const [id,op,args]of [['irBuiltin','/ir/configure',()=>({mode:'builtin',confirmed:true})],['irConfigure','/ir/configure',()=>({tx:Number(node('irTX').value),rx:Number(node('irRX').value),confirmed:node('irWired').checked})],['irLearn','/ir/learn/start',()=>({id:node('irID').value,label:node('irLabel').value,phrase:node('irPhrase').value})],['irCancel','/ir/learn/cancel',()=>({})],['irSend','/ir/send',()=>({id:node('irCommands').value})],['irDelete','/ir/delete',()=>({id:node('irCommands').value,confirmed:confirm('選んだ赤外線ボタンを削除しますか？')})]])node(id).onclick=async()=>{try{await rpc(op,args());await ir();}catch(e){showError('irState',e);}};
 ir().catch(e=>{showError('irState',e);scheduleIR(2000);});
 const format=n=>String(Math.floor(n/60)).padStart(2,'0')+':'+String(n%60).padStart(2,'0');
 const minute=value=>{if(!/^\\d{2}:\\d{2}$/.test(value))throw Error('時刻を入力してください');return Number(value.slice(0,2))*60+Number(value.slice(3));};
 async function schedule(){const s=await rpc('/ai-schedule/status');node('scheduleEnabled').checked=s.enabled;node('scheduleOn').value=format(s.on);node('scheduleOff').value=format(s.off);node('scheduleState').textContent=s.error||'設定済み（日本時間）';}
 node('scheduleSave').onclick=async()=>{try{await rpc('/ai-schedule/configure',{enabled:node('scheduleEnabled').checked,on:minute(node('scheduleOn').value),off:minute(node('scheduleOff').value)});await schedule();}catch(e){showError('scheduleState',e);}};
 async function watch(){const s=await rpc('/camera-watch/status');node('watchState').textContent=(s.enabled?'見守り中':'停止中')+' / 差分 '+Math.round(s.ratio*100)+'% / '+(s.error||'正常');node('watchEvents').textContent=s.events.map(e=>new Date(e.at).toLocaleString()+' 変化 '+Math.round(e.ratio*100)+'%').join(' / ');}
 node('watchStart').onclick=async()=>{try{await rpc('/camera-watch/configure',{enabled:true,interval:Number(node('watchInterval').value),sensitivity:node('watchSensitivity').value,roi:node('watchROI').value});await watch();}catch(e){showError('watchState',e);}};
 node('watchStop').onclick=async()=>{try{await rpc('/camera-watch/stop');await watch();}catch(e){showError('watchState',e);}};
 node('watchTest').onclick=async()=>{try{await rpc('/camera-watch/test');await watch();}catch(e){showError('watchState',e);}};
 node('watchRefresh').onclick=()=>watch().catch(e=>showError('watchState',e));
 const finish=()=>{pending='';clearTimeout(poll);node('aiTextSend').disabled=false;node('aiTextCancel').disabled=true;};
 async function check(){const id=pending;if(!id)return;try{const s=await rpc('/chat/text/status',{id});if(id!==pending)return;node('aiTextState').textContent=s.state==='pending'?'回答を待っています…':s.error||s.speechError||(s.spoken?'回答・読み上げ完了':s.state==='completed'?'回答を取得しました（文章のみ）':s.state);if(s.answer)node('aiTextAnswer').textContent=s.answer;if(s.state==='pending')poll=setTimeout(check,1500);else finish();}catch(e){showError('aiTextState',e);finish();}}
 node('aiTextSend').onclick=async()=>{if(pending)return;pending=Date.now().toString(36)+'-'+Math.random().toString(36).slice(2,10);node('aiTextSend').disabled=true;node('aiTextCancel').disabled=false;node('aiTextAnswer').textContent='';node('aiTextState').textContent='送信しています…';try{await rpc('/chat/text',{id:pending,text:node('aiText').value,speak:node('aiTextSpeak').checked});await check();}catch(e){if(e.networkFailure&&pending){node('aiTextState').textContent='送信状態を確認しています…';await check();}else{showError('aiTextState',e);finish();}}};
 node('aiTextCancel').onclick=async()=>{try{await rpc('/chat/text/cancel',{id:pending});node('aiTextState').textContent='キャンセルしました';finish();}catch(e){showError('aiTextState',e);}};
 node('libraryPlayFull').onclick=async()=>{if(playing)return;playing=true;node('libraryPlayFull').disabled=true;try{await rpc('/audio-library/play',{name:node('reminderLibrary').value});let s;do{await new Promise(r=>setTimeout(r,1000));s=await rpc('/audio-library/status');node('reminderSoundState').textContent=s.state==='playing'?'本体で再生中…':s.error||({completed:'本体で再生完了',stopped:'再生を停止しました'}[s.state]||s.state);}while(s.state==='playing');}catch(e){showError('reminderSoundState',e);}finally{playing=false;node('libraryPlayFull').disabled=false;}};
 node('libraryDelete').onclick=async()=>{if(!confirm('選んだ保存済み音声を削除しますか？通知音に使用中の音声は削除できません。'))return;try{await rpc('/alarm-sound/delete',{name:node('reminderLibrary').value,confirmed:true});node('reminderSoundState').textContent='削除しました。音声一覧を更新するには画面を再読み込みしてください';}catch(e){showError('reminderSoundState',e);}};
 node('libraryStop').onclick=async()=>{try{await rpc('/audio-library/stop');}catch(e){showError('reminderSoundState',e);}};
 schedule().catch(e=>showError('scheduleState',e));watch().catch(e=>showError('watchState',e));
})();`;
