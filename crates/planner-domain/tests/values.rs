//! Unit tests of the value objects (testing.md T1; domain-model.md Value objects).
//!
//! Every constructor: valid, boundary and refused input. Text constructors other than
//! `IdpSubject` trim Unicode `White_Space` first (FR-PLT-006) and count code points.

use planner_domain::values::{
    CliDeviceId, Color, Credential, CredentialHash, CredentialKind, DeviceId, Email, IdpSubject,
    LONG_TEXT_MAX_BYTES, LongText, Name64, Name200, PhotoKey, PkceChallenge, ProjectName,
    RedirectTarget, SessionIdHash, TagName, TagValue, Title, ValueError, ValueRule, is_random_text,
    optional_text,
};

/// The rule a refused input broke, or `None` when it was accepted.
fn rule<T>(result: Result<T, ValueError>) -> Option<ValueRule> {
    result.err().map(|e| e.rule())
}

/// `count` copies of `c`.
fn rep(c: char, count: usize) -> String {
    std::iter::repeat_n(c, count).collect()
}

/// Characters with the Unicode `White_Space` property, from both ASCII and beyond.
const WHITE_SPACE: [char; 12] = [
    ' ', '\t', '\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{00A0}', '\u{1680}', '\u{2000}',
    '\u{2028}', '\u{3000}',
];

/// Characters often mistaken for whitespace that lack the `White_Space` property.
const NOT_WHITE_SPACE: [char; 3] = ['\u{200B}', '\u{FEFF}', '\u{180E}'];

// ------------------------------------------------------------------------------------------
// Bounded free text: Title, Name200, Name64
// ------------------------------------------------------------------------------------------

/// Common checks of a code-point bounded text constructor of maximum `max`.
fn check_bounded<T: std::fmt::Debug>(
    max: usize,
    new: impl Fn(&str) -> Result<T, ValueError>,
    as_str: impl Fn(&T) -> &str,
    requirement: &str,
) {
    // Boundaries in code points, with 1-, 2- and 4-byte characters.
    for c in ['a', 'é', '😀'] {
        assert_eq!(as_str(&new(&rep(c, 1)).unwrap()), rep(c, 1));
        assert_eq!(
            as_str(&new(&rep(c, max)).unwrap()),
            rep(c, max),
            "{max} x {c}"
        );
        let err = new(&rep(c, max + 1)).unwrap_err();
        assert_eq!(err.rule(), ValueRule::TooLong, "{} x {c}", max + 1);
        assert!(err.requirement().contains(requirement), "{err}");
    }
    // A combining sequence counts each code point: e + U+0301 is 2 code points.
    let combining = "e\u{0301}".repeat(max / 2);
    assert!(new(&combining).is_ok());
    assert_eq!(
        rule(new(&format!("{combining}e\u{0301}"))),
        Some(ValueRule::TooLong)
    );
    // Trimming happens before the length check and keeps interior whitespace.
    let padded = format!("\u{00A0} {}\t\u{3000}", rep('x', max));
    assert_eq!(as_str(&new(&padded).unwrap()), rep('x', max));
    assert_eq!(as_str(&new(" a  b ").unwrap()), "a  b");
    // Empty after trimming is missing (FR-PLT-006).
    for input in ["", " ", "\t\n", "\u{00A0}\u{3000}"] {
        let err = new(input).unwrap_err();
        assert_eq!(err.rule(), ValueRule::Missing, "{input:?}");
        assert_eq!(err.requirement(), "FR-PLT-006");
    }
}

#[test]
fn fr_wi_005_fr_wi_025_title_is_1_to_200_code_points() {
    check_bounded(200, Title::new, Title::as_str, "FR-WI-025");
    let err = Title::new(&rep('a', 201)).unwrap_err();
    assert_eq!(err.value_type(), "Title");
    assert_eq!(err.to_string(), "Title is too long (FR-WI-005, FR-WI-025)");
}

