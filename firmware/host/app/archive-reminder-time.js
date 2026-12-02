export function nextDailyDue(now,hour,minute){
 if(!Number.isFinite(now)||!Number.isInteger(hour)||hour<0||hour>23||!Number.isInteger(minute)||minute<0||minute>59)throw new Error('Invalid alarm time');
 const d=new Date(now+9*3600000),day=Date.UTC(d.getUTCFullYear(),d.getUTCMonth(),d.getUTCDate())-9*3600000;
 const due=day+hour*3600000+minute*60000;return due>now?due:due+86400000;
}
export function japaneseClock(epoch){const d=new Date(epoch+9*3600000);return {hour:d.getUTCHours(),minute:d.getUTCMinutes()};}
export function finishReminder(row,now){return row.repeat==='daily'?{...row,status:'scheduled',due:nextDailyDue(now,row.hour,row.minute),fired:now}:{...row,status:'fired',fired:now};}

/** Display metadata only; never expose directory paths or pretend a tone is a file. */
export function ringingDetails(item,settings,now){
 const timer=item?.kind==='timer';
 const epoch=timer?now:item?.due;
 const t=Number.isFinite(epoch)&&epoch>=1700000000000&&epoch<4102444800000?japaneseClock(epoch):null;
 const time=t?String(t.hour).padStart(2,'0')+':'+String(t.minute).padStart(2,'0'):'--:--';
 const sound=timer?('timerSound' in settings?settings.timerSound:settings.alarmSound):settings.alarmSound;
 const file=typeof sound?.file==='string'?sound.file.split(/[\\/]/).pop().replace(/[\x00-\x1f\x7f]/g,'').slice(0,60):'';
 return {time,label:timer?'タイマー終了':'アラーム',sound:file||'内蔵通知音'};
}
