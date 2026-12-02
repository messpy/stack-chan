//! Bounded, allocation-free HTTP request policy for the local AP UI.
use crate::{face::Emotion,motion::{self,Direction}};

pub const MAX_REQUEST: usize = 2048;
pub const MAX_AUDIO_CHUNK:usize=1024;
pub const HOST: &str = "192.168.4.1";
pub const ORIGIN: &str = "http://192.168.4.1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route { Index, Css, Js, Capabilities, Status, AppearanceStatus, AppearanceSet(crate::power::idle::Appearance), Wake, WifiStatus, ApStart, ApStop, Health, Events(u32), JobCamera, JobPrompt, JobStatus(u32), JobAnswer(u32), JobFrame(u32), JobCancel(u32), JobRelease(u32), Expression(Emotion), StartTimer(u32), StopTimer, Volume(u8), TestSound, Head(Direction), IrLearn, IrSend, IrClear, MicRecord, MicClear, MicWav, ClockSync(u64,i16), ClockStatus, WifiUpsert, WifiRemove, WifiStageStatus, WifiCancel, SettingsSave(bool), CameraFrame, CameraStatus, AiStatus, AiText, ReminderList, SdAlarmStatus, SdFiles(usize), SdPreview(usize), SdAlarmSave, SdAlarmDisable, AlarmCancelAll, StopRinging, ReminderCancel(u32), ReminderAlarm(u8,u8,bool), ReminderSounds, ReminderTone(Option<crate::apps::reminder::Kind>,crate::apps::reminder::Tone), AudioBegin(usize), AudioChunk(usize), AudioPlay, AudioStop, AudioStatus, HeadJog(crate::motion::Direction) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject { BadRequest, Forbidden, NotFound, Unauthorized, TooLarge }

pub fn emotion_name(e: Emotion) -> &'static str {
    match e {
        Emotion::Neutral => "neutral", Emotion::Happy => "happy",
        Emotion::Angry => "angry", Emotion::Sad => "sad",
        Emotion::Sleepy => "sleepy", Emotion::Doubtful => "doubtful",
        Emotion::Cold => "cold", Emotion::Hot => "hot",
    }
}

pub fn expression(name: &str) -> Option<Emotion> {
    // Only expressions with an actual distinct eyelid implementation.
    match name {
        "neutral" => Some(Emotion::Neutral), "happy" => Some(Emotion::Happy),
        "angry" => Some(Emotion::Angry), "sad" => Some(Emotion::Sad),
        "sleepy" => Some(Emotion::Sleepy), _ => None,
    }
}

fn token_matches(expected: &str, received: &str) -> bool {
    if expected.len() != 32 || received.len() != 32 { return false; }
    let mut different = 0u8;
    for (a,b) in expected.bytes().zip(received.bytes()) { different |= a ^ b; }
    different == 0
}

