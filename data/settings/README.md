# settings-map.json

`settings-map.json` is a mirror of `../../docs/settings-map.json` (kept byte-identical,
enforced by the `android_settings_map_has_169_well_formed_entries` test in
`crates/cyime-config/tests/config_tests.rs`).

It lists all 169 legacy Android SharedPreferences keys extracted from CyIME
(`SettingsPreferences.kt`, inline preference literals, and the public keys of
`FrostedGlassPreferences.kt`) and maps each one to its Linux `Config` field.

Each entry has:

| field | meaning |
| --- | --- |
| `old_key` | Android SharedPreferences key |
| `new_field` | dotted `Config` path, or `null` when unmapped |
| `status` | `kept`, `adapted`, `dropped_mobile_only`, or `legacy_unknown` |
| `type` | source value type |
| `default` | Android default value |
| `ui` | whether the setting appears in the Linux settings UI |
| `migration` | migration rule applied on import |
| `note` | rationale / caveat |

Status counts: 6 `kept`, 14 `adapted`, 94 `dropped_mobile_only`, 55 `legacy_unknown`.
Every non-null `new_field` must exist in `cyime_config::SettingsCatalog`.
