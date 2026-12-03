//! Authenticated, streamed USB uploads. Partial files use a private staging name.
use alloc::vec::Vec;
use base64::{engine::general_purpose::STANDARD, Engine};
use core::{cell::Cell, fmt::Write as _, sync::atomic::{AtomicBool, Ordering}};
use embassy_time::{with_timeout, Duration, Instant, Timer};
use esp_hal::{rng::Rng, usb_serial_jtag::UsbSerialJtag};
use heapless::String;
use lamfat::{Error as FatError, FileSystem, FsOptions, Write as _};
use stackchan_super_core::storage::{fat32::Volume, sd_upload::{Partition, Progress, Sectors}};
use crate::{board::DisplayTy, usb_rpc::{self, Request}};

const CHUNK: usize = 2048;
const FRAME_LIMIT: usize = 3072;
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

struct Active;
impl Drop for Active {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Relaxed);
    }
}

struct CardIo<'a> {
    display: &'a DisplayTy,
    cid: [u8; 16],
    started: Cell<Instant>,
    write_failed: Cell<bool>,
}

impl CardIo<'_> {
    async fn next_step(&self) {
        self.display.wait_for_sd().await;
        self.started.set(Instant::now());
    }

    fn validate_card(&self) -> Result<(), ()> {
        if self.started.get().elapsed().as_millis() >= 400
            || self.display.sd_cid().map_err(|_| ())? != self.cid {
            return Err(());
        }
        Ok(())
    }
}

impl Sectors for &CardIo<'_> {
    fn read(&self, lba: u32, out: &mut [u8; 512]) -> Result<(), ()> {
        self.validate_card()?;
        self.display.upload_read(lba, out).map_err(|_| ())
    }

    fn write_verified(&self, lba: u32, data: &[u8; 512]) -> Result<(), ()> {
        if self.write_failed.get() { return Err(()); }
        let result = self.validate_card()
            .and_then(|()| self.display.upload_write(lba, data).map_err(|_| ()));
        // Do not write more metadata after an ambiguous I/O failure.
        if result.is_err() { self.write_failed.set(true); }
        result
    }
}

fn filesystem_error(error: FatError<()>) -> &'static str {
    match error {
        FatError::AlreadyExists => "destination_exists",
        FatError::NotEnoughSpace => "sd_full",
        FatError::NotFound => "directory_not_found",
        _ => "sd_upload_io_error",
    }
}

#[derive(Clone, Copy)]
enum Disposition {
    Publish(u32),
    Abort(Option<u32>),
}