#[test]
fn fr_spr_024_fr_rel_021_fr_kbn_022_name200_is_1_to_200_code_points() {
    check_bounded(200, Name200::new, Name200::as_str, "FR-SPR-024");
    assert_eq!(Name200::new("").unwrap_err().value_type(), "Name200");
}

#[test]
fn fr_idn_022_name64_is_1_to_64_code_points() {
    check_bounded(64, Name64::new, Name64::as_str, "FR-IDN-022");
    assert_eq!(Name64::new("").unwrap_err().value_type(), "Name64");
}

#[test]
fn fr_plt_006_trims_every_white_space_character() {
    for c in WHITE_SPACE {
        let input = format!("{c}{c}word{c}");
        assert_eq!(
            Title::new(&input).unwrap().as_str(),
            "word",
            "U+{:04X}",
            u32::from(c)
        );
        assert_eq!(
            rule(Title::new(&rep(c, 3))),
            Some(ValueRule::Missing),
            "U+{:04X}",
            u32::from(c)
        );
    }
}

#[test]
fn fr_plt_006_does_not_trim_characters_without_white_space() {
    for c in NOT_WHITE_SPACE {
        let input = format!("{c}word{c}");
        assert_eq!(
            Title::new(&input).unwrap().as_str(),
            input,
            "U+{:04X}",
            u32::from(c)
        );
        // Alone, such a character is a 1-code-point value, not a missing one.
        assert_eq!(Title::new(&c.to_string()).unwrap().as_str(), c.to_string());
    }
}

// ------------------------------------------------------------------------------------------
// LongText
// ------------------------------------------------------------------------------------------

#[test]
fn fr_wi_025_d7_long_text_accepts_1_code_point_and_trims() {
    assert_eq!(LongText::new("x").unwrap().as_str(), "x");
    assert_eq!(
        LongText::new("\u{2028} line one\nline two \u{0085}")
            .unwrap()
            .as_str(),
        "line one\nline two"
    );
    for input in ["", "  ", "\u{3000}"] {
        let err = LongText::new(input).unwrap_err();
        assert_eq!(err.rule(), ValueRule::Missing);
        assert_eq!(err.requirement(), "FR-PLT-006");
        assert_eq!(err.value_type(), "LongText");
    }
}

#[test]
fn d7_long_text_limit_is_16_777_215_utf8_bytes() {
    assert_eq!(LONG_TEXT_MAX_BYTES, 16_777_215);
    let max = "a".repeat(LONG_TEXT_MAX_BYTES);
    assert_eq!(
        LongText::new(&max).unwrap().as_str().len(),
        LONG_TEXT_MAX_BYTES
    );
    // Trimming precedes the byte count.
    assert!(LongText::new(&format!("  {max}\n")).is_ok());
    let err = LongText::new(&format!("{max}a")).unwrap_err();
    assert_eq!(err.rule(), ValueRule::TooLong);
    assert!(err.requirement().contains("D7"), "{err}");
}

#[test]
fn d7_long_text_limit_counts_bytes_not_code_points() {
    // 16,777,213 one-byte characters plus one two-byte character: 16,777,214 code points but
    // 16,777,215 bytes, accepted; one more byte is refused.
    let at_limit = format!("{}é", "a".repeat(LONG_TEXT_MAX_BYTES - 2));
    assert_eq!(at_limit.len(), LONG_TEXT_MAX_BYTES);
    assert!(LongText::new(&at_limit).is_ok());
    let over = format!("{}é", "a".repeat(LONG_TEXT_MAX_BYTES - 1));
    assert_eq!(over.chars().count(), LONG_TEXT_MAX_BYTES);
    assert_eq!(rule(LongText::new(&over)), Some(ValueRule::TooLong));
}

// ------------------------------------------------------------------------------------------
// optional_text
// ------------------------------------------------------------------------------------------

#[test]
fn fr_plt_006_optional_text_empty_after_trimming_is_none() {
    for input in ["", " ", "\t\r\n", "\u{00A0}\u{2028}\u{3000}"] {
        assert_eq!(optional_text(input, LongText::new), Ok(None), "{input:?}");
        assert_eq!(optional_text(input, TagValue::new), Ok(None), "{input:?}");
        assert_eq!(optional_text(input, Color::new), Ok(None), "{input:?}");
    }
}

