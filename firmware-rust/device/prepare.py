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
                     '[dependencies]\nstackchan-super-core = { path = "../../super-core" }\nembassy-futures = "0.1"\n')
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
    # The LCD owner also owns GPIO35. SD reads use that owner's SPI bus only
    # between completed display DMA transfers. No stolen/reborrowed runtime pins.
    bsp_text = replace_once(bsp_text,
        "Ili9342Dma<SpiDmaBus<'static, Async>, Output<'static>, Output<'static>, LcdRstTy>",
        "Ili9342Dma<SpiDmaBus<'static, Async>, esp_hal::gpio::Flex<'static>, Output<'static>, LcdRstTy>")
    bsp_text = replace_once(bsp_text,
        "    let spi_bus = Spi::new(\n        spi2,",
        "    let mut dc = esp_hal::gpio::Flex::new(dc);\n    dc.apply_output_config(&OutputConfig::default());\n    dc.set_low();\n    let miso = dc.peripheral_input();\n    let spi_bus = Spi::new(\n        spi2,")
    bsp_text = replace_once(bsp_text,
        "    .with_mosi(mosi)\n    .with_dma(dma)",
        "    .with_mosi(mosi)\n    .with_miso(miso)\n    .with_dma(dma)")
    bsp_text = replace_once(bsp_text,
        "    let dc = Output::new(dc, Level::Low, OutputConfig::default());",
        "    dc.set_input_enable(false);\n    dc.set_output_enable(true);")
    bsp_text = replace_once(bsp_text,
        "        self.0.blit(x as u16, y as u16, w as u16, h as u16, pixels).await",
        "        if SHARED_SPI_FAULT.load(core::sync::atomic::Ordering::Relaxed) { return Err(m5drivers_rs::Ili9342DmaError::Spi(embedded_hal::spi::ErrorKind::Other)); }\n        self.0.blit(x as u16, y as u16, w as u16, h as u16, pixels).await")
    bsp_text = replace_once(bsp_text,
        "        self.0.fill_rect(x as u16, y as u16, w as u16, h as u16, color).await",
        "        if SHARED_SPI_FAULT.load(core::sync::atomic::Ordering::Relaxed) { return Err(m5drivers_rs::Ili9342DmaError::Spi(embedded_hal::spi::ErrorKind::Other)); }\n        self.0.fill_rect(x as u16, y as u16, w as u16, h as u16, color).await")
    driver = upstream / "m5drivers-rs/src/ili9342_dma.rs"
    driver.write_text(replace_once(driver.read_text(),
        "    /// Swap the bus for another type (e.g. blocking → async) keeping panel state.",
        "    /// Borrow exclusive hardware only between completed LCD transfers.\n    pub fn super_parts_mut(&mut self) -> (&mut BUS, &mut DC, &mut CS) { (&mut self.bus, &mut self.dc, &mut self.cs) }\n\n    /// Swap the bus for another type (e.g. blocking → async) keeping panel state."))
    # The circular DMA buffer is 16,368 bytes. Keep the original 32 KiB descriptor capacity.
    bsp.write_text(bsp_text + "\n" + (root / "device/board/init.rs").read_text())
    bsp_mod.write_text(bsp_mod.read_text() + '\n#[cfg(feature = "cores3")]\npub use cores3::{initialize, telemetry, CameraSensor};\n')
    shutil.copy2(root / "device/board/gc0308_regs.rs", board / "src/board/gc0308_regs.rs")
    shutil.copy2(root / "device/main.rs", main_rs)
    shutil.copy2(root / "device/boot.rs", board / "src/boot.rs")
    shutil.copy2(root / "device/api.rs", board / "src/api.rs")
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
