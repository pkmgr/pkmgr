import subprocess
import tempfile
import unittest
from pathlib import Path


PROJECT_ROOT = Path(__file__).resolve().parents[1]
CHECKER = PROJECT_ROOT / "scripts" / "check-windows-linkage.sh"


class WindowsLinkageTests(unittest.TestCase):
    def run_checker(self, dll_names):
        with tempfile.TemporaryDirectory() as temp_dir:
            temp_path = Path(temp_dir)
            binary = temp_path / "pkmgr.exe"
            objdump = temp_path / "llvm23-objdump"
            binary.touch()
            imports = "".join(f"  DLL Name: {name}\n" for name in dll_names)
            objdump.write_text(f"#!/bin/sh\nprintf '%s' '{imports}'\n")
            objdump.chmod(0o755)

            return subprocess.run(
                ["bash", str(CHECKER), str(binary), str(objdump)],
                check=False,
                capture_output=True,
                text=True,
            )

    def test_accepts_windows_system_dlls_and_api_forwarders(self):
        result = self.run_checker(
            [
                "KERNEL32.DLL",
                "bcryptprimitives.dll",
                "api-ms-win-crt-filesystem-l1-1-0.dll",
                "ext-ms-win-core-file-l1-1-0.dll",
            ]
        )

        self.assertEqual(result.returncode, 0, result.stderr)

    def test_rejects_mingw_runtime_dll(self):
        result = self.run_checker(["libgcc_s_seh-1.dll"])

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("libgcc_s_seh-1.dll", result.stderr)

    def test_rejects_binaries_without_dll_imports(self):
        result = self.run_checker([])

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("No Windows DLL imports found", result.stderr)


if __name__ == "__main__":
    unittest.main()
