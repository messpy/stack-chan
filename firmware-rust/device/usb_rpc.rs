//! Bounded newline JSON RPC, independent of radio state. Shared printer
//! serializes responses with logs; the HAL owns RX only.
use core::fmt::Write;
use embassy_time::Timer;
use esp_hal::{peripherals::USB_DEVICE, usb_serial_jtag::UsbSerialJtag};
use heapless::String;
use serde::Deserialize;
use stackchan_super_core::{apps::reminder::Kind, network::web::{self, Route}};
use crate::{api::{self,Command},board::DisplayTy,runtime,network::config};
use stackchan_super_core::storage::{fat32::{Directory, DirectoryStep, Entry, Volume}, sdcard::Error as SdError};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request<'a> {
    pub(crate) id: u32,
    token: &'a str,
    pub(crate) method: &'a str,
    pub(crate) path: &'a str,
    #[serde(default)]
    pub(crate) file: Option<&'a str>,
    #[serde(default)]
    pub(crate) cursor: Option<u32>,
    #[serde(default)]
    pub(crate) name: Option<&'a str>,
    #[serde(default)]
    pub(crate) size: Option<u32>,
    #[serde(default)]
    pub(crate) offset: Option<u32>,
    #[serde(default)]
    pub(crate) data: Option<&'a str>,
    #[serde(default)]
    pub(crate) crc32: Option<u32>,
}

pub(crate) fn parse(line: &[u8]) -> Option<Request<'_>> {
    let (request, used) = serde_json_core::from_slice::<Request<'_>>(line).ok()?;
    line[used..].iter().all(|byte| byte.is_ascii_whitespace()).then_some(request)
}

pub(crate) fn authenticated(req: &Request<'_>) -> bool {
    web::token_matches(config::USB_TOKEN, req.token)
}

pub(crate) fn reply(id: u32, body: &str) {
    esp_println::println!("\n@SC {{\"id\":{},\"ok\":true,\"result\":{}}}", id, body);
}

pub(crate) fn reply_error(id: Option<u32>, error: &str) {
    if let Some(id) = id {
        esp_println::println!("\n@SC {{\"id\":{},\"ok\":false,\"error\":\"{}\"}}", id, error);
    } else {
        esp_println::println!("\n@SC {{\"id\":null,\"ok\":false,\"error\":\"{}\"}}", error);
    }
}

fn action(cmd: Command) -> Result<String<1536>, &'static str> {
    api::execute(cmd).map_err(|_| "command_rejected")?;
    let mut out=String::new();
    out.push_str("{\"accepted\":true}").map_err(|_|"overflow")?;
    Ok(out)
}

fn sound_list() -> Result<String<1536>, &'static str> {
    let mut out = String::new();
    let alarm = runtime::default_file(Kind::Alarm);
    let timer = runtime::default_file(Kind::Timer);
    // SoundPath rejects JSON delimiters and control characters.
    write!(out, "{{\"alarm\":\"{}\",\"timer\":\"{}\",\"overrides\":[",
        alarm.as_ref().map_or("builtin", crate::sound_path::SoundPath::as_str),
        timer.as_ref().map_or("builtin", crate::sound_path::SoundPath::as_str))
        .map_err(|_| "overflow")?;
    let mut separator = "";
    for row in runtime::reminder_rows().into_iter().flatten().filter(|row| row.kind == Kind::Alarm) {
        if let Some(path) = runtime::alarm_file(row.id) {
            write!(out, "{}{{\"id\":{},\"file\":\"{}\"}}", separator, row.id, path.as_str())
                .map_err(|_| "overflow")?;
            separator = ",";
        }
    }
    out.push_str("]}").map_err(|_| "overflow")?;
    Ok(out)
}

#[derive(Default)]
struct Listing {
    directory: Option<Directory>,
    cursor: u32,
}

