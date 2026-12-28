//! Reading the beta output (normalized by `rs1030::stream`).

use serde_json::Value;

/// The aircraft a message is about: its target, or the sender of a TCAS broadcast.
/// A broadcast without a usable sender keeps the all-call address, no aircraft's.
pub fn activity_address(message: &Value) -> Option<&str> {
    if message["uf"] == "16" && message["kind"] == "acas_b" {
        // October 2026 recordings kept the sender apart, in `mid`.
        return match (message["address_role"].as_str(), message["mid"].as_str()) {
            (Some("sender"), _) => message["icao24"].as_str(),
            (_, Some(mid)) => Some(mid),
            _ => Some("ffffff"),
        };
    }
    message["icao24"].as_str()
}

/// UI/replay access accepts both old recordings and the new observation layout.
pub fn observation<'a>(message: &'a Value, key: &str) -> &'a Value {
    message
        .get("metadata")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get(key))
        .unwrap_or(&message[key])
}

#[cfg(test)]
mod tests {
    use super::*;
    use rs1030::stream::normalize_output;
    use serde_json::json;

    fn normalized(mut value: Value) -> Value {
        normalize_output(value.as_object_mut().unwrap());
        value
    }

    #[test]
    fn measurements_move_to_one_observation_without_a_version_or_merging() {
        let value =
            normalized(json!({"uf":"4", "icao24":"392aed", "rssi":-25.0, "confidence":0.95}));
        assert_eq!(
            value["metadata"],
            json!([{"rssi":-25.0, "confidence":0.95}])
        );
        assert!(value.get("rssi").is_none());
        assert!(value.get("confidence").is_none());
        assert!(value.get("v").is_none());
        assert_eq!(value["icao24"], "392aed");
        assert_eq!(normalized(value.clone()), value);
    }

    #[test]
    fn acas_broadcast_uses_sender_and_preserves_ap_without_a_fake_aircraft() {
        let value = normalized(
            json!({"uf":"16", "kind":"acas_b", "icao24":"ffffff", "mid":"4B1804", "known":true}),
        );
        assert_eq!(value["icao24"], "4b1804");
        assert_eq!(value["ap"], "ffffff");
        assert_eq!(value["address_role"], "sender");
        assert!(value.get("mid").is_none());
        assert!(value.get("known").is_none());
        assert_eq!(normalized(value.clone()), value);
    }

    #[test]
    fn resolution_keeps_target_and_mid_sender_distinct() {
        let value =
            normalized(json!({"uf":"16", "kind":"resolution", "icao24":"392aed", "mid":"4b1804"}));
        assert_eq!(value["icao24"], "392aed");
        assert_eq!(value["mid"], "4b1804");
        assert!(value.get("ap").is_none());
    }

    #[test]
    fn reserved_sender_is_not_promoted_as_aircraft_identity() {
        for sender in ["ffffff", "000000", "bad"] {
            let value =
                normalized(json!({"uf":"16", "kind":"acas_b", "icao24":"ffffff", "mid":sender}));
            assert!(value.get("icao24").is_none());
            assert_eq!(value["ap"], "ffffff");
            assert_eq!(activity_address(&value), Some("ffffff"));
        }
    }

    #[test]
    fn observation_reader_accepts_both_layouts() {
        let old = json!({"rssi":-20.0, "confidence":0.9});
        let new = normalized(old.clone());
        assert_eq!(observation(&old, "rssi"), observation(&new, "rssi"));
        assert_eq!(
            observation(&old, "confidence"),
            observation(&new, "confidence")
        );
        assert!(observation(&new, "missing").is_null());
    }
}
