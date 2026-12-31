//! SDR settings: the defaults for 1030 MHz, and the options Desperado's URIs
//! accept without applying them, or ignore without a word.
use super::{parse_rate, SourceError, DEFAULT_RATE, UPLINK_HZ};
use desperado::DeviceConfig;

pub struct Options {
    pub sample_rate: u32,
    pub center_frequency: u32,
    gain: bool,
    bias_tee: Option<bool>,
    #[cfg(feature = "airspy")]
    serial: Option<u64>,
    lna: Option<u32>,
    vga: Option<u32>,
}

fn parse_bool(key: &str, value: &str) -> Result<bool, SourceError> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Ok(true),
        "0" | "false" | "off" | "no" => Ok(false),
        _ => Err(format!("invalid {key} '{value}': expected true or false").into()),
    }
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
            bias_tee: None,
            #[cfg(feature = "airspy")]
            serial: None,
            lna: None,
            vga: None,
        };
        let mut stages = false;
        let query = spec.split_once('?').map_or("", |(_, query)| query);
        for param in query.split('&').filter(|param| !param.is_empty()) {
            let (key, value) = param
                .split_once('=')
                .ok_or_else(|| format!("{scheme} option '{param}' has no value"))?;
            match (scheme, key) {
                (_, "rate" | "sample_rate") => options.sample_rate = parse_rate(value)?,
                (_, "freq" | "frequency") => options.center_frequency = parse_rate(value)?,
                (_, "gain") => options.gain = true,
                (_, "bias_tee" | "bias-tee") => options.bias_tee = Some(parse_bool(key, value)?),
                #[cfg(feature = "airspy")]
                ("airspy", "serial") => {
                    options.serial = Some(desperado::sdr::parse_airspy_serial(value)?)
                }
                (
                    "airspy",
                    "lna" | "lna_gain" | "mix" | "mixer" | "mixer_gain" | "if" | "if_gain" | "vga"
                    | "vga_gain",
                ) => stages = true,
                ("airspy", "gain_mode" | "gain-mode") => (),
                ("hackrf", "lna" | "lna_gain") => {
                    stages = true;
                    options.lna = Some(value.parse().map_err(|_| format!("invalid {param}"))?);
                }
                ("hackrf", "vga" | "vga_gain") => {
                    stages = true;
                    options.vga = Some(value.parse().map_err(|_| format!("invalid {param}"))?);
                }
                ("hackrf", "amp" | "amp_enable") => {
                    parse_bool(key, value)?;
                }
                _ => {
                    let known = match scheme {
                        "airspy" => ", serial, lna_gain, mixer_gain, vga_gain, gain_mode",
                        "hackrf" => ", lna_gain, vga_gain, amp",
                        _ => "",
                    };
                    return Err(format!(
                        "unknown {scheme} option '{key}': expected rate, freq, gain, bias_tee{known}"
                    )
                    .into());
                }
            }
        }
        if options.gain && stages {
            return Err("give either gain or the gain of each stage, not both".into());
        }
        options.gain |= stages;
        Ok(options)
    }

    pub fn apply(&self, config: &mut DeviceConfig) {
        match config {
            #[cfg(feature = "airspy")]
            DeviceConfig::Airspy(c) => {
                if let Some(serial) = self.serial {
                    c.device = desperado::airspy::DeviceSelector::Serial(serial);
                }
                c.bias_tee = self.bias_tee.unwrap_or(false);
                if !self.gain {
                    // As jet1090: the highest sensitivity preset.
                    c.gain = desperado::Gain::Manual(50.);
                }
            }
            #[cfg(feature = "hackrf")]
            DeviceConfig::HackRf(c) => {
                use desperado::{Gain, GainElement, GainElementName};
                c.bias_tee = self.bias_tee.unwrap_or(false);
                if !self.gain || self.lna.is_some() || self.vga.is_some() {
                    let stage = |name, db: u32| GainElement {
                        name,
                        value_db: db.into(),
                    };
                    c.gain = Gain::Elements(vec![
                        stage(GainElementName::Lna, self.lna.unwrap_or(16)),
                        stage(GainElementName::Vga, self.vga.unwrap_or(34)),
                    ]);
                }
            }
            #[cfg(feature = "soapy")]
            DeviceConfig::Soapy(c) => c.bias_tee = self.bias_tee.unwrap_or(false),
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
        assert!(error("airspy://0?gian=12").contains("unknown airspy option 'gian'"));
        assert!(error("hackrf://?serial=1").contains("unknown hackrf option 'serial'"));
        assert!(error("airspy://0?bias_tee=maybe").contains("invalid bias_tee"));
        assert!(error("airspy://0?bias_tee").contains("has no value"));
        assert!(error("airspy://0?gain=20&lna_gain=3").contains("not both"));
    }
}