impl Listing {
    async fn page(&mut self, req: &Request<'_>, display: &DisplayTy) -> Result<String<1536>, &'static str> {
        if let Some(cursor) = req.cursor {
            if req.file.is_some() || cursor != self.cursor || self.directory.is_none() {
                return Err("invalid_cursor");
            }
        } else {
            self.directory = None;
            let directory = req.file.unwrap_or("/sd");
            let relative = match directory {
                "/sd" | "/sd/" => "",
                directory => directory.strip_prefix("/sd/").filter(|path| !path.starts_with('/') && !path.is_empty())
                    .ok_or("invalid_directory")?,
            };
            if directory.len() > 360 { return Err("invalid_directory"); }
            self.directory = Some(display.with_sd(|io| Volume::mount(io)?.directory(io, relative))
                .await.map_err(listing_error)?);
        }

        let mut directory = self.directory.take().ok_or("invalid_cursor")?;
        let mut out = String::new();
        out.push_str("{\"items\":[").map_err(|_| "overflow")?;
        let mut separator = "";
        let mut finished = false;
        let mut name_buf = [0; Entry::NAME_BYTES];
        for slot in 0..128 {
            // Reserve space for a maximum-length name and the response trailer.
            if out.capacity() - out.len() < Entry::NAME_BYTES + 100 { break; }
            if slot % 16 == 0 { Timer::after_millis(1).await; }
            match display.with_sd(|io| directory.step(io)).await.map_err(listing_error)? {
                DirectoryStep::End => { finished = true; break; }
                DirectoryStep::Pending => {}
                DirectoryStep::Entry(entry) => {
                    let Some(name) = entry.name(&mut name_buf) else { continue; };
                    let audio = name.rsplit_once('.').is_some_and(|(_, ext)|
                        ext.eq_ignore_ascii_case("wav") || ext.eq_ignore_ascii_case("mp3"));
                    if !entry.is_dir && !audio { continue; }
                    // Entry::name rejects JSON delimiters and control characters.
                    let kind = if entry.is_dir { "directory" } else { "file" };
                    write!(out, "{}{{\"name\":\"{}\",\"kind\":\"{}\",\"bytes\":{}}}",
                        separator, name, kind, entry.file.size).map_err(|_| "overflow")?;
                    separator = ",";
                }
            }
        }
        if finished {
            out.push_str("],\"next\":null}").map_err(|_| "overflow")?;
        } else {
            self.cursor = self.cursor.wrapping_add(1);
            self.directory = Some(directory);
            write!(out, "],\"next\":{}}}", self.cursor).map_err(|_| "overflow")?;
        }
        Ok(out)
    }
}

fn listing_error(error: SdError) -> &'static str {
    match error {
        SdError::Address => "invalid_directory_or_fat",
        SdError::Unsupported => "unsupported_sd_filesystem",
        SdError::Timeout => "sd_read_timeout",
        _ => "sd_unavailable_or_read_failed",
    }
}

