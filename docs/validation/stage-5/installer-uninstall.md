# Stage 5 installer and uninstall validation

Date: 2026-07-22

## NSIS identity bootstrap

- The custom template is based on the Tauri CLI 2.11.4 official `installer.nsi` source. The downloaded source SHA-256 was `20F4ECC730DEFB71F1342EAEAEC4021DF13BE3D843ABBA0EFFE88EA5835FA079` before the clashT bootstrap changes.
- The outer installer manifest is `asInvoker`. It extracts the fixed clashT desktop binary, reads the unelevated current token SID, verifies that the token is not elevated, and then launches the same installer with the `runas` verb while waiting for its exit code.
- The elevated child requires both the bootstrap marker and explicit SID, verifies that its token is elevated, and passes only the captured SID to `clasht-service.exe repair --registered-user-sid`.
- Directly elevated launch without the bootstrap fails. Bare service `install` and `repair` commands continue to fail before touching SCM.
- The uninstaller uses the same wait-and-propagate elevation pattern, so UAC cancellation and helper failures remain non-zero outcomes.

The release desktop bootstrap commands returned a bounded `S-1-...` user SID and `0` for the current unelevated token. The generated NSIS installer compiled successfully and its PE manifest contains `requestedExecutionLevel level="asInvoker"`.

## Ordered uninstall contract

The helper executes these steps in order:

1. Query and stop `clashTService`, waiting at most 20 seconds for `SERVICE_STOPPED`.
2. Load the bounded checksum-protected lease and remove only its still-matching managed network objects.
3. Delete the SCM service entry.
4. Remove only fixed ProgramData files and directories; reparse points, hard links, and unknown residual objects fail closed.

Unit tests inject failure at every step and prove that later destructive steps are not executed after an earlier failure. The service suite passed 65 tests and clippy with warnings denied.

## Built package evidence

Both unsigned packages were built from the locked assets. MSI ICE validation required running outside the workspace sandbox because ICE could not access the Windows Installer service from the sandbox session.

| Package                        |             Size | SHA-256                                                            |
| ------------------------------ | ---------------: | ------------------------------------------------------------------ |
| `clashT_0.1.0-1_x64-setup.exe` | 18,155,053 bytes | `7609739F04ED05B5E2D7CFCCFF3AB2098214BC947FF3994CD486A2B4B6F07C8D` |
| `clashT_0.1.0-1_x64_en-US.msi` | 25,862,144 bytes | `DFE40C60D48D39B051AF791E36FA8A3490304DA148B5BDFF8DDB5EAFA0572F44` |

WiX 3.14 `dark.exe` decompilation confirms the deferred install/uninstall actions, rollback and commit actions, hidden explicit `[UserSID]`, and their execute-sequence conditions are present in the emitted MSI.

## Remaining isolated-VM gates

- Execute interactive and silent NSIS/MSI install, repair, upgrade, and uninstall on clean Windows 10 and Windows 11 VMs.
- Cancel UAC and inject service stop, lease cleanup, SCM delete, and ProgramData removal failures; record exact installer exit codes and confirm no false success.
- Verify over-the-shoulder UAC registers the requesting standard-user SID rather than the administrator credential SID.
