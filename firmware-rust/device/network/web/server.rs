use core::fmt::Write as _;
use embassy_net::{Stack, tcp::TcpSocket};
use embassy_time::{Duration, Timer, with_timeout};
use embedded_io_async::Write as _;
use log::info;
use stackchan_super_core::network::web::{self, Route, Reject, MAX_REQUEST};
use crate::{face,runtime,api::{self,Command}};
use stackchan_super_core::Error;
use super::super::config;

const INDEX: &str = include_str!("assets/index.html");
const CSS: &str = include_str!("assets/style.css");
const JS: &str = include_str!("assets/app.js");

fn json_string<const N:usize>(out:&mut heapless::String<N>,text:&str)->Result<(),()>{
    out.push('"')?;
    for ch in text.chars(){if ch.is_control(){return Err(())}if ch=='"'||ch=='\\'{out.push('\\')?;}out.push(ch)?;}
    out.push('"')
}
async fn reply(socket: &mut TcpSocket<'_>, status: &str, mime: &str, body: &str) {
    let mut head = heapless::String::<512>::new();
    if write!(head, "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\r\n",status,mime,body.len()).is_err() { return; }
    if socket.write_all(head.as_bytes()).await.is_ok() {
        let _ = socket.write_all(body.as_bytes()).await;
        let _ = socket.flush().await;
    }
}