#[test]
fn fr_plt_006_optional_text_present_value_is_validated() {
    assert_eq!(
        optional_text("  goal  ", LongText::new)
            .unwrap()
            .map(|t| t.as_str().to_owned()),
        Some("goal".to_owned())
    );
    let err = optional_text(&rep('a', 201), Title::new).unwrap_err();
    assert_eq!(err.rule(), ValueRule::TooLong);
    assert_eq!(
        rule(optional_text("Upper", TagValue::new)),
        Some(ValueRule::Malformed)
    );
}

// ------------------------------------------------------------------------------------------
// TagName, TagValue
// ------------------------------------------------------------------------------------------

/// Common checks of `^[a-z0-9_-]{1,50}$`.
fn check_tag_token<T: std::fmt::Debug>(
    name: &str,
    new: impl Fn(&str) -> Result<T, ValueError>,
    as_str: impl Fn(&T) -> &str,
) {
    for valid in [
        "a",
        "0",
        "_",
        "-",
        "abcdefghijklmnopqrstuvwxyz",
        "0123456789",
        "priority-high_2",
    ] {
        assert_eq!(as_str(&new(valid).unwrap()), valid);
    }
    assert_eq!(as_str(&new(&rep('z', 50)).unwrap()), rep('z', 50));
    assert_eq!(as_str(&new("  status \u{00A0}").unwrap()), "status");
    let err = new(&rep('z', 51)).unwrap_err();
    assert_eq!((err.rule(), err.value_type()), (ValueRule::TooLong, name));
    assert_eq!(err.requirement(), "FR-TAG-012, FR-TAG-014");
    for malformed in [
        "Status",
        "STATUS",
        "a b",
        "a::b",
        "a.b",
        "a/b",
        "é",
        "a\u{200B}",
        "+",
    ] {
        let err = new(malformed).unwrap_err();
        assert_eq!(err.rule(), ValueRule::Malformed, "{malformed:?}");
        assert_eq!(err.requirement(), "FR-TAG-012, FR-TAG-014");
    }
    // Over-long and malformed at once: the character set is reported.
    assert_eq!(rule(new(&rep('Z', 51))), Some(ValueRule::Malformed));
    for missing in ["", "   "] {
        let err = new(missing).unwrap_err();
        assert_eq!(
            (err.rule(), err.requirement()),
            (ValueRule::Missing, "FR-PLT-006")
        );
    }
}

#[test]
fn fr_tag_012_fr_tag_014_tag_name_matches_lowercase_pattern_1_to_50() {
    check_tag_token("TagName", TagName::new, TagName::as_str);
}

#[test]
fn fr_tag_012_fr_tag_014_tag_value_matches_lowercase_pattern_1_to_50() {
    check_tag_token("TagValue", TagValue::new, TagValue::as_str);
}

#[test]
fn fr_tag_014_tag_value_empty_is_refused_and_absent_is_none() {
    assert_eq!(rule(TagValue::new("")), Some(ValueRule::Missing));
    assert_eq!(optional_text("", TagValue::new), Ok(None));
}

// ------------------------------------------------------------------------------------------
// Color
// ------------------------------------------------------------------------------------------

#[test]
fn fr_tag_013_color_parses_rrggbb() {
    for (input, rgb) in [
        ("#000000", 0x0000_0000),
        ("#FFFFFF", 0x00FF_FFFF),
        ("#123456", 0x0012_3456),
        ("#abcdef", 0x00AB_CDEF),
        (" #00ff00\t", 0x0000_FF00),
    ] {
        assert_eq!(Color::new(input).unwrap().rgb(), rgb, "{input:?}");
    }
}