async fn dispatch(req: &Request<'_>, display: &DisplayTy, listing: &mut Listing) -> Result<String<1536>, &'static str> {
    // Reuse HTTP route validation and authentication, but only expose the
    // explicitly allowed clock/reminder subset over USB.
    if !matches!(req.method,"GET"|"POST") || req.path.len()>128 ||
        !req.path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_-".contains(&b)) ||
        req.token.len()!=32 || !req.token.bytes().all(|b|b.is_ascii_hexdigit()) {
        return Err("invalid_request");
    }
    if !authenticated(req) {
        return Err("request_rejected");
    }
    if req.size.is_some() || req.offset.is_some() || req.data.is_some() || req.crc32.is_some() {
        return Err("upload_not_active");
    }
    if (req.method, req.path) == ("POST", "/api/sd/audio/rename") {
        if req.cursor.is_some() { return Err("invalid_cursor"); }
        let source = req.file.and_then(|path| path.strip_prefix("/sd/"))
            .filter(|path| !path.is_empty() && !path.starts_with('/')).ok_or("invalid_file")?;
        let new_name = req.name.ok_or("invalid_file_or_name")?;
        if source.len() > 360 { return Err("invalid_file"); }
        listing.directory = None;
        display.rename_sd_audio(source, new_name).await?;
        let mut out = String::new();
        out.push_str("{\"renamed\":true}").map_err(|_| "overflow")?;
        return Ok(out);
    }
    if req.name.is_some() { return Err("invalid_file_or_name"); }
    if (req.method, req.path) == ("GET", "/api/sd/audio") {
        return listing.page(req, display).await;
    }
    if req.cursor.is_some() { return Err("invalid_cursor"); }
    match (req.method, req.path) {
        ("GET", "/api/sound") if req.file.is_none() => return sound_list(),
        ("GET", "/api/settings/status") if req.file.is_none() => {
            let mut out = String::new();
            write!(out, "{{\"available\":{},\"status\":\"{:?}\",\"generation\":{}}}",
                crate::storage::request::available(), crate::storage::request::status(),
                crate::storage::request::generation()).map_err(|_| "overflow")?;
            return Ok(out);
        }
        ("POST", "/api/sound/alarm" | "/api/sound/timer") => {
            let kind = if req.path.ends_with("/alarm") { Kind::Alarm } else { Kind::Timer };
            let file = match req.file {
                Some("builtin") => None,
                Some(file) => Some(crate::sound_path::SoundPath::parse(file).ok_or("invalid_file")?),
                None => return Err("invalid_file"),
            };
            runtime::set_default_file(kind, file).map_err(|_| "command_rejected")?;
            return sound_list();
        }
        _ => {}
    }
    let mut wire=String::<384>::new();
    write!(wire,"{} {} HTTP/1.1\r\nHost: 192.168.4.1\r\nOrigin: http://192.168.4.1\r\nX-Stackchan-Token: {}\r\n\r\n",req.method,req.path,req.token).map_err(|_|"overflow")?;
    let route=web::route(wire.as_bytes(),config::USB_TOKEN).map_err(|_|"request_rejected")?;
    if req.file.is_some() && !matches!(route, Route::ReminderAlarm(..)) {
        return Err("invalid_file");
    }
    let mut out=String::new();
    match route {
        Route::ClockStatus=>{
            if let Some((epoch,offset))=runtime::wall_clock::now(){
                write!(out,"{{\"epoch\":{},\"offset_minutes\":{},\"rtc_persisted\":{}}}",epoch,offset,runtime::wall_clock::rtc_state()==2).map_err(|_|"overflow")?;
            }else{out.push_str("{\"epoch\":null,\"rtc_persisted\":false}").map_err(|_|"overflow")?;}
        },
        Route::ReminderList=>{
            out.push_str("{\"items\":[").map_err(|_|"overflow")?;
            let mut first=true;
            for row in api::reminders().into_iter().flatten(){
                if !first{out.push(',').map_err(|_|"overflow")?;}first=false;
                let kind=if row.kind==Kind::Timer{"timer"}else{"alarm"};
                write!(out,"{{\"id\":{},\"kind\":\"{}\",\"remaining\":{},\"hour\":{},\"minute\":{},\"daily\":{},\"ringing\":{}}}",row.id,kind,row.remaining,row.hour,row.minute,row.daily,row.ringing).map_err(|_|"overflow")?;
            }
            out.push_str("],\"capacity\":8,\"persistent\":false}").map_err(|_|"overflow")?;
        },
        Route::ClockSync(e,o)=>return action(Command::ClockSync(e,o)),
        Route::ReminderAlarm(h,m,d) => {
            if let Some(file) = req.file {
                let path = crate::sound_path::SoundPath::parse(file).ok_or("invalid_file")?;
                let id = runtime::start_alarm_with_file(h, m, d, Some(path))
                    .map_err(|_| "command_rejected")?;
                write!(out, "{{\"accepted\":true,\"id\":{}}}", id).map_err(|_| "overflow")?;
            } else {
                return action(Command::AlarmAdd(h,m,d));
            }
        },
        Route::SettingsSave(false) => {
            api::save_settings(false).map_err(|_| "settings_rejected")?;
            out.push_str("{\"accepted\":true,\"reboot_pending\":true}").map_err(|_| "overflow")?;
        },
        Route::ReminderCancel(id)=>return action(Command::ReminderCancel(id)),
        Route::StopRinging=>return action(Command::StopRinging),
        Route::AlarmCancelAll=>return action(Command::AlarmCancelAll),
        Route::StartTimer(s)=>return action(Command::TimerStart(s)),
        Route::StopTimer=>return action(Command::TimerStop),
        _=>return Err("unsupported_route"),
    }
    Ok(out)
}

async fn process(line: &[u8], display: &DisplayTy, listing: &mut Listing,
    usb: &mut UsbSerialJtag<'_, esp_hal::Blocking>)
{
    log::info!("[usb-rpc] phase=parse");
    if let Some(req) = parse(line) {
        log::info!("[usb-rpc] phase=dispatch id={}",req.id);
        if (req.method, req.path) == ("POST", "/api/sd/upload/start") {
            if !authenticated(&req) {
                reply_error(Some(req.id), "request_rejected");
            } else {
                listing.directory = None;
                if let Err(error) = runtime::upload::receive(&req, display, usb).await {
                    reply_error(Some(req.id), error);
                }
            }
            return;
        }
        match dispatch(&req, display, listing).await {
            Ok(body) => {
                log::info!("[usb-rpc] phase=reply id={} ok=true body_bytes={}",req.id,body.len());
                reply(req.id, &body);
            }
            Err(error) => {
                log::warn!("[usb-rpc] phase=reply id={} error={}",req.id,error);
                reply_error(Some(req.id), error);
            }
        }
    } else {
        log::warn!("[usb-rpc] phase=reply error=invalid_json");
        reply_error(None, "invalid_json");
    }
    log::info!("[usb-rpc] phase=printer_returned");
}

#[embassy_executor::task]
pub async fn run(peripheral:USB_DEVICE<'static>, display: &'static DisplayTy){
    if config::USB_TOKEN.len()!=32{
        loop {
            log::warn!("[usb-rpc] state=disabled reason=invalid_token_length");
            Timer::after_millis(15000).await;
        }
    }
    let mut usb=UsbSerialJtag::new(peripheral);
    log::info!("[usb-rpc] state=ready");
    let mut line=heapless::Vec::<u8,512>::new();
    let mut discard=false;
    let mut listing = Listing::default();
    let mut received=0u32;
    let mut frames=0u32;
    let mut ticks=0u32;
    loop{
        // Bound work per tick so continuous serial traffic cannot starve UI.
        for _ in 0..128{
            let Ok(byte)=usb.read_byte() else{break;};
            received=received.saturating_add(1);
            if byte==b'\n'{
                if discard || !line.is_empty(){frames=frames.saturating_add(1);}
                if discard{esp_println::println!("\n@SC {{\"id\":null,\"ok\":false,\"error\":\"frame_too_large\"}}");}
                else if !line.is_empty(){process(&line, display, &mut listing, &mut usb).await;}
                line.clear();discard=false;
            }else if !discard && line.push(byte).is_err(){line.clear();discard=true;}
        }
        ticks+=1;
        if ticks>=3000 {
            log::info!("[usb-rpc] state=ready rx_bytes={} response_attempts={}",received,frames);
            ticks=0;
        }
        Timer::after_millis(5).await;
    }
}