async fn wav(socket:&mut TcpSocket<'_>){
    use stackchan_super_core::audio::capture::{PCM_BYTES,WAV_BYTES,wav_header};
    let mut chunk=[0u8;512];
    if runtime::mic::copy_chunk(0,&mut chunk).is_none(){
        reply(socket,"409 Conflict","application/json","{\"error\":\"no capture\"}").await;return;
    }
    let mut head=heapless::String::<256>::new();
    if write!(head,"HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Disposition: attachment; filename=stackchan-mic.wav\r\n\r\n",WAV_BYTES).is_err(){return;}
    if socket.write_all(head.as_bytes()).await.is_err()||socket.write_all(&wav_header()).await.is_err(){return;}
    let mut offset=0;
    while offset<PCM_BYTES{
        let Some(n)=runtime::mic::copy_chunk(offset,&mut chunk) else{return;};
        if n==0||socket.write_all(&chunk[..n]).await.is_err(){return;}
        offset+=n;
    }
    let _=socket.flush().await;
}
async fn camera_frame(socket:&mut TcpSocket<'_>){
    let frame=match api::capture().await{Ok(f)=>f,Err(e)=>{action_result(socket,Err(e)).await;return;}};
    send_frame(socket,&frame).await;
}
async fn send_frame(socket:&mut TcpSocket<'_>,frame:&[u8]){
    let mut head=heapless::String::<256>::new();
    if write!(head,"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n",frame.len()).is_err(){return;}
    if socket.write_all(head.as_bytes()).await.is_err(){return;}
    for chunk in frame.chunks(1024){if socket.write_all(chunk).await.is_err(){return;}}
    let _=socket.flush().await;
}
async fn action_result(socket:&mut TcpSocket<'_>, result:Result<(),Error>){
    let (status,body)=match result {
        Ok(())=>("202 Accepted","{\"accepted\":true}"),
        Err(Error::Busy)=>("409 Conflict","{\"error\":\"busy\"}"),
        Err(Error::Unsupported)=>("503 Service Unavailable","{\"error\":\"hardware unavailable\"}"),
        Err(_)=>("400 Bad Request","{\"error\":\"invalid input\"}"),
    };
    reply(socket,status,"application/json",body).await;
}
async fn stage_result(socket:&mut TcpSocket<'_>,result:Result<(),stackchan_super_core::storage::StorageError>){
    use stackchan_super_core::storage::StorageError;
    let (status,body)=match result {
        Ok(())=>("202 Accepted","{\"staged\":true,\"persistent\":false}"),
        Err(StorageError::Exhausted)=>("409 Conflict","{\"error\":\"pending or profile capacity\"}"),
        Err(StorageError::Unavailable)=>("503 Service Unavailable","{\"error\":\"settings unavailable\"}"),
        Err(_)=>("400 Bad Request","{\"error\":\"invalid settings\"}"),
    };
    reply(socket,status,"application/json",body).await;
}
async fn job_accepted(socket:&mut TcpSocket<'_>,result:Result<u32,Error>){
    match result{Ok(id)=>{let mut body=heapless::String::<96>::new();let _=write!(body,"{{\"job_id\":{},\"status\":\"queued\"}}",id);reply(socket,"202 Accepted","application/json",&body).await;},Err(e)=>action_result(socket,Err(e)).await}
}
async fn handle(socket:&mut TcpSocket<'_>, request:&[u8]) {
    let json = "application/json";
    let route=web::route(request,config::WEB_TOKEN);
    if crate::storage::request::commit_requested()&&route.is_ok()&&request.starts_with(b"POST "){
        reply(socket,"409 Conflict",json,"{\"error\":\"settings commit in progress\"}").await;return;
    }
    match route {
        Ok(Route::Index) => reply(socket,"200 OK","text/html; charset=utf-8",INDEX).await,
        Ok(Route::Css) => reply(socket,"200 OK","text/css; charset=utf-8",CSS).await,
        Ok(Route::Js) => reply(socket,"200 OK","text/javascript; charset=utf-8",JS).await,
        Ok(Route::JobCamera)=>job_accepted(socket,api::queue_camera()).await,
        Ok(Route::JobPrompt)=>{
            let result=core::str::from_utf8(request).ok().and_then(|r|r.split_once("\r\n\r\n").map(|(_,body)|body)).ok_or(Error::InvalidInput).and_then(api::queue_prompt);
            job_accepted(socket,result).await;
        },
        Ok(Route::JobStatus(id))=>{
            if let Some(s)=api::job_status(id){
                let mut body=heapless::String::<192>::new();
                let error=match s.error{Some(Error::Busy)=>"busy",Some(Error::Unsupported)=>"unsupported",Some(_)=>"failed",None=>""};
                let _=write!(body,"{{\"job_id\":{},\"kind\":\"{:?}\",\"status\":\"{:?}\",\"error\":\"{}\"}}",s.id,s.kind,s.phase,error);
                reply(socket,"200 OK",json,&body).await;
            }else{reply(socket,"404 Not Found",json,"{}").await;}
        },
        Ok(Route::JobAnswer(id))=>{
            match api::job_answer(id){Ok(a)=>{let mut body=heapless::String::<384>::new();let _=write!(body,"{{\"provider\":\"offline\",\"generative\":false,\"handled\":{},\"reply\":\"{}\"}}",a.handled,a.reply);reply(socket,"200 OK",json,&body).await;},Err(e)=>action_result(socket,Err(e)).await}
        },
        Ok(Route::JobFrame(id))=>match api::job_frame(id){Ok(frame)=>send_frame(socket,&frame).await,Err(e)=>action_result(socket,Err(e)).await},
        Ok(Route::JobCancel(id))=>action_result(socket,api::cancel_job(id)).await,
        Ok(Route::JobRelease(id))=>action_result(socket,api::release_job(id)).await,
        Ok(Route::AppearanceStatus)=>{
            let a=api::appearance();let (stage,ms)=api::idle_status();
            let mut body=heapless::String::<256>::new();
            let _=write!(body,"{{\"drowsy_seconds\":{},\"sleep_seconds\":{},\"status_bar\":{},\"stage\":\"{:?}\",\"idle_ms\":{},\"physical_sleep\":false}}",a.drowsy_seconds,a.sleep_seconds,a.status_bar,stage,ms);
            reply(socket,"200 OK",json,&body).await;
        },
        Ok(Route::AppearanceSet(a))=>action_result(socket,api::execute(Command::Appearance(a))).await,
        Ok(Route::Wake)=>action_result(socket,api::execute(Command::Wake)).await,
        Ok(Route::ApStart)=>action_result(socket,api::execute(Command::ApStart)).await,
        Ok(Route::ApStop)=>action_result(socket,api::execute(Command::ApStop)).await,
        Ok(Route::WifiStatus)=>{
            let (state,connected,allowed)=api::wifi_status();
            let mut body=heapless::String::<192>::new();
            let _=write!(body,"{{\"state\":\"{:?}\",\"sta_connected\":{},\"ap_available\":{},\"client_count\":null}}",state,connected,allowed);
            reply(socket,"200 OK",json,&body).await;
        },
        Ok(Route::Events(after))=>{
            let mut body=heapless::String::<2048>::new();let _=body.push_str("{\"events\":[");let mut first=true;
            for e in api::events_after(after).into_iter().flatten(){
                if !first{let _=body.push(',');}first=false;
                if write!(body,"{{\"seq\":{},\"at_ms\":{},\"kind\":\"{:?}\",\"outcome\":\"{:?}\",\"job_id\":{}}}",e.seq,e.at_ms,e.kind,e.outcome,e.job_id.unwrap_or(0)).is_err(){reply(socket,"500 Internal Server Error",json,"{}").await;return;}
            }
            let _=body.push_str("]}");reply(socket,"200 OK",json,&body).await;
        },
        Ok(Route::Health)=>{
            let h=api::health();let mut body=heapless::String::<640>::new();
            let _=write!(body,"{{\"uptime_ms\":{},\"speaker_available\":{},\"touch_available\":{},\"camera_available\":{},\"camera_busy\":{},\"head\":\"{:?}\",\"mic\":\"{:?}\",\"ir\":\"{:?}\",\"sd\":\"{:?}\",\"settings_available\":{},\"settings_generation\":{},\"battery_percent\":{},\"charging\":{},\"cpu_percent\":null,\"ram_free\":null,\"psram_free\":null}}",h.uptime_ms,h.speaker,h.touch,h.camera,h.camera_busy,h.head,h.mic,h.ir,h.sd,h.settings,h.generation,h.battery.map_or(-1,i16::from),h.charging);
            reply(socket,"200 OK",json,&body).await;
        },
        Ok(Route::Capabilities)=>reply(socket,"200 OK",json,api::CAPABILITIES).await,
        Ok(Route::AiStatus) => reply(socket,"200 OK",json,
            "{\"provider\":\"offline\",\"generative\":false,\"xiaozhi\":false,\"gemini\":false,\"ollama\":false,\"stt\":false,\"tts\":false}").await,
        Ok(Route::AiText) => {
            let prompt=core::str::from_utf8(request).ok().and_then(|r|r.split_once("\r\n\r\n").map(|(_,body)|body));
            let answer=match prompt.ok_or(Error::InvalidInput).and_then(api::prompt){
                Ok(a)=>a,Err(e)=>{action_result(socket,Err(e)).await;return;}
            };
            // Current offline replies contain only fixed literals and formatted numbers.
            let mut body=heapless::String::<384>::new();
            if write!(body,"{{\"provider\":\"offline\",\"generative\":false,\"handled\":{},\"reply\":\"{}\"}}",answer.handled,answer.reply).is_ok(){
                reply(socket,"200 OK",json,&body).await;
            }else{reply(socket,"500 Internal Server Error",json,"{}").await;}
        }
        Ok(Route::HeadJog(d))=>action_result(socket,api::execute(Command::HeadJog(d))).await,
        Ok(Route::AudioBegin(size))=>action_result(socket,api::execute(Command::AudioBegin(size))).await,
        Ok(Route::AudioChunk(offset))=>{
            let result=request.windows(4).position(|b|b==b"\r\n\r\n").ok_or(Error::InvalidInput).and_then(|p|api::audio_chunk(offset,&request[p+4..]));
            action_result(socket,result).await;
        },
        Ok(Route::AudioPlay)=>action_result(socket,api::execute(Command::AudioPlay)).await,
        Ok(Route::AudioStop)=>{action_result(socket,api::execute(Command::AudioStop)).await;},
        Ok(Route::AudioStatus)=>{
            let (state,received,expected)=runtime::sound::clip_status();
            let mut body=heapless::String::<128>::new();
            let _=write!(body,"{{\"state\":\"{:?}\",\"received\":{},\"expected\":{},\"persistent\":false}}",state,received,expected);
            reply(socket,"200 OK",json,&body).await;
        },
        Ok(Route::SdFiles(offset))=>{
            let (total,partial)=crate::storage::sd::catalog_status();let mut body=heapless::String::<1536>::new();
            let _=write!(body,"{{\"total\":{},\"partial\":{},\"mounted\":{},\"items\":[",total,partial,crate::storage::sd::status()==crate::storage::sd::State::Fat32);
            let end=total.min(offset.saturating_add(4));
            for index in offset..end{
                if let Some(m)=crate::storage::sd::media(index){
                    if index!=offset{let _=body.push(',');}
                    let _=write!(body,"{{\"index\":{},\"seconds\":{},\"path\":",index,m.seconds);
                    if json_string(&mut body,m.path().as_str()).is_err(){reply(socket,"500 Internal Server Error",json,"{}").await;return}
                    let _=body.push('}');
                }
            }
            let _=write!(body,"],\"next\":");
            if end<total{let _=write!(body,"{}",end);}else{let _=body.push_str("null");}
            let _=body.push('}');reply(socket,"200 OK",json,&body).await;
        },
        Ok(Route::SdPreview(index))=>action_result(socket,runtime::sd_alarm::preview(index)).await,
        Ok(Route::SdAlarmSave|Route::SdAlarmDisable)=>{
            use stackchan_super_core::{apps::reminder::sd_alarm::{Config,Setting},storage::StorageError};
            let setting=if route==Ok(Route::SdAlarmDisable){Ok(Setting::Disabled)}else{
                request.windows(4).position(|b|b==b"\r\n\r\n").ok_or(StorageError::Invalid)
                    .and_then(|p|Config::parse(&request[p+4..]).map(Setting::Configured).map_err(|_|StorageError::Invalid))
            };
            match setting.and_then(crate::storage::request::save_sd_alarm){
                Ok(())=>reply(socket,"202 Accepted",json,"{\"accepted\":true,\"persistent\":false,\"reboot_expected\":true}").await,
                Err(StorageError::Exhausted)=>reply(socket,"409 Conflict",json,"{\"error\":\"busy or pending settings\"}").await,
                Err(StorageError::Unavailable)=>reply(socket,"503 Service Unavailable",json,"{\"error\":\"settings partition or verified RTC unavailable\"}").await,
                Err(_)=>reply(socket,"400 Bad Request",json,"{\"error\":\"invalid media or due time (60 seconds minimum)\"}").await,
            }
        },
        Ok(Route::SdAlarmStatus)=>{
            let a=runtime::sd_alarm::status();let mut body=heapless::String::<768>::new();
            let _=write!(body,"{{\"state\":\"{:?}\",\"media_valid\":{},\"daily\":{},\"producer_starvations\":{},\"source\":\"{}\",\"persistent\":{},\"settings_available\":{},\"rtc_persisted\":{},\"preview\":{},\"next_due_ms\":",a.phase,a.media_valid,a.daily,a.underruns,a.source,matches!(a.source,"flash"|"sd_manifest"),crate::storage::request::available(),runtime::wall_clock::rtc_state()==2,a.preview);
            if let Some(due)=a.due{let _=write!(body,"{}",due);}else{let _=body.push_str("null");}
            let _=body.push_str(",\"filename\":");
            if let Some(name)=a.name{if json_string(&mut body,name.as_str()).is_err(){reply(socket,"500 Internal Server Error",json,"{}").await;return}}else{let _=body.push_str("null");}
            let _=body.push_str(",\"path\":");
            if let Some(c)=runtime::sd_alarm::config(){if json_string(&mut body,c.path()).is_err(){reply(socket,"500 Internal Server Error",json,"{}").await;return}}else{let _=body.push_str("null");}
            let _=body.push('}');
            reply(socket,"200 OK",json,&body).await;
        },
        Ok(Route::ReminderList)=>{
            use stackchan_super_core::apps::reminder::Kind;
            let mut body=heapless::String::<1536>::new();
            let _=body.push_str("{\"items\":[");
            let mut first=true;
            for row in api::reminders().into_iter().flatten(){
                if !first{let _=body.push(',');}first=false;
                let kind=if row.kind==Kind::Timer{"timer"}else{"alarm"};
                if write!(body,"{{\"id\":{},\"kind\":\"{}\",\"remaining\":{},\"hour\":{},\"minute\":{},\"daily\":{},\"ringing\":{}}}",row.id,kind,row.remaining,row.hour,row.minute,row.daily,row.ringing).is_err(){reply(socket,"500 Internal Server Error",json,"{}").await;return;}
            }
            let _=body.push_str("],\"capacity\":8,\"persistent\":false}");
            reply(socket,"200 OK",json,&body).await;
        },
        Ok(Route::AlarmCancelAll)=>action_result(socket,api::execute(Command::AlarmCancelAll)).await,
        Ok(Route::StopRinging)=>action_result(socket,api::execute(Command::StopRinging)).await,
        Ok(Route::ReminderCancel(id))=>action_result(socket,api::execute(Command::ReminderCancel(id))).await,
        Ok(Route::ReminderAlarm(h,m,d))=>action_result(socket,api::execute(Command::AlarmAdd(h,m,d))).await,
        Ok(Route::ReminderSounds)=>{
            let s=api::reminder_sounds();let mut body=heapless::String::<128>::new();
            let _=write!(body,"{{\"timer\":{},\"alarm\":{},\"persistent\":false}}",s.timer as u8,s.alarm as u8);
            reply(socket,"200 OK",json,&body).await;
        },
        Ok(Route::ReminderTone(kind,tone))=>{
            action_result(socket,api::execute(Command::ReminderTone(kind,tone))).await;
        },
        Ok(Route::ClockSync(epoch,offset)) => {
            if let Err(e)=api::execute(Command::ClockSync(epoch,offset)){action_result(socket,Err(e)).await;return;}
            reply(socket,"200 OK",json,"{\"synced\":true,\"rtc_persisted\":false}").await;
        }
        Ok(Route::ClockStatus) => {
            let mut body=heapless::String::<128>::new();
            if let Some((epoch,offset))=runtime::wall_clock::now(){
                let _=write!(body,"{{\"epoch\":{},\"offset_minutes\":{},\"rtc_persisted\":{}}}",epoch,offset,runtime::wall_clock::rtc_state()==2);
            }else{let _=body.push_str("{\"epoch\":null,\"rtc_persisted\":false}");}
            reply(socket,"200 OK",json,&body).await;
        }
        Ok(route @ (Route::WifiUpsert | Route::WifiRemove)) => {
            // route() already authenticated the request and validated body length.
            let body=core::str::from_utf8(request).ok().and_then(|r|r.split_once("\r\n\r\n").map(|(_,body)|body));
            let result=body.ok_or(stackchan_super_core::storage::StorageError::Invalid)
                .and_then(|body|api::stage_wifi(body,route==Route::WifiRemove));
            stage_result(socket,result).await;
        }
        Ok(Route::WifiStageStatus) => {
            use crate::storage::request::{self,Status};
            let state=match request::status(){
                Status::Idle=>"idle",Status::Pending=>"pending",Status::Saving=>"saving",
                Status::Saved=>"saved",Status::Failed=>"failed",
            };
            let mut body=heapless::String::<192>::new();
            let _=write!(body,"{{\"state\":\"{}\",\"available\":{},\"flash_commit_enabled\":{},\"generation\":{}}}",state,request::available(),request::available(),request::generation());
            reply(socket,"200 OK",json,&body).await;
        }
        Ok(Route::SettingsSave(wifi))=>{
            match api::save_settings(wifi){
                Ok(())=>reply(socket,"202 Accepted",json,"{\"accepted\":true,\"persistent\":false,\"reboot_expected\":true}").await,
                Err(stackchan_super_core::storage::StorageError::Exhausted)=>reply(socket,"409 Conflict",json,"{\"error\":\"busy or pending Wi-Fi consent required\"}").await,
                Err(_)=>reply(socket,"503 Service Unavailable",json,"{\"error\":\"settings unavailable\"}").await,
            }
        },
        Ok(Route::WifiCancel) => {
            match api::cancel_settings(){
                Ok(())=>reply(socket,"200 OK",json,"{\"cancelled\":true,\"persistent\":false}").await,
                Err(_)=>reply(socket,"409 Conflict",json,"{\"error\":\"busy\"}").await,
            }
        }
        Ok(Route::Status) => {
            let (requested,applied)=face::expression_status();
            let mut body=heapless::String::<640>::new();
            let local=api::status();
            let (head_state,head_direction)=runtime::head::status();
            let (ir_state,ir_count)=runtime::ir::status();
            let (mic_state,mic_levels)=runtime::mic::status();
            let applied=applied.map(web::emotion_name).unwrap_or("unconfirmed");
            let _=write!(body,"{{\"mode\":\"ap\",\"requested\":\"{}\",\"applied\":\"{}\",\"persistent\":false,\"timer\":\"{:?}\",\"remaining_seconds\":{},\"speaker\":{},\"touch\":{},\"volume\":{},\"sound\":\"{:?}\",\"head_state\":\"{:?}\",\"head_direction\":\"{:?}\",\"ir_state\":\"{:?}\",\"ir_count\":{},\"ir_appliance_confirmed\":false,\"mic_state\":\"{:?}\",\"mic_left_peak\":{},\"mic_right_peak\":{},\"sd\":\"{:?}\"}}",web::emotion_name(requested),applied,local.phase,local.remaining,local.speaker,local.touch,local.volume,local.sound,head_state,head_direction,ir_state,ir_count,mic_state,mic_levels.left_peak,mic_levels.right_peak,crate::storage::sd::status());
            reply(socket,"200 OK",json,&body).await;
        }
        Ok(Route::Expression(e)) => {
            action_result(socket,api::execute(Command::Expression(e))).await;
        }
        Ok(Route::StartTimer(seconds))=>action_result(socket,api::execute(Command::TimerStart(seconds))).await,
        Ok(Route::StopTimer)=>{action_result(socket,api::execute(Command::TimerStop)).await;},
        Ok(Route::Volume(v))=>action_result(socket,api::execute(Command::Volume(v))).await,
        Ok(Route::TestSound)=>action_result(socket,api::execute(Command::TestSound)).await,
        Ok(Route::Head(d))=>action_result(socket,api::execute(Command::Head(d))).await,
        Ok(Route::IrLearn)=>action_result(socket,api::execute(Command::IrLearn)).await,
        Ok(Route::IrSend)=>action_result(socket,api::execute(Command::IrSend)).await,
        Ok(Route::IrClear)=>action_result(socket,api::execute(Command::IrClear)).await,
        Ok(Route::MicRecord)=>action_result(socket,api::execute(Command::MicRecord)).await,
        Ok(Route::MicClear)=>action_result(socket,api::execute(Command::MicClear)).await,
        Ok(Route::MicWav)=>wav(socket).await,
        Ok(Route::CameraFrame)=>camera_frame(socket).await,
        Ok(Route::CameraStatus)=>{let mut body=heapless::String::<128>::new();let _=write!(body,"{{\"available\":{},\"busy\":{},\"width\":128,\"height\":96}}",runtime::camera::available(),runtime::camera::busy());reply(socket,"200 OK",json,&body).await;},
        Err(e) => {
            let (status,body)=match e {
                Reject::Unauthorized=>("401 Unauthorized","{\"error\":\"authentication required\"}"),
                Reject::Forbidden=>("403 Forbidden","{\"error\":\"forbidden\"}"),
                Reject::NotFound=>("404 Not Found","{\"error\":\"not found\"}"),
                Reject::TooLarge=>("431 Request Header Fields Too Large","{\"error\":\"too large\"}"),
                Reject::BadRequest=>("400 Bad Request","{\"error\":\"bad request\"}"),
            };
            reply(socket,status,json,body).await;
        }
    }
}