#[test]
fn fr_tag_015_color_case_only_differences_are_the_same_value() {
    assert_eq!(
        Color::new("#ff0000").unwrap(),
        Color::new("#FF0000").unwrap()
    );
    assert_eq!(
        Color::new("#aBcDeF").unwrap(),
        Color::new("#AbCdEf").unwrap()
    );
    assert_eq!(Color::new("#ff0000").unwrap().to_string(), "#FF0000");
    assert_eq!(Color::new("#abcdef").unwrap().to_string(), "#ABCDEF");
}

#[test]
fn fr_tag_013_color_refuses_other_forms() {
    for input in [
        "#F00",
        "#FF000",
        "#FF00000",
        "FF0000",
        "##FF0000",
        "#GG0000",
        "#FF 000",
        "#+FFFFF",
        "#-FFFFF",
        "#ééé",
        "#FF0000;",
        "rgb(0,0,0)",
    ] {
        let err = Color::new(input).unwrap_err();
        assert_eq!(err.rule(), ValueRule::Malformed, "{input:?}");
        assert_eq!(err.requirement(), "FR-TAG-013, FR-TAG-015");
    }
    let err = Color::new(" ").unwrap_err();
    assert_eq!(
        (err.rule(), err.requirement()),
        (ValueRule::Missing, "FR-PLT-006")
    );
}

#[test]
fn fr_tag_013_color_from_rgb_accepts_24_bits_only() {
    assert_eq!(Color::from_rgb(0).unwrap().to_string(), "#000000");
    assert_eq!(Color::from_rgb(0xAB).unwrap().to_string(), "#0000AB");
    assert_eq!(
        Color::from_rgb(0x00FF_FFFF).unwrap(),
        Color::new("#ffffff").unwrap()
    );
    for rgb in [0x0100_0000, u32::MAX] {
        assert_eq!(
            rule(Color::from_rgb(rgb)),
            Some(ValueRule::OutOfRange),
            "{rgb:#X}"
        );
    }
    let parsed = Color::new("#1a2B3c").unwrap();
    assert_eq!(Color::from_rgb(parsed.rgb()).unwrap(), parsed);
}

// ------------------------------------------------------------------------------------------
// ProjectName
// ------------------------------------------------------------------------------------------

#[test]
fn fr_prj_005_project_name_matches_pattern() {
    for valid in ["a", "z9", "my_project", "a_", "a0_b1"] {
        assert_eq!(ProjectName::new(valid).unwrap().as_str(), valid);
    }
    let max = format!("a{}", rep('0', 49));
    assert_eq!(ProjectName::new(&max).unwrap().as_str(), max);
    assert_eq!(ProjectName::new(" \u{00A0}abc\n").unwrap().as_str(), "abc");
    let err = ProjectName::new(&format!("{max}0")).unwrap_err();
    assert_eq!(
        (err.rule(), err.requirement()),
        (ValueRule::TooLong, "FR-PRJ-005")
    );
    for malformed in ["1abc", "_abc", "Abc", "a-b", "a b", "aé", "a.b"] {
        let err = ProjectName::new(malformed).unwrap_err();
        assert_eq!(err.rule(), ValueRule::Malformed, "{malformed:?}");
        assert_eq!(err.requirement(), "FR-PRJ-005");
    }
    assert_eq!(rule(ProjectName::new("")), Some(ValueRule::Missing));
}

// ------------------------------------------------------------------------------------------
// CliDeviceId, DeviceId
// ------------------------------------------------------------------------------------------

const DEVICE: &str = "AbCdEfGhIjKlMnOpQrStUv01";

