# Verified Windows Power Subgroup & Setting GUIDs

Every GUID used by `wtlp` is verified against Microsoft Learn documentation and Windows SDK `winnt.h` / `powercfg /q` output. Do **not** add unverified GUIDs.

## Power Schemes

| Name | GUID | Notes |
|---|---|---|
| Balanced (stock) | `381b4222-f694-41f0-9685-ff5bb260df2e` | Default Windows source scheme duplicated to create `wtlp Managed`. Never overwritten directly. |
| High Performance (stock) | `8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c` | Reference only. |
| Power Saver (stock) | `a1841308-3541-4fab-bc81-f71556f20b4a` | Reference only. |

## Power Subgroups & Settings

| Subgroup | Subgroup GUID | Alias | Setting | Setting GUID | Alias | Values |
|---|---|---|---|---|---|---|
| Processor power management | `54533251-82be-4824-96c1-47b60b740d00` | `SUB_PROCESSOR` | Energy Performance Preference (EPP) | `36687f9e-e3a5-4dbf-b1dc-15eb381c6863` | `PERFEPP` | `0` (max perf) – `100` (max savings) |
| Processor power management | `54533251-82be-4824-96c1-47b60b740d00` | `SUB_PROCESSOR` | Minimum processor state | `893dee8e-2bef-41e0-89c6-b55d0929964c` | `PROCTHROTTLEMIN` | `0`–`100` (%) |
| Processor power management | `54533251-82be-4824-96c1-47b60b740d00` | `SUB_PROCESSOR` | Maximum processor state | `bc5038f7-23e0-4960-96da-33abaf5935ec` | `PROCTHROTTLEMAX` | `0`–`100` (%) |
| Processor power management | `54533251-82be-4824-96c1-47b60b740d00` | `SUB_PROCESSOR` | Processor performance boost mode | `be337238-0d82-4146-a960-4f3749d470c7` | `PERFBOOSTMODE` | `0` Disabled, `1` Enabled, `2` Aggressive, `3` Efficient Enabled, `4` Efficient Aggressive, `5` Aggressive At Guaranteed, `6` Efficient Aggressive At Guaranteed |
| PCI Express | `501a4d13-42af-4429-9fd1-a8218c268e20` | `SUB_PCIEXPRESS` | Link State Power Management (ASPM) | `ee12f906-d277-404b-b6da-e5fa1a576df5` | `ASPM` | `0` Off, `1` Moderate, `2` Maximum |
| USB settings | `2a737441-1930-4402-8d77-b2bebba308a3` | `SUB_USB` | USB selective suspend setting | `48e6b7a6-50f5-4782-a5d4-53bb8f07e226` | — | `0` Disabled, `1` Enabled |
| Display | `7516b95f-f776-4464-8c53-06167f40cc99` | `SUB_VIDEO` | Turn off display after | `3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e` | `VIDEOIDLE` | Seconds (`0` = never) |
| Sleep | `238c9fa8-0aad-41ed-83f4-97be242c8f20` | `SUB_SLEEP` | Sleep after | `29f6c1db-86da-48c5-9fdb-f2b67b1f44da` | `STANDBYIDLE` | Seconds (`0` = never) |
| Wireless Adapter Settings | `19cbb8fa-5279-450e-9fac-8a3d5fedd0c1` | — | Power Saving Mode | `12bbebe6-58d6-4636-95bb-3217ef867c1a` | — | `0` Max Perf, `1` Low, `2` Medium, `3` Max Saving |

## Power Setting Notification GUIDs (`RegisterPowerSettingNotification`)

| Constant | GUID | Payload |
|---|---|---|
| `GUID_ACDC_POWER_SOURCE` | `5d3e9a59-e9d5-4b00-a6bd-ff34ff516548` | `u32` (`0` = AC, `1` = Battery/DC, `2` = Short-term/UPS) |
| `GUID_BATTERY_PERCENTAGE_REMAINING` | `a7ad8041-b45a-4cae-87a3-eecbb468a9e1` | `u32` (`0`–`100`) |
| `GUID_LIDSWITCH_STATE_CHANGE` | `ba3e0f4d-b817-4094-a2d1-d56379e6a0f3` | `u32` (`0` = closed, `1` = open) |

## Verification Command

On any target Windows 11 machine, verify active values directly with:

```powershell
powercfg /q SCHEME_CURRENT
powercfg /list
```
