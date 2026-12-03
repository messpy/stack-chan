"""Apply a fail-closed overlay to a disposable, pinned upstream checkout."""
from pathlib import Path
import shutil
import sys
from network_config import generate

def replace_once(text, old, new):
    if text.count(old) != 1:
        raise ValueError("unexpected upstream anchor: " + old[:100])
    return text.replace(old, new, 1)

def main():
    if len(sys.argv) not in (3,5):
        raise ValueError("usage: prepare.py UPSTREAM CORE_ROOT [--wifi-config FILE | --wifi-fixture MODE]")
    upstream, root = map(lambda p: Path(p).resolve(), sys.argv[1:3])
    opt, value = sys.argv[3:] if len(sys.argv)==5 else (None,None)
    if opt not in (None,"--wifi-config","--wifi-fixture"):
        raise ValueError("unknown Wi-Fi option")
    board = upstream / "boards/m5stack"
    core = upstream / "super-core"
    if core.exists():
        raise ValueError("overlay already present; use a new checkout")
    # Validate all anchors before changing files.
    manifest = board / "Cargo.toml"
    main_rs = board / "src/main.rs"
    tasks = board / "src/tasks/mod.rs"
    touch = board / "src/tasks/input.rs"
    m = replace_once(manifest.read_text(), '[dependencies]\n',
                     '[dependencies]\nstackchan-super-core = { path = "../../super-core" }\nembassy-futures = "0.1"\nembassy-sync = "0.8"\nlamfat = { version = "=0.4.2", default-features = false, features = ["alloc", "lfn", "unicode"] }\nbase64 = { version = "=0.22.1", default-features = false }\nserde = { version = "1", default-features = false, features = ["derive"] }\nserde-json-core = "0.6"\n')
    # Shared SPI and circular I2S use the audited HAL API and DMA semantics.
    m = replace_once(m, 'esp-hal = { version = "1.1",',
                     'esp-hal = { version = "=1.1.2",')
    s = main_rs.read_text()
    s = replace_once(s, "mod config;\n", "")
    start = "    let mut config_store = config::ConfigStore::new(board.flash);"
    end = "    // Real-time work goes to core 1:"
    if s.count(start) != 1 or s.count(end) != 1:
        raise ValueError("unexpected config block")
    a, b = s.index(start), s.index(end)
    if a >= b:
        raise ValueError("invalid config block order")
    s = s[:a] + '    shared_state::STATE.set_volume(50);\n    info!("StackChan Super Rust: offline prototype; no persistent settings or network");\n\n' + s[b:]
    s = replace_once(s, 'use log::{info, warn};', 'use log::info;')
    s = replace_once(s, 'shared_state::STATE.post_balloon("Rusty Stack-chan!");',
                     'shared_state::STATE.post_balloon("右上を3秒押すと3分タイマー");')
    s = replace_once(s, '''        spawner.spawn(
            tasks::net::net(spawner, board.wifi, board.rng, config_store, saved_config).unwrap(),
        );''', '''        spawner.spawn(tasks::local::local().unwrap());''')
    t = replace_once(tasks.read_text(), "pub mod net;\npub mod portal;\n", "pub mod local;\n")
    i = touch.read_text()
    i = replace_once(i, "    let mut was_touching = false;", "    let mut was_touching = false;\n    let mut corner_since: Option<u64> = None;\n    let mut corner_fired = false;")
    i = replace_once(i, "        match point {", '''        // Upper right corner is a deliberate three-second timer gesture.
        // Consume it rather than commanding the head to move to an extreme.
        let corner = point.as_ref().is_some_and(|p| p.x >= 280 && p.y <= 40);
        if corner {
            let now = Instant::now().as_millis();
            let start = *corner_since.get_or_insert(now);
            STATE.note_interaction(now as u32, INTERACT_HOLD_MS);
            STATE.set_gaze(None);
            was_touching = false;
            last_posted = None;
            if !corner_fired && now.saturating_sub(start) >= 3000 {
                crate::tasks::local::request_toggle();
                corner_fired = true;
            }
            continue;
        }
        // A continuous touch may not retrigger until the finger is lifted.
        if point.is_none() { corner_fired = false; }
        corner_since = None;

        match point {''')
    core.mkdir()
    shutil.copy2(root / "Cargo.toml", core / "Cargo.toml")
    shutil.copy2(root / "build.rs", core / "build.rs")
    (core / "assets").mkdir()
    shutil.copy2(root.parent / "firmware/host/modules/ui/assets/fonts/k8x12.ttf", core / "assets/k8x12.ttf")
    shutil.copytree(root / "src", core / "src")
    shutil.copy2(root / "device/local.rs", board / "src/tasks/local.rs")
    for path, content in [(manifest,m),(main_rs,s),(tasks,t),(touch,i)]:
        path.write_text(content)
    # First milestone is deliberately face-only. Keep prior timer code available
    # for future integration, but do not spawn it or activate any non-LCD task.
    bsp = board / "src/board/cores3.rs"
    bsp_mod = board / "src/board/mod.rs"
    bsp_text = bsp.read_text()
    if "pub fn initialize(" in bsp_text:
        raise ValueError("face-only BSP already present")
    # The reference BSP enables torque during probe. Our opted-in profile only
    # probes at boot; a deliberate command sets the goal and requests torque.
    bsp_text = replace_once(bsp_text, "                let _ = servo.output_enable();\n", "")
    # One-shot DMA for up to one second of stereo PCM (96,000 bytes).
    bsp_text = replace_once(bsp_text, "esp_hal::dma_descriptors!(0, 32768)", "esp_hal::dma_descriptors!(0, 96000)")
    driver = upstream / "m5drivers-rs/src/ili9342_dma.rs"
    driver.write_text(replace_once(driver.read_text(), "    /// Swap the bus", """    /// Borrow the bus and pins while no display operation is active.
    pub fn bus_and_pins(&mut self) -> (&mut BUS, &mut DC, &mut CS) {
        (&mut self.bus, &mut self.dc, &mut self.cs)
    }

    /// Swap the bus"""))
    # Keep upstream panel initialization and avatar rendering; share the
    # initialized driver through the Core 0 executor.
    a = bsp_text.index("type LcdDriverTy =")
    b = bsp_text.index("pub type HeadTy", a)
    bsp_text = bsp_text[:a] + 'include!("shared_spi.rs");\n' + bsp_text[b:]
    bsp_text = replace_once(bsp_text, "-> &'static mut DisplayTy {", "-> &'static DisplayTy {")
    bsp_text = replace_once(bsp_text, "let (rx_buffer, rx_descriptors, tx_buffer, tx_descriptors) = esp_hal::dma_buffers!(64, 16384);", "let (rx_buffer, rx_descriptors, tx_buffer, tx_descriptors) = esp_hal::dma_buffers!(512, 16384);")
    bsp_text = replace_once(bsp_text, "    let spi_bus = Spi::new(", """    let mut dc = esp_hal::gpio::Flex::new(dc);
    dc.apply_output_config(&OutputConfig::default());
    dc.set_low();
    dc.set_output_enable(true);
    let spi_bus = Spi::new(""")
    bsp_text = replace_once(bsp_text, "    .with_mosi(mosi)\n", "    .with_mosi(mosi)\n    .with_miso(dc.peripheral_input())\n")
    bsp_text = replace_once(bsp_text, "    let dc = Output::new(dc, Level::Low, OutputConfig::default());\n", "")
    bsp_text = replace_once(bsp_text, "    DISPLAY.init(DisplayTy(lcd.map_bus(|b| b.into_async())))",
                           "    lcd.bus_and_pins().2.set_high();\n    DISPLAY.init(DisplayTy::new(lcd.map_bus(|b| b.into_async())))")
    bsp_text = replace_once(bsp_text, "pub display: &'static mut DisplayTy", "pub display: &'static DisplayTy")
    shutil.copy2(root / "device/board/shared_spi.rs", board / "src/board/shared_spi.rs")
    bsp.write_text(bsp_text + "\n" + (root / "device/board/init.rs").read_text())
    bsp_mod.write_text(bsp_mod.read_text() + '\n#[cfg(feature = "cores3")]\npub use cores3::{initialize, telemetry, CameraSensor};\n')
    shutil.copy2(root / "device/board/gc0308_regs.rs", board / "src/board/gc0308_regs.rs")
    shutil.copy2(root / "device/main.rs", main_rs)
    shutil.copy2(root / "device/boot.rs", board / "src/boot.rs")
    shutil.copy2(root / "device/api.rs", board / "src/api.rs")
    shutil.copy2(root / "device/usb_rpc.rs", board / "src/usb_rpc.rs")
    shutil.copy2(root / "device/face/render.rs", board / "src/face.rs")
    shutil.copytree(root / "device/network", board / "src/network")
    shutil.copytree(root / "device/runtime", board / "src/runtime")
    shutil.copytree(root / "device/storage", board / "src/storage")
    mode = generate(board / "src/network/config.rs", source=value if opt=="--wifi-config" else None, fixture=value if opt=="--wifi-fixture" else None)
    print("[INFO] Overlay ready: native SimpleFace; Wi-Fi mode=" + mode + "; local touch/tone/timer; opt-in servo; explicit settings commit on dedicated partition")

if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as exc:
        print("[FATAL] STEP=overlay REASON=" + str(exc), file=sys.stderr)
        sys.exit(1)
