//! Verified Windows power subgroup, setting, scheme, and notification GUIDs.
//! See `docs/power-guids.md` for full documentation and verification commands.

use windows_sys::core::GUID;

use crate::error::{Result, WtlpError};

const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> GUID {
    GUID {
        data1: d1,
        data2: d2,
        data3: d3,
        data4: d4,
    }
}

pub fn guid_to_string(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7],
    )
}

pub fn parse_guid(s: &str) -> Result<GUID> {
    let trimmed = s.trim().trim_matches(|c| c == '{' || c == '}');
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 5 {
        return Err(WtlpError::InvalidGuid(s.to_string()));
    }
    let d1 = u32::from_str_radix(parts[0], 16)
        .map_err(|_| WtlpError::InvalidGuid(s.to_string()))?;
    let d2 = u16::from_str_radix(parts[1], 16)
        .map_err(|_| WtlpError::InvalidGuid(s.to_string()))?;
    let d3 = u16::from_str_radix(parts[2], 16)
        .map_err(|_| WtlpError::InvalidGuid(s.to_string()))?;
    if parts[3].len() != 4 || parts[4].len() != 12 {
        return Err(WtlpError::InvalidGuid(s.to_string()));
    }
    let mut d4 = [0u8; 8];
    d4[0] = u8::from_str_radix(&parts[3][0..2], 16)
        .map_err(|_| WtlpError::InvalidGuid(s.to_string()))?;
    d4[1] = u8::from_str_radix(&parts[3][2..4], 16)
        .map_err(|_| WtlpError::InvalidGuid(s.to_string()))?;
    for i in 0..6 {
        let start = i * 2;
        d4[2 + i] = u8::from_str_radix(&parts[4][start..start + 2], 16)
            .map_err(|_| WtlpError::InvalidGuid(s.to_string()))?;
    }
    Ok(GUID {
        data1: d1,
        data2: d2,
        data3: d3,
        data4: d4,
    })
}

