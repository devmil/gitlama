"""Source contract for how GitLama appears in the Windows shell.

The checks run everywhere; the installed MSI on a Windows desktop remains the
acceptance test for the icons and for console windows.
"""

from pathlib import Path
import re
import unittest
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]
RUST = ROOT / "rust-core"
WIX = "{http://wixtoolset.org/schemas/v4/wxs}"
# Direct spawns that never run on Windows.
NOT_WINDOWS = {
    ("desktop/app/src/hooks.rs", "gsettings"),
}


def production_source(path: Path) -> str:
    """The file up to its first test module."""
    text = path.read_text(encoding="utf-8")
    marker = re.search(r"^#\[cfg\((all\()?test", text, re.MULTILINE)
    return text[: marker.start()] if marker else text


class WindowsShellTest(unittest.TestCase):
    def test_executable_is_a_gui_program(self):
        main = (RUST / "desktop/app/src/main.rs").read_text(encoding="utf-8")
        self.assertIn('#![cfg_attr(windows, windows_subsystem = "windows")]', main)

    def test_executable_embeds_the_icon_qt_loads_for_its_windows(self):
        build = (RUST / "desktop/app/build.rs").read_text(encoding="utf-8")
        # Qt's Windows platform plugin loads the window class icon by this name only.
        self.assertIn('IDI_ICON1 ICON "{icon}"', build)
        self.assertNotIn('1 ICON "{icon}"\n', build.replace("IDI_ICON1 ICON", ""))

    def test_installer_shortcut_and_uninstall_entry_have_the_icon(self):
        wix = ET.fromstring((ROOT / "packaging/windows/gitlama.wxs").read_bytes())
        icons = {icon.get("Id"): icon.get("SourceFile") for icon in wix.iter(f"{WIX}Icon")}
        self.assertEqual(1, len(icons))
        (icon_id, source), = icons.items()
        self.assertEqual("$(sys.SOURCEFILEDIR)app_icon.ico", source)
        shortcuts = list(wix.iter(f"{WIX}Shortcut"))
        self.assertTrue(shortcuts)
        for shortcut in shortcuts:
            # An advertised shortcut without an Icon shows a blank icon.
            self.assertEqual(icon_id, shortcut.get("Icon"), shortcut.get("Id"))
        arp = [p for p in wix.iter(f"{WIX}Property") if p.get("Id") == "ARPPRODUCTICON"]
        self.assertEqual([icon_id], [p.get("Value") for p in arp])

    def test_desktop_spawns_open_no_console_window(self):
        # Git runs through devmil-git, which adds CREATE_NO_WINDOW itself; every
        # other console tool the desktop app starts directly needs the helper.
        roots = [RUST / "src", *sorted((RUST / "desktop").glob("*/src"))]
        unhidden = []
        for root in roots:
            for path in sorted(root.rglob("*.rs")):
                relative = path.relative_to(RUST).as_posix()
                for line in production_source(path).splitlines():
                    if "Command::new(" not in line or "hide_console_window(" in line:
                        continue
                    if any(relative == file and tool in line for file, tool in NOT_WINDOWS):
                        continue
                    if re.search(r"let mut command = Command::new\(", line):
                        # Built first, configured below: checked by name.
                        if "hide_console_window(&mut command)" in production_source(path):
                            continue
                    unhidden.append(f"{relative}: {line.strip()}")
        self.assertEqual([], unhidden)


if __name__ == "__main__":
    unittest.main()
