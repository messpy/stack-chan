const validId=id=>typeof id==='string'&&/^[a-z0-9-]{1,32}$/.test(id);
export function validateIR(record){
 if(!record||!validId(record.id)||typeof record.label!=='string'||record.label.length<1||record.label.length>40||!Array.isArray(record.pulses)||record.pulses.length<3||record.pulses.length>512||record.pulses.some(n=>!Number.isInteger(n)||n<100||n>15000)||record.pulses.reduce((a,b)=>a+b,0)>250000||!Number.isInteger(record.carrier)||record.carrier<30000||record.carrier>56000)throw new Error('赤外線データが不正です');
 const phrase=record.phrase||'';
 if(typeof phrase!=='string'||phrase.length>60||phrase&&(!phrase.endsWith('して')||/[?？]|しない|しないで|するな|しなく|やめて/.test(phrase)))throw new Error('音声命令は「して」で終わる明確な命令にしてください');
 return {id:record.id,label:record.label,pulses:record.pulses.slice(),carrier:record.carrier,phrase};
}
function isNecRepeat(pulses){
 // A held NEC button can send just a leader, a short space and a final mark.
 // Some RMT captures also include the trailing idle interval.
 return (pulses.length===3||pulses.length===4&&pulses[3]>=10000)
   && pulses[0]>=8000&&pulses[0]<=10000
   && pulses[1]>=1700&&pulses[1]<=2800
   && pulses[2]>=350&&pulses[2]<=800;
}
function commandStatus({id,label,phrase,pulses,carrier}){
 return {id,label,phrase,pulseCount:pulses?.length,carrierHz:carrier,repeatOnly:Array.isArray(pulses)&&isNecRepeat(pulses)};
}
export function createIRRemote({read,save,backend,builtIn=false,available=()=>true,now=()=>Date.now(),onWaiting=()=>{},log=()=>{}}){
 let learning=null,traceCapture=null,error='',last=null,lastReception=null,lastSend=-Infinity,minuteSends=[];
 const data=()=>read()||{configured:false,commands:[]};
 const external=d=>d.configured===true&&[1,2].includes(d.tx)&&[1,2].includes(d.rx)&&d.tx!==d.rx;
 const connection=d=>external(d)&&d.mode!=='builtin'?{mode:'external',tx:d.tx,rx:d.rx}:builtIn?{mode:'builtin',tx:5,rx:10}:null;
 const checked=()=>{const d=data(),pins=connection(d);if(!pins)throw new Error('外付けIR送受信モジュールをPort Aへ接続・設定してください');return {...d,...pins};};
 const status=()=>({configured:!!connection(data()),mode:connection(data())?.mode||null,builtIn,learning:learning?{
   id:learning.id,label:learning.label,until:learning.until,remainingSeconds:Math.max(0,Math.ceil((learning.until-now())/1000))
 }:null,error,last,lastReception,commands:(data().commands||[]).map(commandStatus)});
 function indicate(waiting){
  try{onWaiting(waiting);}catch(_){log('stage=led result=failed');}
 }
 function finishLearning(result,message=''){
  const request=learning;
  learning=null;
  error=message;
  try{backend.close();}catch(_){log('stage=close result=failed');}
  if(request){
   if(request.trace){
    traceCapture={...traceCapture,state:result,...(message?{error:message}:{})};
   }else lastReception={id:request.id,state:result,at:now()};
   indicate(false);
   log('stage=receive result='+result);
  }
  return status();
 }
 const cancel=()=>finishLearning('cancelled');
 function send(id){const d=checked(),record=validateIR((d.commands||[]).find(c=>c.id===id));
  if(learning||!available())throw new Error('本体の処理・学習が終わってから送信してください');
  if(isNecRepeat(record.pulses))throw new Error('長押しの繰り返し信号です。学習し直してください。');
  minuteSends=minuteSends.filter(t=>now()-t<60000);if(now()-lastSend<500||minuteSends.length>=20)throw new Error('送信間隔を空けてください');
  lastSend=now();minuteSends.push(lastSend);
  try{backend.transmit(d.tx,new Uint16Array(record.pulses).buffer,record.carrier);}
  catch(cause){log('stage=send result=failed');throw cause;}
  last={id,at:now(),state:'sent',applianceConfirmed:false};
  log('stage=send result=sent');
  return status();
 }
 return {status,cancel,send,
 traceStatus:()=>traceCapture||{state:'idle'},
 startTrace(){
  const d=checked();
  if(learning||!available())throw new Error('本体で処理中です');
  backend.receiveStart(d.rx,true);
  learning={id:'trace',label:'フレーム計測',trace:true,until:now()+10000};
  traceCapture={state:'waiting',idleThresholdUs:150000,tickUs:10};
  error='';indicate(true);
  log('stage=trace result=waiting');
  return traceCapture;
 },
 exportSignal(id){
  const record=validateIR((data().commands||[]).find(command=>command.id===id));
  return {id:record.id,carrierHz:record.carrier,pulsesUs:record.pulses};
 },configure(args){
  if(args.mode==='builtin'){
   if(!builtIn||args.confirmed!==true)throw new Error('本体内蔵IRを使用できません');
   cancel();save({...data(),mode:'builtin'});return status();
  }
  if(args.confirmed!==true||![1,2].includes(args.tx)||![1,2].includes(args.rx)||args.tx===args.rx)throw new Error('Port Aの配線を確認してGPIO1/2を指定してください');
  cancel();save({...data(),configured:true,mode:'external',tx:args.tx,rx:args.rx});return status();
 },learn(args){const d=checked();if(learning||!available())throw new Error('本体で処理中です');if(!validId(args.id)||typeof args.label!=='string'||!args.label.trim()||args.label.length>40)throw new Error('登録名・IDを確認してください');if((d.commands||[]).length>=12&&!(d.commands||[]).some(c=>c.id===args.id))throw new Error('登録は12件までです');
  // Validate names/voice phrase before acquiring a hardware resource.
  validateIR({...args,pulses:[1000,1000,1000],carrier:38000});
  try{backend.receiveStart(d.rx);}
  catch(cause){
   error='赤外線の受信を開始できませんでした。';
   const code=/^IR receiver setup failed \((-?\d+)\)$/.exec(String(cause?.message||''));
   log('stage=receive-start result=failed'+(code?' sdkCode='+code[1]:''));
   throw Error(error);
  }
  learning={id:args.id,label:args.label,phrase:args.phrase||'',rx:d.rx,until:now()+10000};
  error='';lastReception=null;indicate(true);
  log('stage=receive result=waiting mode='+d.mode);
  return status();
 },tick(){
  if(!learning)return;
  try{
   if(now()>=learning.until){finishLearning('timeout','10秒以内に信号を受信できませんでした。');return;}
   const bytes=backend.receivePoll();
   if(!bytes)return;
   if(learning.trace){
    const pulses=Array.from(new Int32Array(bytes));
    if(!pulses.length)throw Error('empty receive trace');
    traceCapture={...traceCapture,rawSignedUs:pulses};
    finishLearning('captured');
    return;
   }
   const pulses=Array.from(new Uint16Array(bytes));
   if(isNecRepeat(pulses)){
    log('stage=receive result=ignored-repeat');
    backend.receiveStart(learning.rx);
    return;
   }
   const item=validateIR({...learning,pulses,carrier:38000}),d=data();
   save({...d,commands:[...(d.commands||[]).filter(c=>c.id!==item.id),item]});
   finishLearning('saved');
  }catch(_){finishLearning('failed','信号の受信または保存に失敗しました。');}
 },
 delete(args){if(args.confirmed!==true||!validId(args.id)||learning)throw new Error('削除を確認してください');save({...data(),commands:(data().commands||[]).filter(c=>c.id!==args.id)});return status();},
 voice(text,checkOnly=false){const phrase=String(text||'').trim();const matches=(data().commands||[]).filter(c=>c.phrase&&c.phrase===phrase);if(matches.length!==1)return false;if(checkOnly)return true;send(matches[0].id);return true;}
 };
}