pub fn guids_equal(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

// --- Stock Power Schemes ---

/// Balanced: 381b4222-f694-41f0-9685-ff5bb260df2e
pub const SCHEME_BALANCED: GUID = guid(
    0x381b4222,
    0xf694,
    0x41f0,
    [0x96, 0x85, 0xff, 0x5b, 0xb2, 0x60, 0xdf, 0x2e],
);

/// High Performance: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c
pub const SCHEME_HIGH_PERFORMANCE: GUID = guid(
    0x8c5e7fda,
    0xe8bf,
    0x4a96,
    [0x9a, 0x85, 0xa6, 0xe2, 0x3a, 0x8c, 0x63, 0x5c],
);

/// Power Saver: a1841308-3541-4fab-bc81-f71556f20b4a
pub const SCHEME_POWER_SAVER: GUID = guid(
    0xa1841308,
    0x3541,
    0x4fab,
    [0xbc, 0x81, 0xf7, 0x15, 0x56, 0xf2, 0x0b, 0x4a],
);

// --- Subgroups ---

/// SUB_PROCESSOR: 54533251-82be-4824-96c1-47b60b740d00
pub const SUB_PROCESSOR: GUID = guid(
    0x54533251,
    0x82be,
    0x4824,
    [0x96, 0xc1, 0x47, 0xb6, 0x0b, 0x74, 0x0d, 0x00],
);

/// SUB_PCIEXPRESS: 501a4d13-42af-4429-9fd1-a8218c268e20
pub const SUB_PCIEXPRESS: GUID = guid(
    0x501a4d13,
    0x42af,
    0x4429,
    [0x9f, 0xd1, 0xa8, 0x21, 0x8c, 0x26, 0x8e, 0x20],
);

/// SUB_USB: 2a737441-1930-4402-8d77-b2bebba308a3
pub const SUB_USB: GUID = guid(
    0x2a737441,
    0x1930,
    0x4402,
    [0x8d, 0x77, 0xb2, 0xbe, 0xbb, 0xa3, 0x08, 0xa3],
);

/// SUB_VIDEO: 7516b95f-f776-4464-8c53-06167f40cc99
pub const SUB_VIDEO: GUID = guid(
    0x7516b95f,
    0xf776,
    0x4464,
    [0x8c, 0x53, 0x06, 0x16, 0x7f, 0x40, 0xcc, 0x99],
);

/// SUB_SLEEP: 238c9fa8-0aad-41ed-83f4-97be242c8f20
pub const SUB_SLEEP: GUID = guid(
    0x238c9fa8,
    0x0aad,
    0x41ed,
    [0x83, 0xf4, 0x97, 0xbe, 0x24, 0x2c, 0x8f, 0x20],
);

/// Wireless Adapter Settings: 19cbb8fa-5279-450e-9fac-8a3d5fedd0c1
pub const SUB_WIRELESS: GUID = guid(
    0x19cbb8fa,
    0x5279,
    0x450e,
    [0x9f, 0xac, 0x8a, 0x3d, 0x5f, 0xed, 0xd0, 0xc1],
);

// --- Power Settings ---

/// PERFEPP (Processor Energy Performance Preference): 36687f9e-e3a5-4dbf-b1dc-15eb381c6863
pub const SETTING_PERFEPP: GUID = guid(
    0x36687f9e,
    0xe3a5,
    0x4dbf,
    [0xb1, 0xdc, 0x15, 0xeb, 0x38, 0x1c, 0x68, 0x63],
);

/// PROCTHROTTLEMIN: 893dee8e-2bef-41e0-89c6-b55d0929964c
pub const SETTING_PROCTHROTTLEMIN: GUID = guid(
    0x893dee8e,
    0x2bef,
    0x41e0,
    [0x89, 0xc6, 0xb5, 0x5d, 0x09, 0x29, 0x96, 0x4c],
);

/// PROCTHROTTLEMAX: bc5038f7-23e0-4960-96da-33abaf5935ec
pub const SETTING_PROCTHROTTLEMAX: GUID = guid(
    0xbc5038f7,
    0x23e0,
    0x4960,
    [0x96, 0xda, 0x33, 0xab, 0xaf, 0x59, 0x35, 0xec],
);

/// PERFBOOSTMODE: be337238-0d82-4146-a960-4f3749d470c7
pub const SETTING_PERFBOOSTMODE: GUID = guid(
    0xbe337238,
    0x0d82,
    0x4146,
    [0xa9, 0x60, 0x4f, 0x37, 0x49, 0xd4, 0x70, 0xc7],
);

/// System Cooling Policy: 94d3a615-a899-4ac5-ae2b-e4d8f634367f (0 = Passive, 1 = Active)
pub const SETTING_SYSTEM_COOLING_POLICY: GUID = guid(
    0x94d3a615,
    0xa899,
    0x4ac5,
    [0xae, 0x2b, 0xe4, 0xd8, 0xf6, 0x34, 0x36, 0x7f],
);

/// Neutral/Balanced Windows 11 Power Mode overlay GUID.
pub const OVERLAY_BALANCED: GUID = guid(0x0000_0000, 0x0000, 0x0000, [0; 8]);

/// PCIe ASPM: ee12f906-d277-404b-b6da-e5fa1a576df5
pub const SETTING_ASPM: GUID = guid(
    0xee12f906,
    0xd277,
    0x404b,
    [0xb6, 0xda, 0xe5, 0xfa, 0x1a, 0x57, 0x6d, 0xf5],
);

/// USB Selective Suspend: 48e6b7a6-50f5-4782-a5d4-53bb8f07e226
pub const SETTING_USB_SELECTIVE_SUSPEND: GUID = guid(
    0x48e6b7a6,
    0x50f5,
    0x4782,
    [0xa5, 0xd4, 0x53, 0xbb, 0x8f, 0x07, 0xe2, 0x26],
);

/// VIDEOIDLE (Turn off display after, seconds): 3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e
pub const SETTING_VIDEOIDLE: GUID = guid(
    0x3c0bc021,
    0xc8a8,
    0x4e07,
    [0xa9, 0x73, 0x6b, 0x14, 0xcb, 0xcb, 0x2b, 0x7e],
);

/// STANDBYIDLE (Sleep after, seconds): 29f6c1db-86da-48c5-9fdb-f2b67b1f44da
pub const SETTING_STANDBYIDLE: GUID = guid(
    0x29f6c1db,
    0x86da,
    0x48c5,
    [0x9f, 0xdb, 0xf2, 0xb6, 0x7b, 0x1f, 0x44, 0xda],
);

/// Wireless Adapter Power Saving Mode: 12bbebe6-58d6-4636-95bb-3217ef867c1a
pub const SETTING_WIFI_POWER_SAVING: GUID = guid(
    0x12bbebe6,
    0x58d6,
    0x4636,
    [0x95, 0xbb, 0x32, 0x17, 0xef, 0x86, 0x7c, 0x1a],
);

// --- Power Setting Notification GUIDs ---

/// GUID_ACDC_POWER_SOURCE: 5d3e9a59-e9d5-4b00-a6bd-ff34ff516548
pub const GUID_ACDC_POWER_SOURCE: GUID = guid(
    0x5d3e9a59,
    0xe9d5,
    0x4b00,
    [0xa6, 0xbd, 0xff, 0x34, 0xff, 0x51, 0x65, 0x48],
);

/// GUID_BATTERY_PERCENTAGE_REMAINING: a7ad8041-b45a-4cae-87a3-eecbb468a9e1
pub const GUID_BATTERY_PERCENTAGE_REMAINING: GUID = guid(
    0xa7ad8041,
    0xb45a,
    0x4cae,
    [0x87, 0xa3, 0xee, 0xcb, 0xb4, 0x68, 0xa9, 0xe1],
);

/// GUID_LIDSWITCH_STATE_CHANGE: ba3e0f4d-b817-4094-a2d1-d56379e6a0f3
pub const GUID_LIDSWITCH_STATE_CHANGE: GUID = guid(
    0xba3e0f4d,
    0xb817,
    0x4094,
    [0xa2, 0xd1, 0xd5, 0x63, 0x79, 0xe6, 0xa0, 0xf3],
);

/// Descriptor for a tunable Windows power setting.
#[derive(Clone, Copy)]
pub struct PowerSettingSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub subgroup: GUID,
    pub setting: GUID,
}