#[test]
fn fr_auth_013_cli_device_id_is_24_alphanumerics() {
    assert_eq!(DEVICE.len(), 24);
    assert_eq!(CliDeviceId::new(DEVICE).unwrap().as_str(), DEVICE);
    assert_eq!(
        CliDeviceId::new(&rep('0', 24)).unwrap().as_str(),
        rep('0', 24)
    );
    assert_eq!(
        CliDeviceId::new(&format!(" {DEVICE}\t")).unwrap().as_str(),
        DEVICE
    );
    let short = CliDeviceId::new(&DEVICE[..23]).unwrap_err();
    assert_eq!(
        (short.rule(), short.requirement()),
        (ValueRule::Malformed, "FR-AUTH-013, FR-AUTH-023")
    );
    assert_eq!(
        rule(CliDeviceId::new(&format!("{DEVICE}A"))),
        Some(ValueRule::TooLong)
    );
    for malformed in [
        "AbCdEfGhIjKlMnOpQrStUv0-",
        "AbCdEfGhIjKlMnOpQrStUv0_",
        "AbCdEfGhIj lMnOpQrStUv01",
        "GUI",
    ] {
        assert_eq!(
            rule(CliDeviceId::new(malformed)),
            Some(ValueRule::Malformed),
            "{malformed:?}"
        );
    }
    assert_eq!(rule(CliDeviceId::new("")), Some(ValueRule::Missing));
}

#[test]
fn fr_aud_005_device_id_is_gui_or_a_cli_device() {
    assert_eq!(DeviceId::new("GUI").unwrap(), DeviceId::Gui);
    assert_eq!(DeviceId::new(" GUI ").unwrap(), DeviceId::Gui);
    assert_eq!(DeviceId::Gui.as_str(), "GUI");
    assert_eq!(DeviceId::GUI, "GUI");
    let device = DeviceId::new(DEVICE).unwrap();
    assert_eq!(device, DeviceId::Device(CliDeviceId::new(DEVICE).unwrap()));
    assert_eq!(device.as_str(), DEVICE);
    for refused in ["gui", "Gui", "", "web"] {
        assert!(DeviceId::new(refused).is_err(), "{refused:?}");
    }
}

// ------------------------------------------------------------------------------------------
// Email
// ------------------------------------------------------------------------------------------

#[test]
fn fr_idn_022_email_accepts_whatwg_valid_addresses() {
    for valid in [
        "a@b",
        "user@localhost",
        "first.last+tag@example.co.uk",
        "x!#$%&'*+-/=?^_`{|}~@a-b.c",
        ".dot.@example.com",
        "a@0.9",
    ] {
        assert_eq!(Email::new(valid).unwrap().as_str(), valid, "{valid:?}");
    }
    assert_eq!(Email::new("  a@b.c\u{00A0}").unwrap().as_str(), "a@b.c");
}

#[test]
fn fr_idn_022_email_is_at_most_64_code_points() {
    let max = format!("{}@b.c", rep('a', 60));
    assert_eq!(max.chars().count(), 64);
    assert!(Email::new(&max).is_ok());
    let err = Email::new(&format!("a{max}")).unwrap_err();
    assert_eq!(
        (err.rule(), err.requirement()),
        (ValueRule::TooLong, "FR-IDN-022")
    );
    assert_eq!(rule(Email::new("")), Some(ValueRule::Missing));
}

#[test]
fn fr_idn_022_email_refuses_invalid_addresses() {
    for malformed in [
        "plain", "@b.c", "a@", "a@b@c", "a b@c", "é@b.c", "a@é.c", "a@-b.c", "a@b-.c", "a@b..c",
        "a@.b", "a@b.", "a@b_c", "a(b)@c", "\"a\"@b",
    ] {
        let err = Email::new(malformed).unwrap_err();
        assert_eq!(err.rule(), ValueRule::Malformed, "{malformed:?}");
        assert_eq!(
            (err.value_type(), err.requirement()),
            ("Email", "FR-IDN-022")
        );
    }
}

// ------------------------------------------------------------------------------------------
// IdpSubject (DM1)
// ------------------------------------------------------------------------------------------

#[test]
fn dm1_idp_subject_accepts_1_to_255_printable_ascii() {
    let printable: String = (0x21_u8..=0x7E).map(char::from).collect();
    for valid in [
        "a",
        "~",
        "!",
        "a b",
        "248289761001",
        "auth0|5f7c8ec7",
        printable.as_str(),
    ] {
        assert_eq!(IdpSubject::new(valid).unwrap().as_str(), valid, "{valid:?}");
    }
    assert_eq!(
        IdpSubject::new(&rep('x', 255)).unwrap().as_str(),
        rep('x', 255)
    );
    let err = IdpSubject::new(&rep('x', 256)).unwrap_err();
    assert_eq!(
        (err.rule(), err.requirement()),
        (ValueRule::TooLong, "FR-IDN-001, FR-IDN-003, DM1")
    );
}