async fn read_and_handle(socket:&mut TcpSocket<'_>, request:&mut [u8;MAX_REQUEST]) {
    let mut used=0;
    loop {
        if used==request.len() {
            reply(socket,"431 Request Header Fields Too Large","application/json","{}").await;
            return;
        }
        match socket.read(&mut request[used..]).await {
            Ok(n) if n>0 => used+=n,
            _ => return,
        }
        if let Some(end) = request[..used].windows(4).position(|b|b==b"\r\n\r\n").map(|n|n+4) {
            let length = (|| {
                let head = core::str::from_utf8(&request[..end-4]).ok()?;
                let mut length = None;
                for line in head.split("\r\n").skip(1) {
                    let (name,value) = line.split_once(':')?;
                    if name.eq_ignore_ascii_case("transfer-encoding") { return None; }
                    if name.eq_ignore_ascii_case("content-length") {
                        let value = value.trim();
                        if length.is_some() || value.is_empty() || !value.bytes().all(|b|b.is_ascii_digit()) { return None; }
                        length = Some(value.parse::<usize>().ok()?);
                    }
                }
                Some(length.unwrap_or(0))
            })();
            let Some(length) = length else {
                reply(socket,"400 Bad Request","application/json","{}").await;
                return;
            };
            if length > web::MAX_AUDIO_CHUNK || end + length > MAX_REQUEST {
                reply(socket,"413 Content Too Large","application/json","{}").await;
                return;
            }
            if used > end + length {
                reply(socket,"400 Bad Request","application/json","{}").await;
                return;
            }
            if used == end + length {
                handle(socket,&request[..used]).await;
                return;
            }
        }
    }
}

pub async fn serve(stack:Stack<'_>) {
    if config::WEB_TOKEN.len()!=32 {
        info!("[web] state=disabled reason=no_token");
        return;
    }
    let mut rx=[0u8;1024];
    let mut tx=[0u8;1024];
    let mut request=[0u8;MAX_REQUEST];
    info!("[web] state=listening port=80 mode=ap");
    loop {
        let mut socket=TcpSocket::new(stack,&mut rx,&mut tx);
        socket.set_timeout(Some(Duration::from_secs(5)));
        if socket.accept(80).await.is_ok() {
            let _=with_timeout(Duration::from_secs(5),read_and_handle(&mut socket,&mut request)).await;
            // Avoid retaining request bodies (including Wi-Fi passwords) between clients.
            request.fill(0);
            socket.close();
            let _=with_timeout(Duration::from_millis(200),socket.flush()).await;
        }
        Timer::after(Duration::from_millis(100)).await;
    }
}