impl std::fmt::Debug for PowerSettingSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PowerSettingSpec")
            .field("key", &self.key)
            .field("label", &self.label)
            .field("subgroup", &guid_to_string(&self.subgroup))
            .field("setting", &guid_to_string(&self.setting))
            .finish()
    }
}

pub const MANAGED_SETTINGS: &[PowerSettingSpec] = &[
    PowerSettingSpec {
        key: "cpu_epp",
        label: "CPU EPP (PERFEPP)",
        subgroup: SUB_PROCESSOR,
        setting: SETTING_PERFEPP,
    },
    PowerSettingSpec {
        key: "cpu_min_percent",
        label: "CPU Min State (PROCTHROTTLEMIN)",
        subgroup: SUB_PROCESSOR,
        setting: SETTING_PROCTHROTTLEMIN,
    },
    PowerSettingSpec {
        key: "cpu_max_percent",
        label: "CPU Max State (PROCTHROTTLEMAX)",
        subgroup: SUB_PROCESSOR,
        setting: SETTING_PROCTHROTTLEMAX,
    },
    PowerSettingSpec {
        key: "turbo_boost_mode",
        label: "CPU Boost Mode (PERFBOOSTMODE)",
        subgroup: SUB_PROCESSOR,
        setting: SETTING_PERFBOOSTMODE,
    },
    PowerSettingSpec {
        key: "cooling_policy",
        label: "System Cooling Policy",
        subgroup: SUB_PROCESSOR,
        setting: SETTING_SYSTEM_COOLING_POLICY,
    },
    PowerSettingSpec {
        key: "pcie_aspm",
        label: "PCIe ASPM",
        subgroup: SUB_PCIEXPRESS,
        setting: SETTING_ASPM,
    },
    PowerSettingSpec {
        key: "usb_selective_suspend",
        label: "USB Selective Suspend",
        subgroup: SUB_USB,
        setting: SETTING_USB_SELECTIVE_SUSPEND,
    },
    PowerSettingSpec {
        key: "display_idle_seconds",
        label: "Display Idle Timeout (VIDEOIDLE)",
        subgroup: SUB_VIDEO,
        setting: SETTING_VIDEOIDLE,
    },
    PowerSettingSpec {
        key: "sleep_idle_seconds",
        label: "Sleep Idle Timeout (STANDBYIDLE)",
        subgroup: SUB_SLEEP,
        setting: SETTING_STANDBYIDLE,
    },
    PowerSettingSpec {
        key: "wifi_power_saving",
        label: "Wi-Fi Power Saving Mode",
        subgroup: SUB_WIRELESS,
        setting: SETTING_WIFI_POWER_SAVING,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_known_guids() {
        let cases = [
            (SCHEME_BALANCED, "381b4222-f694-41f0-9685-ff5bb260df2e"),
            (SUB_PROCESSOR, "54533251-82be-4824-96c1-47b60b740d00"),
            (SETTING_PERFEPP, "36687f9e-e3a5-4dbf-b1dc-15eb381c6863"),
            (
                SETTING_PROCTHROTTLEMIN,
                "893dee8e-2bef-41e0-89c6-b55d0929964c",
            ),
            (
                SETTING_PROCTHROTTLEMAX,
                "bc5038f7-23e0-4960-96da-33abaf5935ec",
            ),
            (
                SETTING_PERFBOOSTMODE,
                "be337238-0d82-4146-a960-4f3749d470c7",
            ),
            (SUB_PCIEXPRESS, "501a4d13-42af-4429-9fd1-a8218c268e20"),
            (SETTING_ASPM, "ee12f906-d277-404b-b6da-e5fa1a576df5"),
            (SUB_USB, "2a737441-1930-4402-8d77-b2bebba308a3"),
            (
                SETTING_USB_SELECTIVE_SUSPEND,
                "48e6b7a6-50f5-4782-a5d4-53bb8f07e226",
            ),
            (SUB_VIDEO, "7516b95f-f776-4464-8c53-06167f40cc99"),
            (SETTING_VIDEOIDLE, "3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e"),
            (SUB_SLEEP, "238c9fa8-0aad-41ed-83f4-97be242c8f20"),
            (SETTING_STANDBYIDLE, "29f6c1db-86da-48c5-9fdb-f2b67b1f44da"),
            (SUB_WIRELESS, "19cbb8fa-5279-450e-9fac-8a3d5fedd0c1"),
            (
                SETTING_WIFI_POWER_SAVING,
                "12bbebe6-58d6-4636-95bb-3217ef867c1a",
            ),
            (
                GUID_ACDC_POWER_SOURCE,
                "5d3e9a59-e9d5-4b00-a6bd-ff34ff516548",
            ),
            (
                GUID_BATTERY_PERCENTAGE_REMAINING,
                "a7ad8041-b45a-4cae-87a3-eecbb468a9e1",
            ),
            (
                GUID_LIDSWITCH_STATE_CHANGE,
                "ba3e0f4d-b817-4094-a2d1-d56379e6a0f3",
            ),
        ];

        for (g, expected) in cases {
            assert_eq!(guid_to_string(&g), expected);
            let parsed = parse_guid(expected).expect("valid guid");
            assert!(guids_equal(&g, &parsed));
        }
    }

    #[test]
    fn reject_invalid_guid() {
        assert!(parse_guid("not-a-guid").is_err());
        assert!(parse_guid("381b4222-f694-41f0-9685-zz5bb260df2e").is_err());
    }
}