#[test]
fn dm1_idp_subject_is_case_sensitive() {
    assert_ne!(
        IdpSubject::new("Abc").unwrap(),
        IdpSubject::new("abc").unwrap()
    );
}

#[test]
fn dm1_idp_subject_empty_is_missing() {
    let err = IdpSubject::new("").unwrap_err();
    assert_eq!((err.rule(), err.requirement()), (ValueRule::Missing, "DM1"));
}

#[test]
fn dm1_idp_subject_is_not_trimmed_and_refuses_edge_spaces() {
    for malformed in [" ", " a", "a ", " a ", "   "] {
        let err = IdpSubject::new(malformed).unwrap_err();
        assert_eq!(err.rule(), ValueRule::Malformed, "{malformed:?}");
        assert_eq!(err.requirement(), "FR-IDN-001, FR-IDN-003, DM1");
    }
}

#[test]
fn dm1_idp_subject_refuses_control_and_non_ascii_characters() {
    for malformed in [
        "a\tb",
        "a\nb",
        "\u{0}",
        "a\u{1F}",
        "a\u{7F}",
        "é",
        "a\u{00A0}",
        "\u{00A0}a",
        "😀",
    ] {
        assert_eq!(
            rule(IdpSubject::new(malformed)),
            Some(ValueRule::Malformed),
            "{malformed:?}"
        );
    }
    // A 256-character value with a control character reports the character set.
    assert_eq!(
        rule(IdpSubject::new(&format!("{}\t", rep('x', 255)))),
        Some(ValueRule::Malformed)
    );
}

// ------------------------------------------------------------------------------------------
// Byte values
// ------------------------------------------------------------------------------------------

#[test]
fn fr_auth_001_byte_values_wrap_their_bytes() {
    let key: [u8; 16] = std::array::from_fn(|i| u8::try_from(i).unwrap());
    assert_eq!(PhotoKey::new(key).as_bytes(), &key);
    let hash: [u8; 32] = std::array::from_fn(|i| u8::try_from(255 - i).unwrap());
    assert_eq!(CredentialHash::new(hash).as_bytes(), &hash);
    assert_eq!(SessionIdHash::new(hash).as_bytes(), &hash);
    assert_ne!(SessionIdHash::new(hash), SessionIdHash::new([0; 32]));
}

// ------------------------------------------------------------------------------------------
// Credential (SE4), PkceChallenge and RedirectTarget (SE9)
// ------------------------------------------------------------------------------------------

/// A 43-character body using every class of the alphabet.
const BODY: &str = "AZaz09_-ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghi";

#[test]
fn se4_credentials_have_one_prefix_per_kind_and_43_url_safe_characters() {
    assert_eq!(BODY.len(), 43);
    for (prefix, kind) in [
        ("plnr_at_", CredentialKind::Access),
        ("plnr_rt_", CredentialKind::Refresh),
        ("plnr_st_", CredentialKind::Setup),
        ("plnr_ac_", CredentialKind::LoginCode),
    ] {
        let text = format!("{prefix}{BODY}");
        let credential = Credential::new(&text).unwrap();
        assert_eq!(
            (credential.kind(), credential.expose()),
            (kind, text.as_str())
        );
        assert_eq!(kind.prefix(), prefix);
        assert_eq!(
            Credential::new(&format!("\n{text} ")).unwrap().expose(),
            text
        );
        assert!(Credential::of_kind(&text, kind).is_ok());
        let other = CredentialKind::ALL
            .into_iter()
            .find(|k| *k != kind)
            .unwrap();
        let err = Credential::of_kind(&text, other).unwrap_err();
        assert_eq!(
            (err.rule(), err.requirement()),
            (ValueRule::Malformed, "SE4")
        );
    }
}