pub fn route(request: &[u8], token: &str) -> Result<Route, Reject> {
    if request.len() > MAX_REQUEST { return Err(Reject::TooLarge); }
    let split=request.windows(4).position(|b|b==b"\r\n\r\n").ok_or(Reject::BadRequest)?;
    let head=core::str::from_utf8(&request[..split]).map_err(|_|Reject::BadRequest)?;
    let body=&request[split+4..];
    let mut lines = head.split("\r\n");
    let mut first = lines.next().ok_or(Reject::BadRequest)?.split(' ');
    let method = first.next().ok_or(Reject::BadRequest)?;
    let path = first.next().ok_or(Reject::BadRequest)?;
    if first.next() != Some("HTTP/1.1") || first.next().is_some() {
        return Err(Reject::BadRequest);
    }
    let mut host = None;
    let mut origin = None;
    let mut auth = None;
    let mut length = None;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(Reject::BadRequest)?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || value.bytes().any(|b| b < 32 && b != 9 || b == 127) {
            return Err(Reject::BadRequest);
        }
        let value = value.trim();
        if name.eq_ignore_ascii_case("host") {
            if host.replace(value).is_some() { return Err(Reject::BadRequest); }
        } else if name.eq_ignore_ascii_case("origin") {
            if origin.replace(value).is_some() { return Err(Reject::BadRequest); }
        } else if name.eq_ignore_ascii_case("x-stackchan-token") {
            if auth.replace(value).is_some() { return Err(Reject::BadRequest); }
        } else if name.eq_ignore_ascii_case("content-length") {
            if length.is_some() || value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) { return Err(Reject::BadRequest); }
            length = Some(value.parse::<usize>().map_err(|_| Reject::BadRequest)?);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(Reject::BadRequest);
        } else if name.eq_ignore_ascii_case("sec-fetch-site") && value == "cross-site" {
            return Err(Reject::Forbidden);
        }
    }
    if !matches!(host, Some(HOST | "192.168.4.1:80")) ||
       origin.is_some_and(|o| o != ORIGIN) { return Err(Reject::Forbidden); }

    let bounded_body = method == "POST" && matches!(path, "/api/wifi/upsert" | "/api/wifi/remove" | "/api/ai/text" | "/api/v1/jobs/prompt");
    let audio_body=method=="POST"&&path.starts_with("/api/audio/chunk/");
    if method=="POST"&&path=="/api/sd-alarm/save"{
        core::str::from_utf8(body).map_err(|_|Reject::BadRequest)?;
        if origin!=Some(ORIGIN)||length!=Some(body.len())||body.is_empty()||body.len()>300{return Err(Reject::BadRequest);}
    }else if audio_body{
        if origin!=Some(ORIGIN)||length!=Some(body.len())||body.is_empty()||body.len()>MAX_AUDIO_CHUNK{return Err(Reject::BadRequest);}
    }else if bounded_body {
        core::str::from_utf8(body).map_err(|_|Reject::BadRequest)?;
        if origin != Some(ORIGIN) || length != Some(body.len()) || body.is_empty() || body.len() > 192 {
            return Err(Reject::BadRequest);
        }
    } else if !body.is_empty() || length.unwrap_or(0) != 0 {
        return Err(Reject::BadRequest);
    }
    if method == "POST" && matches!(path,"/api/wifi/cancel"|"/api/settings/save"|"/api/settings/save/wifi") && origin != Some(ORIGIN) { return Err(Reject::Forbidden); }
    if method=="POST"&&path.starts_with("/api/v1/")&&origin!=Some(ORIGIN){return Err(Reject::Forbidden);}
    let selected = match (method,path) {
        ("POST","/api/v1/jobs/camera")=>Route::JobCamera,
        ("POST","/api/v1/jobs/prompt")=>Route::JobPrompt,
        (method,p) if p.starts_with("/api/v1/jobs/")=>{
            let mut parts=p.strip_prefix("/api/v1/jobs/").ok_or(Reject::BadRequest)?.split('/');
            let id=parts.next().ok_or(Reject::BadRequest)?.parse::<u32>().map_err(|_|Reject::BadRequest)?;
            if id==0{return Err(Reject::BadRequest);}
            let route=match (method,parts.next()){
                ("GET",None)=>Route::JobStatus(id),
                ("GET",Some("answer"))=>Route::JobAnswer(id),
                ("POST",Some("frame"))=>Route::JobFrame(id),
                ("POST",Some("cancel"))=>Route::JobCancel(id),
                ("POST",Some("release"))=>Route::JobRelease(id),
                _=>return Err(Reject::NotFound),
            };
            if parts.next().is_some(){return Err(Reject::BadRequest);}
            route
        },
        ("GET","/api/v1/capabilities")=>Route::Capabilities,
        ("GET","/api/v1/system/status")=>Route::Status,
        ("GET","/api/v1/system/health")=>Route::Health,
        ("GET","/api/v1/events")=>Route::Events(0),
        ("GET",p) if p.starts_with("/api/v1/events/")=>Route::Events(p.strip_prefix("/api/v1/events/").ok_or(Reject::BadRequest)?.parse().map_err(|_|Reject::BadRequest)?),
        ("GET","/api/v1/wifi/status"|"/api/v1/wifi/ap/status")=>Route::WifiStatus,
        ("POST","/api/v1/wifi/ap/start")=>Route::ApStart,
        ("POST","/api/v1/wifi/ap/stop")=>Route::ApStop,
        ("GET","/api/v1/display/status"|"/api/v1/power/status")=>Route::AppearanceStatus,
        ("POST","/api/v1/system/wake")=>Route::Wake,
        ("POST",p) if p.starts_with("/api/v1/display/config/")=>{
            let mut it=p.strip_prefix("/api/v1/display/config/").ok_or(Reject::BadRequest)?.split('/');
            let drowsy_seconds=it.next().ok_or(Reject::BadRequest)?.parse().map_err(|_|Reject::BadRequest)?;
            let sleep_seconds=it.next().ok_or(Reject::BadRequest)?.parse().map_err(|_|Reject::BadRequest)?;
            let status_bar=match it.next(){Some("show")=>true,Some("hide")=>false,_=>return Err(Reject::BadRequest)};
            let a=crate::power::idle::Appearance{drowsy_seconds,sleep_seconds,status_bar};
            if it.next().is_some()||!a.valid(){return Err(Reject::BadRequest);}
            Route::AppearanceSet(a)
        },
        ("POST","/api/wifi/upsert") => Route::WifiUpsert,
        ("POST","/api/wifi/remove") => Route::WifiRemove,
        ("GET","/api/wifi/stage") => Route::WifiStageStatus,
        ("POST","/api/wifi/cancel") => Route::WifiCancel,
        ("POST","/api/settings/save")=>Route::SettingsSave(false),
        ("POST","/api/settings/save/wifi")=>Route::SettingsSave(true),
        ("GET","/") => Route::Index,
        ("GET","/style.css") => Route::Css,
        ("GET","/app.js") => Route::Js,
        ("GET","/api/audio/status")=>Route::AudioStatus,
        ("POST",p) if p.starts_with("/api/head/jog/")=>{
            if origin!=Some(ORIGIN){return Err(Reject::Forbidden);}
            let d=crate::motion::direction(p.strip_prefix("/api/head/jog/").ok_or(Reject::BadRequest)?).ok_or(Reject::BadRequest)?;
            if d==crate::motion::Direction::Center{return Err(Reject::BadRequest);}
            Route::HeadJog(d)
        },
        ("POST",p) if p.starts_with("/api/audio/")=>{
            if origin!=Some(ORIGIN){return Err(Reject::Forbidden);}
            let rest=p.strip_prefix("/api/audio/").ok_or(Reject::BadRequest)?;
            if let Some(n)=rest.strip_prefix("begin/"){
                let n=n.parse::<usize>().map_err(|_|Reject::BadRequest)?;
                if !(46..=crate::audio::wav::MAX_BYTES).contains(&n){return Err(Reject::BadRequest);}
                Route::AudioBegin(n)
            }else if let Some(n)=rest.strip_prefix("chunk/"){
                let offset=n.parse::<usize>().map_err(|_|Reject::BadRequest)?;
                if offset>=crate::audio::wav::MAX_BYTES{return Err(Reject::BadRequest);}
                Route::AudioChunk(offset)
            }else{match rest{"play"=>Route::AudioPlay,"stop"=>Route::AudioStop,_=>return Err(Reject::NotFound)}}
        },
        ("GET","/api/reminders")=>Route::ReminderList,
        ("GET","/api/sd-alarm")=>Route::SdAlarmStatus,
        ("GET","/api/sd/files")=>Route::SdFiles(0),
        ("GET",p) if p.starts_with("/api/sd/files/")=>{
            let offset=p[14..].parse::<usize>().map_err(|_|Reject::BadRequest)?;
            if offset>48{return Err(Reject::BadRequest)}Route::SdFiles(offset)
        },
        ("POST",p) if p.starts_with("/api/sd/preview/")=>{
            if origin!=Some(ORIGIN){return Err(Reject::Forbidden)}
            let index=p[16..].parse::<usize>().map_err(|_|Reject::BadRequest)?;
            if index>=48{return Err(Reject::BadRequest)}Route::SdPreview(index)
        },
        ("POST","/api/sd-alarm/save")=>Route::SdAlarmSave,
        ("POST","/api/sd-alarm/disable") if origin==Some(ORIGIN)=>Route::SdAlarmDisable,
        ("POST","/api/sd-alarm/disable")=>return Err(Reject::Forbidden),
        ("GET","/api/reminders/sounds")=>Route::ReminderSounds,
        ("POST",p) if p.starts_with("/api/reminders/")=>{
            use crate::apps::reminder::{Kind,Tone};
            if origin!=Some(ORIGIN){return Err(Reject::Forbidden);}
            let parts=p.strip_prefix("/api/reminders/").ok_or(Reject::BadRequest)?;
            let mut it=parts.split('/');
            let route=match it.next(){
                Some("alarm-cancel-all")=>Route::AlarmCancelAll,
                Some("stop-ringing")=>Route::StopRinging,
                Some("cancel")=>Route::ReminderCancel(it.next().ok_or(Reject::BadRequest)?.parse().map_err(|_|Reject::BadRequest)?),
                Some("alarm")=>{
                    let hour=it.next().ok_or(Reject::BadRequest)?.parse::<u8>().map_err(|_|Reject::BadRequest)?;
                    let minute=it.next().ok_or(Reject::BadRequest)?.parse::<u8>().map_err(|_|Reject::BadRequest)?;
                    let daily=match it.next(){Some("daily")=>true,Some("once")=>false,_=>return Err(Reject::BadRequest)};
                    if hour>23||minute>59{return Err(Reject::BadRequest);}
                    Route::ReminderAlarm(hour,minute,daily)
                },
                Some("sound")=>{
                    let kind=match it.next(){Some("timer")=>Some(Kind::Timer),Some("alarm")=>Some(Kind::Alarm),Some("both")=>None,_=>return Err(Reject::BadRequest)};
                    let tone=Tone::from_u8(it.next().ok_or(Reject::BadRequest)?.parse().map_err(|_|Reject::BadRequest)?).ok_or(Reject::BadRequest)?;
                    Route::ReminderTone(kind,tone)
                },
                _=>return Err(Reject::NotFound),
            };
            if it.next().is_some(){return Err(Reject::BadRequest);}
            route
        },
        ("GET","/api/capabilities")=>Route::Capabilities,
        ("GET","/api/status") => Route::Status,
        ("GET","/api/ai/status") => Route::AiStatus,
        ("POST","/api/ai/text") => Route::AiText,
        ("GET","/api/camera/status") => Route::CameraStatus,
        ("POST","/api/camera/frame") if origin==Some(ORIGIN) => Route::CameraFrame,
        ("POST","/api/camera/frame") => return Err(Reject::Forbidden),
        ("GET","/api/clock") => Route::ClockStatus,
        ("POST",p) if p.starts_with("/api/clock/sync/") => {
            let (epoch,offset)=p[16..].split_once('/').ok_or(Reject::BadRequest)?;
            let epoch=epoch.parse::<u64>().map_err(|_|Reject::BadRequest)?;
            let offset=offset.parse::<i16>().map_err(|_|Reject::BadRequest)?;
            if !crate::system::rtc::valid_epoch(epoch) || !(-720..=840).contains(&offset) {return Err(Reject::BadRequest);}
            Route::ClockSync(epoch,offset)
        }
        ("POST",p) if p.starts_with("/api/expression/") =>
            Route::Expression(expression(&p[16..]).ok_or(Reject::NotFound)?),
        ("POST","/api/timer/stop") => Route::StopTimer,
        ("POST","/api/sound/test") => Route::TestSound,
        ("POST","/api/ir/learn") => Route::IrLearn,
        ("POST","/api/ir/send") => Route::IrSend,
        ("POST","/api/ir/clear") => Route::IrClear,
        ("POST","/api/mic/record") => Route::MicRecord,
        ("POST","/api/mic/clear") => Route::MicClear,
        ("GET","/api/mic/wav") => Route::MicWav,
        ("POST",p) if p.starts_with("/api/head/") => Route::Head(motion::direction(&p[10..]).ok_or(Reject::NotFound)?),
        ("POST",p) if p.starts_with("/api/timer/start/") => {
            let value=p[17..].parse::<u32>().map_err(|_|Reject::BadRequest)?;
            if !(10..=7200).contains(&value){return Err(Reject::BadRequest);}
            Route::StartTimer(value)
        }
        ("POST",p) if p.starts_with("/api/volume/") => {
            let value=p[12..].parse::<u8>().map_err(|_|Reject::BadRequest)?;
            if value>100{return Err(Reject::BadRequest);}
            Route::Volume(value)
        }
        _ => return Err(Reject::NotFound),
    };
    if !matches!(selected,Route::Index | Route::Css | Route::Js) &&
       !auth.is_some_and(|v| token_matches(token,v)) { return Err(Reject::Unauthorized); }
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str = "0123456789abcdef0123456789abcdef";

    #[test] fn sd_routes_auth_and_origin(){
        let req=b"GET /api/sd/files/4 HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n";
        assert_eq!(route(req,KEY),Ok(Route::SdFiles(4)));
        assert_eq!(route(req,"ffffffffffffffffffffffffffffffff"),Err(Reject::Unauthorized));
        let req=b"POST /api/sd/preview/3 HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n";
        assert_eq!(route(req,KEY),Ok(Route::SdPreview(3)));
        assert_eq!(route(b"POST /api/sd-alarm/disable HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Err(Reject::Forbidden));
        let req=b"POST /api/sd-alarm/save HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\nContent-Length: 21\r\n\r\ndaily 07:10\n/song.wav\n";
        assert_eq!(route(req,KEY),Ok(Route::SdAlarmSave));
    }
    #[test] fn ai_text_auth_origin_and_bound() {
        let req=b"POST /api/ai/text HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\nContent-Length: 5\r\n\r\nhello";
        assert_eq!(route(req,KEY),Ok(Route::AiText));
        assert_eq!(route(req,"ffffffffffffffffffffffffffffffff"),Err(Reject::Unauthorized));
        assert_eq!(route(&req[..req.len()-1],KEY),Err(Reject::BadRequest));
        assert_eq!(route(b"GET /api/ai/status HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"POST /api/ai/text HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\nContent-Length: 5\r\n\r\nhello",KEY),Err(Reject::BadRequest));
    }
    #[test] fn wifi_body_auth() {
        let req = b"POST /api/wifi/upsert HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\nContent-Length: 3\r\n\r\nabc";
        assert_eq!(route(req, KEY), Ok(Route::WifiUpsert));
        assert_eq!(route(&req[..req.len()-1], KEY), Err(Reject::BadRequest));
    }
    #[test] fn wifi_stage_status_and_cancel_auth(){
        assert_eq!(route(b"GET /api/wifi/stage HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"GET /api/wifi/stage HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Ok(Route::WifiStageStatus));
        assert_eq!(route(b"POST /api/wifi/cancel HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Err(Reject::Forbidden));
        assert_eq!(route(b"POST /api/wifi/cancel HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"POST /api/wifi/cancel HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Ok(Route::WifiCancel));
    }
    #[test] fn camera_auth(){
        assert_eq!(route(b"GET /api/camera/status HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"POST /api/camera/frame HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"POST /api/camera/frame HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Err(Reject::Forbidden));
        assert_eq!(route(b"POST /api/camera/frame HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Ok(Route::CameraFrame));
    }
    #[test] fn mic_auth(){
        assert_eq!(route(b"POST /api/mic/record HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"GET /api/mic/wav HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"GET /api/mic/wav HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Ok(Route::MicWav));
    }
    #[test] fn ir_auth(){
        assert_eq!(route(b"POST /api/ir/send HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"POST /api/ir/learn HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Ok(Route::IrLearn));
    }
    #[test] fn head_auth(){
        assert_eq!(route(b"POST /api/head/center HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"POST /api/head/left HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Ok(Route::Head(Direction::Left)));
        assert_eq!(route(b"POST /api/head/999 HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::NotFound));
    }
    #[test] fn local_controls() {
        assert_eq!(route(b"POST /api/timer/start/180 HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Ok(Route::StartTimer(180)));
        assert_eq!(route(b"POST /api/timer/stop HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"POST /api/volume/101 HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::BadRequest));
        assert_eq!(route(b"POST /api/volume/30 HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Ok(Route::Volume(30)));
    }
    #[test] fn public_assets() {
        assert_eq!(route(b"GET / HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Ok(Route::Index));
    }
    #[test] fn authenticated_expression() {
        assert_eq!(route(b"POST /api/expression/happy HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\nContent-Length: 0\r\n\r\n",KEY),Ok(Route::Expression(Emotion::Happy)));
        assert_eq!(route(b"GET /api/status HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::Unauthorized));
        assert_eq!(route(b"GET /api/status HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdee\r\n\r\n",KEY),Err(Reject::Unauthorized));
    }
    #[test] fn rejects_rebinding_and_csrf() {
        assert_eq!(route(b"GET / HTTP/1.1\r\nHost: evil.test\r\n\r\n",KEY),Err(Reject::Forbidden));
        assert_eq!(route(b"POST /api/expression/happy HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://evil.test\r\n\r\n",KEY),Err(Reject::Forbidden));
    }
    #[test] fn rejects_malformed_or_unimplemented() {
        assert_eq!(route(b"GET / HTTP/1.1\r\nHost: 192.168.4.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::BadRequest));
        assert_eq!(route(b"GET / HTTP/1.1\r\nHost: 192.168.4.1\r\nTransfer-Encoding: chunked\r\n\r\n",KEY),Err(Reject::BadRequest));
        assert_eq!(route(b"POST /api/expression/hot HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",KEY),Err(Reject::NotFound));
        assert_eq!(route(&[0;MAX_REQUEST+1],KEY),Err(Reject::TooLarge));
    }
}

#[cfg(test)]
mod shared_io_tests{
    use super::*;
    const TOKEN:&str="0123456789abcdef0123456789abcdef";
    #[test]fn binary_audio_chunk_is_bounded_and_authenticated(){
        let r=b"POST /api/audio/chunk/0 HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\nContent-Length: 2\r\n\r\n\xff\xfe";
        assert_eq!(route(r,TOKEN),Ok(Route::AudioChunk(0)));
        assert_eq!(route(r,"ffffffffffffffffffffffffffffffff"),Err(Reject::Unauthorized));
        assert_eq!(route(&r[..r.len()-1],TOKEN),Err(Reject::BadRequest));
    }
    #[test]fn reminder_and_jog_routes(){
        use crate::apps::reminder::{Kind,Tone};
        assert_eq!(route(b"POST /api/reminders/sound/timer/2 HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",TOKEN),Ok(Route::ReminderTone(Some(Kind::Timer),Tone::High)));
        assert_eq!(route(b"POST /api/reminders/alarm/24/0/daily HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",TOKEN),Err(Reject::BadRequest));
        assert_eq!(route(b"POST /api/head/jog/center HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",TOKEN),Err(Reject::BadRequest));
    }
}

#[cfg(test)]
mod native_api_tests{
    use super::*;
    const TOKEN:&str="0123456789abcdef0123456789abcdef";
    #[test]fn external_clients_use_same_authenticated_routes(){
        assert_eq!(route(b"GET /api/capabilities HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n",TOKEN),Err(Reject::Unauthorized));
        assert_eq!(route(b"GET /api/capabilities HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",TOKEN),Ok(Route::Capabilities));
        assert_eq!(route(b"POST /api/reminders/stop-ringing HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",TOKEN),Ok(Route::StopRinging));
        assert_eq!(route(b"POST /api/settings/save HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",TOKEN),Ok(Route::SettingsSave(false)));
    }
}

#[cfg(test)]mod appearance_api_tests{
use super::*;
const KEY:&str="0123456789abcdef0123456789abcdef";
#[test]fn configuration_and_auth(){
let req=b"POST /api/v1/display/config/60/300/hide HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n";
assert_eq!(route(req,KEY),Ok(Route::AppearanceSet(crate::power::idle::Appearance{drowsy_seconds:60,sleep_seconds:300,status_bar:false})));
assert_eq!(route(req,"ffffffffffffffffffffffffffffffff"),Err(Reject::Unauthorized));
assert_eq!(route(b"POST /api/v1/display/config/300/60/show HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Err(Reject::BadRequest));
assert_eq!(route(b"POST /api/v1/wifi/ap/stop HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",KEY),Err(Reject::Forbidden));
}}

#[cfg(test)]mod job_routes{
use super::*;
#[test]fn bounded_job_route(){
let key="0123456789abcdef0123456789abcdef";
assert_eq!(route(b"POST /api/v1/jobs/prompt HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\nContent-Length: 5\r\n\r\nhello",key),Ok(Route::JobPrompt));
assert_eq!(route(b"GET /api/v1/jobs/1 HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",key),Ok(Route::JobStatus(1)));
assert_eq!(route(b"GET /api/v1/jobs/1/frame HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Stackchan-Token: 0123456789abcdef0123456789abcdef\r\n\r\n",key),Err(Reject::NotFound));
}}
