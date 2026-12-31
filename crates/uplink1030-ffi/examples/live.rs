//! `live <URI> <seconds> [rate]`: the receiver on a device, events on stdout.
//! `cargo run --release -p uplink1030-ffi --example live -- airspy:// 60`
use std::sync::Arc;
use uplink1030_ffi::{UplinkListener, UplinkReceiver, UplinkSettings};

struct Print;

impl UplinkListener for Print {
    fn on_message(&self, json: String) {
        println!("{json}");
    }
    fn on_error(&self, message: String) {
        eprintln!("error: {message}");
    }
    fn on_spectrum(&self, _: f64, _: u32, _: Vec<f32>) {}
    fn on_reception(&self, reception: uplink1030_ffi::UplinkReception) {
        eprintln!("{reception:?}");
    }
    fn on_stopped(&self) {
        eprintln!("stopped");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let uri = args.get(1).cloned().unwrap_or_else(|| "airspy://".into());
    let seconds: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(30);
    let sample_rate = args
        .get(3)
        .and_then(|s| s.parse().ok())
        .unwrap_or(10_000_000);
    let settings = UplinkSettings {
        device: uri,
        sample_rate,
        center_hz: uplink1030_ffi::uplink_frequency(),
    };
    let receiver = match UplinkReceiver::start(settings, Arc::new(Print)) {
        Ok(receiver) => receiver,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    std::thread::sleep(std::time::Duration::from_secs(seconds));
    receiver.stop();
    eprintln!("{} interrogations", receiver.messages());
}