#[test]
fn se4_credentials_refuse_other_forms() {
    for malformed in [
        format!("plnr_at_{}", &BODY[..42]),
        format!("plnr_at_{BODY}A"),
        format!("PLNR_AT_{BODY}"),
        format!("plnr_{BODY}"),
        format!("plnr_xx_{BODY}"),
        BODY.to_owned(),
        format!("plnr_rt_{}+", &BODY[..42]),
        format!("plnr_rt_{}=", &BODY[..42]),
        format!("plnr_st_{}/", &BODY[..42]),
        format!("plnr_ac_{}é", &BODY[..41]),
        "plnr_at_".to_owned(),
    ] {
        let err = Credential::new(&malformed).unwrap_err();
        assert_eq!(err.rule(), ValueRule::Malformed, "{malformed:?}");
        assert_eq!(err.requirement(), "SE4");
    }
    let err = Credential::new("  ").unwrap_err();
    assert_eq!(
        (err.rule(), err.requirement()),
        (ValueRule::Missing, "FR-PLT-006")
    );
}

#[test]
fn se4_credential_debug_is_redacted() {
    let credential = Credential::new(&format!("plnr_rt_{BODY}")).unwrap();
    let debug = format!("{credential:?}");
    assert_eq!(debug, "Credential(Refresh, <redacted>)");
    assert!(!debug.contains(BODY));
}

#[test]
fn se9_pkce_challenge_is_43_url_safe_characters_untrimmed() {
    assert_eq!(PkceChallenge::new(BODY).unwrap().as_str(), BODY);
    for malformed in [
        &BODY[..42],
        &format!("{BODY}A"),
        &format!(" {}", &BODY[1..]),
        "a+b",
    ] {
        let err = PkceChallenge::new(malformed).unwrap_err();
        assert_eq!(
            (err.rule(), err.requirement()),
            (ValueRule::Malformed, "SE9")
        );
    }
    assert_eq!(
        PkceChallenge::new("").unwrap_err().rule(),
        ValueRule::Missing
    );
}

#[test]
fn se9_redirect_target_from_the_stored_port() {
    assert_eq!(
        RedirectTarget::from_port(None),
        Some(RedirectTarget::PastedCode)
    );
    assert_eq!(RedirectTarget::from_port(Some(0)), None);
    let loopback = RedirectTarget::from_port(Some(65_535)).unwrap();
    assert_eq!(loopback.port(), Some(65_535));
    assert_eq!(RedirectTarget::PastedCode.port(), None);
}

#[test]
fn value_error_display_names_type_rule_and_requirement() {
    assert_eq!(
        Title::new("").unwrap_err().to_string(),
        "Title is missing (FR-PLT-006)"
    );
    assert_eq!(
        TagName::new("A").unwrap_err().to_string(),
        "TagName is malformed (FR-TAG-012, FR-TAG-014)"
    );
    assert_eq!(
        Credential::new("plnr_").unwrap_err().to_string(),
        "Credential is malformed (SE4)"
    );
}

/// FR-AUTH-013, SE4, SE9: a device id is taken exactly as written; 43 characters of base64url.
#[test]
fn the_exact_forms_of_a_device_id_and_of_a_random_text() {
    let device = rep('a', CliDeviceId::LEN);
    assert_eq!(CliDeviceId::exact(&device).expect("exact").as_str(), device);
    for other in [
        format!(" {device}"),
        format!("{device} "),
        rep('a', 23),
        rep('a', 25),
        "GUI".to_owned(),
        String::new(),
    ] {
        assert_eq!(CliDeviceId::exact(&other), None, "{other:?}");
    }
    assert!(is_random_text(&format!("{}-_9", rep('a', 40))));
    for other in [
        rep('a', 42),
        rep('a', 44),
        format!("{}=", rep('a', 42)),
        String::new(),
    ] {
        assert!(!is_random_text(&other), "{other:?}");
    }
}