pub async fn receive(request: &Request<'_>, display: &DisplayTy,
    usb: &mut UsbSerialJtag<'_, esp_hal::Blocking>) -> Result<(), &'static str>
{
    if request.cursor.is_some() || request.offset.is_some() || request.data.is_some() || request.crc32.is_some() {
        return Err("invalid_upload_request");
    }
    let requested = request.name.ok_or("invalid_file_name")?;
    let mut filename = String::<96>::new();
    if requested.as_bytes().first().is_some_and(|byte| !byte.is_ascii()) {
        filename.push_str("file-").map_err(|_| "invalid_file_name")?;
    }
    filename.push_str(requested).map_err(|_| "invalid_file_name")?;
    if !stackchan_super_core::storage::sd_upload::valid_basename(&filename) {
        return Err("invalid_file_name");
    }
    let filename = filename.as_str();
    let size = request.size.ok_or("missing_upload_size")?;
    let directory = match request.file.unwrap_or("/sd") {
        "/sd" | "/sd/" => "",
        path => path.strip_prefix("/sd/").filter(|path|
            path.len() <= 240 && path.split('/').all(stackchan_super_core::storage::sd_upload::valid_basename))
            .ok_or("invalid_directory")?,
    };
    if crate::storage::request::commit_requested() || !super::save_safe() {
        return Err("device_busy");
    }
    let mut line = Vec::new();
    line.try_reserve_exact(FRAME_LIMIT).map_err(|_| "upload_buffers_unavailable")?;
    let mut decoded = Vec::new();
    decoded.try_reserve_exact(CHUNK).map_err(|_| "upload_buffers_unavailable")?;
    decoded.resize(CHUNK, 0);
    ACTIVE.store(true, Ordering::Relaxed);
    let _active = Active;
    display.wait_for_sd().await;
    let cid = display.sd_cid().map_err(|_| "sd_unavailable_or_read_failed")?;
    let volume = display.with_sd(|io| {
        let volume = Volume::mount(io)?;
        volume.directory(io, directory)?;
        Ok(volume)
    }).await.map_err(|_| "sd_unavailable_or_invalid_directory")?;
    display.wait_for_sd().await;
    if display.sd_cid().map_err(|_| "sd_unavailable_or_read_failed")? != cid {
        return Err("sd_card_changed");
    }
    let device = CardIo { display, cid, started: Cell::new(Instant::now()),
        write_failed: Cell::new(false) };
    let (first, sectors) = volume.partition();
    let fs = FileSystem::new(Partition::new(&device, first, sectors).ok_or("invalid_partition")?,
        FsOptions::new()).map_err(filesystem_error)?;
    let dir = if directory.is_empty() {
        fs.root_dir()
    } else {
        fs.root_dir().open_dir(directory).map_err(filesystem_error)?
    };
    match dir.open_file(filename) {
        Err(FatError::NotFound) => {}
        Ok(_) => return Err("destination_exists"),
        Err(error) => return Err(filesystem_error(error)),
    }
    let token = Rng::new().random();
    let mut stage = String::<32>::new();
    write!(stage, ".stackchan-upload-{token:08x}.tmp").map_err(|_| "overflow")?;
    match dir.open_file(&stage) {
        Err(FatError::NotFound) => {}
        Ok(_) => return Err("staging_exists"),
        Err(error) => return Err(filesystem_error(error)),
    }
    let mut file = dir.create_file(&stage).map_err(filesystem_error)?;
    let mut started = String::<164>::new();
    write!(started, "{{\"cursor\":{token},\"offset\":0,\"name\":\"{filename}\"}}")
        .map_err(|_| "overflow")?;
    usb_rpc::reply(request.id, &started);

    let mut progress = Progress::new(size);
    let disposition = loop {
        let Ok(()) = with_timeout(Duration::from_secs(20), read_frame(usb, &mut line)).await else {
            break Disposition::Abort(None);
        };
        let Some(req) = usb_rpc::parse(&line) else {
            usb_rpc::reply_error(None, "invalid_json_or_frame");
            continue;
        };
        if !usb_rpc::authenticated(&req) {
            usb_rpc::reply_error(Some(req.id), "request_rejected");
            continue;
        }
        if req.method != "POST" || req.cursor != Some(token) || req.file.is_some() ||
            req.name.is_some() || req.size.is_some() {
            usb_rpc::reply_error(Some(req.id), "upload_busy_or_invalid_cursor");
            continue;
        }

        match (req.path, req.offset, req.data, req.crc32) {
            ("/api/sd/upload/chunk", Some(offset), Some(data), None) => {
                let Ok(size) = STANDARD.decode_slice(data, &mut decoded) else {
                    usb_rpc::reply_error(Some(req.id), "invalid_upload_data");
                    continue;
                };
                if !progress.accepts(offset, size) {
                    usb_rpc::reply_error(Some(req.id), "invalid_upload_offset");
                    continue;
                }
                device.next_step().await;
                if file.write_all(&decoded[..size]).is_err() {
                    usb_rpc::reply_error(Some(req.id), "sd_upload_write_failed");
                    break Disposition::Abort(None);
                }
                let next = progress.written(offset, &decoded[..size]).unwrap();
                reply_offset(req.id, token, next);
            }
            ("/api/sd/upload/finish", None, None, Some(crc)) if progress.verified(crc) => {
                break Disposition::Publish(req.id);
            }
            ("/api/sd/upload/finish", None, None, Some(_)) => {
                usb_rpc::reply_error(Some(req.id), "upload_size_or_checksum_mismatch");
                break Disposition::Abort(None);
            }
            ("/api/sd/upload/abort", None, None, None) => break Disposition::Abort(Some(req.id)),
            _ => usb_rpc::reply_error(Some(req.id), "invalid_upload_request"),
        }
    };

    device.next_step().await;
    let flushed = file.flush();
    drop(file);
    // On a changed or missing card, the adapter refuses cleanup as well as writes.
    match disposition {
        Disposition::Abort(id) => {
            device.next_step().await;
            let cleanup = dir.remove(&stage).map_err(filesystem_error);
            match id {
                Some(id) => match cleanup {
                    Ok(()) => usb_rpc::reply(id, "{\"aborted\":true}"),
                    Err(error) => usb_rpc::reply_error(Some(id), error),
                },
                None if cleanup.is_err() => log::warn!("[sd-upload] staging cleanup failed"),
                None => {}
            }
        }
        Disposition::Publish(id) => {
            let result = if let Err(error) = flushed { Err(filesystem_error(error)) } else {
                // The library rejects destinations that appeared since start.
                dir.rename(&stage, &dir, filename).map_err(filesystem_error)
            };
            drop(dir);
            device.next_step().await;
            let unmount = fs.unmount().map_err(filesystem_error);
            match result.and(unmount) {
                Ok(()) => usb_rpc::reply(id, "{\"saved\":true}"),
                Err(error) => usb_rpc::reply_error(Some(id), error),
            }
            return Ok(());
        }
    }
    drop(dir);
    device.next_step().await;
    if fs.unmount().is_err() { log::warn!("[sd-upload] unmount failed"); }
    Ok(())
}

fn reply_offset(id: u32, cursor: u32, offset: u32) {
    let mut body = String::<96>::new();
    if write!(body, "{{\"cursor\":{cursor},\"offset\":{offset}}}").is_ok() {
        usb_rpc::reply(id, &body);
    }
}

// Poll USB in small intervals and bound the frame buffer. A partial frame is
// discarded on timeout with the owning upload session.
async fn read_frame(usb: &mut UsbSerialJtag<'_, esp_hal::Blocking>, out: &mut Vec<u8>) {
    out.clear();
    let mut oversize = false;
    loop {
        for _ in 0..128 {
            let Ok(byte) = usb.read_byte() else { break; };
            if byte == b'\n' {
                if oversize { out.clear(); }
                return;
            }
            if !oversize {
                if out.len() == FRAME_LIMIT { oversize = true; }
                else { out.push(byte); }
            }
        }
        Timer::after_millis(1).await;
    }
}
