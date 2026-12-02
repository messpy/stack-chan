"""Add a checked terminal shutdown to the pinned esp-radio 0.18.0 dependency.
Only a disposable build checkout is modified; the shared Cargo cache is read-only.
"""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

def main(board):
    board=Path(board).resolve()
    manifest=board/"Cargo.toml"
    text=manifest.read_text()
    anchor='esp-radio = { version = "0.18", features = ["wifi"] }'
    if text.count(anchor)!=1 or "[patch.crates-io]" in text:
        raise ValueError("unexpected board manifest")
    hal_anchor='esp-hal = { version = "1.1", features = ["unstable"] }'
    if text.count(hal_anchor)!=1: raise ValueError("unexpected esp-hal dependency")
    manifest.write_text(text.replace(anchor,anchor.replace('"0.18"','"=0.18.0"')).replace(hal_anchor,hal_anchor.replace('"1.1"','"=1.1.2"')))
    metadata=json.loads(subprocess.check_output(["cargo","+esp","metadata","--format-version","1","--filter-platform","xtensa-esp32s3-none-elf"],cwd=board))
    packages=[p for p in metadata["packages"] if p["name"]=="esp-radio" and p["version"]=="0.18.0" and (p["source"] or "").startswith("registry+")]
    if len(packages)!=1:
        raise ValueError("expected exactly one registry esp-radio 0.18.0")
    source=Path(packages[0]["manifest_path"]).parent
    target=board/"vendor"/"esp-radio"
    shutil.copytree(source,target)
    module=target/"src/wifi/mod.rs"
    raw=module.read_bytes()
    code=raw.decode()
    anchor="impl WifiController<'_> {"
    # Only the exact first implementation, adjacent to the stock Drop.
    stock="""impl Drop for WifiController<'_> {
    fn drop(&mut self) {
        state::locked(|| {
            if let Err(e) = crate::wifi::wifi_deinit() {
                warn!("Failed to cleanly deinit wifi: {:?}", e);
            }"""
    if stock not in code or code.count(anchor)<1:
        raise ValueError("unexpected esp-radio shutdown implementation")
    method="""impl WifiController<'_> {
    /// Terminal shutdown for immediate software reset; do not reinitialize.
    /// Unlike Drop, return the actual stop/deinit/supplicant result.
    pub fn super_shutdown_for_reset(self) -> Result<(), WifiError> {
        let _controller = core::mem::ManuallyDrop::new(self);
        state::locked(|| {
            crate::wifi::wifi_deinit()?;
            set_access_point_state(WifiAccessPointState::Uninitialized);
            set_station_state(WifiStationState::Uninitialized);
            Ok(())
        })
    }
}

"""
    module.write_text(code.replace(anchor,method+anchor,1))
    # esp-hal 1.1.2 async circular TX owns its driver but has no stop API.
    # Add terminal stop to the disposable registry copy, not the shared cache.
    hal=[p for p in metadata["packages"] if p["name"]=="esp-hal" and p["version"]=="1.1.2" and (p["source"] or "").startswith("registry+")]
    if len(hal)!=1: raise ValueError("expected exactly one registry esp-hal 1.1.2")
    hal_dir=board/"vendor"/"esp-hal"
    shutil.copytree(Path(hal[0]["manifest_path"]).parent,hal_dir)
    hal_module=hal_dir/"src/i2s/master.rs"
    code=hal_module.read_text()
    anchor="    impl<BUFFER> I2sWriteDmaTransferAsync<'_, BUFFER> {\n"
    if code.count(anchor)!=1 or "fn peripheral_dma_stop(&mut self)" not in code:
        raise ValueError("unexpected async circular DMA implementation")
    method="""        /// Terminal shutdown; stop DMA before the backing buffer can be dropped.
        pub fn super_stop(mut self) {
            self.i2s_tx.i2s.tx_stop();
            self.i2s_tx.tx_channel.stop_transfer();
        }

"""
    hal_module.write_text(code.replace(anchor,anchor+method,1))
    with manifest.open("a") as out:
        out.write('\n[patch.crates-io]\nesp-radio = { path = "vendor/esp-radio" }\nesp-hal = { path = "vendor/esp-hal" }\n')
    print("[INFO] Checked terminal radio shutdown overlay; original wifi module SHA256="+hashlib.sha256(raw).hexdigest())

if __name__=="__main__":
    try:
        main(sys.argv[1])
    except (OSError,ValueError,subprocess.SubprocessError) as exc:
        raise SystemExit("[FATAL] STEP=radio_overlay REASON="+str(exc))
