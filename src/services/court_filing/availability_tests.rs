use super::*;

fn all_on() -> ChannelCapabilities {
    ChannelCapabilities {
        mni_switch_on: true,
        mni_implemented: true,
        mni_endpoint_verified: true,
        cloud_a3_available: false,
        browser_implemented: false,
        firm_a1_custody_enabled: true,
    }
}

#[test]
fn requires_all_four_gates_for_mni() {
    assert_eq!(
        evaluate_gates("pje", &all_on(), true, true).channels,
        vec![PJE_MNI_CHANNEL]
    );
    assert_eq!(
        evaluate_gates("esaj", &all_on(), true, false).unavailable_reason,
        Some("court_not_pje")
    );
    let mut caps = all_on();
    caps.mni_implemented = false;
    assert_eq!(
        evaluate_gates("pje", &caps, true, false).unavailable_reason,
        Some("mni_not_implemented")
    );
    caps = all_on();
    caps.mni_switch_on = false;
    assert_eq!(
        evaluate_gates("pje", &caps, true, false).unavailable_reason,
        Some("channel_disabled")
    );
    caps = all_on();
    caps.mni_endpoint_verified = false;
    assert_eq!(
        evaluate_gates("pje", &caps, true, false).unavailable_reason,
        Some("endpoint_unverified")
    );
}

#[test]
fn reports_switch_and_endpoint_before_unknown_instance() {
    let now = Timestamp::from_second(1_766_000_000).expect("valid timestamp");
    let target = FilingTarget {
        court_code: "5.02",
        court_system: "pje",
        petition_kind: "manifestacao",
        case_instance: None,
        case_phase: Some("knowledge"),
    };
    let mut disabled = all_on();
    disabled.mni_switch_on = false;
    disabled.mni_endpoint_verified = false;
    assert_eq!(
        evaluate_target_availability(&target, &disabled, false, Vec::new(), now).unavailable_reason,
        Some("channel_disabled")
    );

    let mut unverified = all_on();
    unverified.mni_endpoint_verified = false;
    assert_eq!(
        evaluate_target_availability(&target, &unverified, false, Vec::new(), now).unavailable_reason,
        Some("endpoint_unverified")
    );

    assert_eq!(
        evaluate_target_availability(&target, &all_on(), false, Vec::new(), now).unavailable_reason,
        Some("instance_unknown")
    );
}

#[test]
fn refuses_initial_petition_unknown_instance_and_appeal_before_send() {
    let cases = [
        (
            "peticao_inicial",
            Some("first"),
            Some("knowledge"),
            true,
            "initial_petition_unsupported",
        ),
        ("manifestacao", None, Some("knowledge"), true, "instance_unknown"),
        ("recurso", Some("first"), Some("appeal"), true, "case_on_appeal"),
        ("recurso", Some("second"), Some("appeal"), false, "case_on_appeal"),
    ];
    for (petition_kind, case_instance, case_phase, has_entry, expected) in cases {
        let target = FilingTarget {
            court_code: "5.02",
            court_system: "pje",
            petition_kind,
            case_instance,
            case_phase,
        };
        assert_eq!(target_blocker(&target, has_entry), Some(expected));
    }
}

#[test]
fn browser_channel_is_always_refused() {
    let avail = ChannelAvailability {
        channels: vec![PJE_MNI_CHANNEL],
        runnable_credentials: Vec::new(),
        unavailable_reason: None,
        cloud_a3_available: false,
    };
    assert!(ensure_channel_runnable(&avail, PJE_BROWSER_CHANNEL).is_err());
    assert_eq!(
        ensure_channel_runnable(&avail, PJE_MNI_CHANNEL).unwrap(),
        PJE_MNI_CHANNEL
    );
}
