//! SDR settings: the defaults for 1030 MHz. Desperado reads the options, and
//! refuses those it does not know.
use super::{parse_rate, SourceError, DEFAULT_RATE, UPLINK_HZ};
use desperado::DeviceConfig;

pub struct Options {
    pub sample_rate: u32,
    pub center_frequency: u32,
    gain: bool,
    stages: bool,
}

impl Options {
    pub fn parse(scheme: &str, spec: &str) -> Result<Self, SourceError> {
        // Airspy: 10 MS/s, which the Mini accepts too. HackRF: tuned 2 MHz away from
        // its DC spike.
        let (sample_rate, center_frequency) = match scheme {
            "airspy" => (10_000_000, UPLINK_HZ),
            "hackrf" => (16_000_000, UPLINK_HZ + 2_000_000),
            _ => (DEFAULT_RATE, UPLINK_HZ),
        };
        let mut options = Self {
            sample_rate,
            center_frequency,
            gain: false,
            stages: false,
        };
        let query = spec.split_once('?').map_or("", |(_, query)| query);
        for (key, value) in query.split('&').filter_map(|param| param.split_once('=')) {
            match key {
                "rate" | "sample_rate" => options.sample_rate = parse_rate(value)?,
                "freq" | "frequency" => options.center_frequency = parse_rate(value)?,
                "gain" => options.gain = true,
                "lna" | "lna_gain" | "mix" | "mixer" | "mixer_gain" | "if" | "if_gain" | "vga"
                | "vga_gain" => options.stages = true,
                _ => (),
            }
        }
        if options.gain && options.stages {
            return Err("give either gain or the gain of each stage, not both".into());
        }
        Ok(options)
    }

    pub fn apply(&self, config: &mut DeviceConfig) {
        if self.gain {
            return;
        }
        match config {
            // As jet1090: the highest sensitivity preset.
            #[cfg(feature = "airspy")]
            DeviceConfig::Airspy(c) if !self.stages => c.gain = desperado::Gain::Manual(50.),
            #[cfg(feature = "hackrf")]
            DeviceConfig::HackRf(c) => {
                use desperado::{Gain, GainElement, GainElementName};
                let mut stages = match std::mem::replace(&mut c.gain, Gain::Auto) {
                    Gain::Elements(stages) => stages,
                    _ => Vec::new(),
                };
                for (name, value_db) in [(GainElementName::Lna, 16.), (GainElementName::Vga, 34.)] {
                    if !stages.iter().any(|stage| stage.name == name) {
                        stages.push(GainElement { name, value_db });
                    }
                }
                c.gain = Gain::Elements(stages);
            }
            #[allow(unreachable_patterns)]
            _ => (),
        }
    }
}

#[cfg(all(test, feature = "airspy", feature = "hackrf"))]
mod tests {
    use super::super::{Input, Source};
    use desperado::{airspy::DeviceSelector, DeviceConfig, Gain, GainElementName};

    fn source(uri: &str) -> Source {
        uri.parse().unwrap()
    }
    fn error(uri: &str) -> String {
        uri.parse::<Source>().unwrap_err().to_string()
    }
    #[test]
    fn a_bare_airspy_receives_1030_mhz() {
        let s = source("airspy://");
        assert_eq!(
            (s.sample_rate, s.center_frequency),
            (10_000_000, 1_030_000_000)
        );
        let Input::Device(DeviceConfig::Airspy(c)) = s.input else {
            panic!()
        };
        assert_eq!((c.sample_rate, c.gain), (10_000_000, Gain::Manual(50.)));
        assert!(!c.bias_tee);
    }
    #[test]
    fn airspy_options_reach_the_device() {
        let uri = "airspy://?serial=0x0123456789ABCDEF&bias_tee=1&lna_gain=14&vga=9";
        let Input::Device(DeviceConfig::Airspy(c)) = source(uri).input else {
            panic!()
        };
        assert_eq!(c.device, DeviceSelector::Serial(0x0123456789ABCDEF));
        assert!(c.bias_tee);
        assert_eq!(
            (c.lna_gain, c.mixer_gain, c.vga_gain),
            (Some(14), None, Some(9))
        );
        let Input::Device(DeviceConfig::Airspy(c)) = source("airspy://0?gain=auto").input else {
            panic!()
        };
        assert_eq!(c.gain, Gain::Auto);
    }
    #[test]
    fn hackrf_defaults_and_stages_reach_the_device() {
        for (uri, lna, vga) in [
            ("hackrf://", 16., 34.),
            ("hackrf://?lna_gain=24&vga_gain=40", 24., 40.),
            ("hackrf://?lna_gain=24", 24., 34.),
        ] {
            let s = source(uri);
            assert_eq!(
                (s.sample_rate, s.center_frequency),
                (16_000_000, 1_032_000_000)
            );
            let Input::Device(DeviceConfig::HackRf(c)) = s.input else {
                panic!()
            };
            let Gain::Elements(elements) = c.gain else {
                panic!()
            };
            let stages: Vec<_> = elements
                .iter()
                .map(|e| (e.name.clone(), e.value_db))
                .collect();
            assert_eq!(
                stages,
                [(GainElementName::Lna, lna), (GainElementName::Vga, vga)]
            );
        }
    }
    #[test]
    fn mistakes_are_reported() {
        assert!(error("airspy://0?gian=12").contains("Unknown option 'gian' for airspy"));
        assert!(error("hackrf://?serial=1").contains("Unknown option 'serial' for hackrf"));
        assert!(error("airspy://0?bias_tee=maybe").contains("Invalid bias_tee"));
        assert!(error("airspy://0?bias_tee").contains("has no value"));
        assert!(error("airspy://0?gain=20&lna_gain=3").contains("not both"));
    }
}
