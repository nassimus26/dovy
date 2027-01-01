# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Tests of aab-check.py with bundles and APKs laid out here: real ELF files
built by cc (16 KiB and 4 KiB pages), a bundle signed by jarsigner with a
key keytool makes, and the mistakes the checker must catch.

    python3 -m unittest products/ui/shell-android/hostcheck/test_aab_check.py
"""

import importlib.util
import os
import shutil
import subprocess
import tempfile
import unittest
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("aab_check", os.path.join(HERE, "..", "aab-check.py"))
aab_check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(aab_check)


def have(*tools):
    return all(shutil.which(t) for t in tools)


@unittest.skipUnless(have("cc", "keytool", "jarsigner"), "needs cc, keytool and jarsigner")
class AabCheckTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        src = os.path.join(self.dir, "a.c")
        with open(src, "w") as f:
            f.write("int add(int a, int b) { return a + b; }\n")
        self.lib16 = self.cc(src, "16", "-Wl,-z,max-page-size=16384")
        self.lib4 = self.cc(src, "4", "-Wl,-z,max-page-size=4096")
        with open(self.lib16, "rb") as f:
            data = bytearray(f.read())
        # The same library marked for arm64 (e_machine), enough for the checker.
        data[18:20] = (0xB7).to_bytes(2, "little")
        self.arm16 = bytes(data)
        self.keystore = os.path.join(self.dir, "upload.jks")
        subprocess.run(["keytool", "-genkeypair", "-keystore", self.keystore, "-storepass", "secret1",
                        "-keypass", "secret1", "-alias", "upload", "-keyalg", "RSA", "-keysize", "2048",
                        "-validity", "1000", "-dname", "CN=Upload"], check=True, capture_output=True)

    def tearDown(self):
        shutil.rmtree(self.dir)

    def cc(self, src, tag, flag):
        out = os.path.join(self.dir, f"lib{tag}.so")
        subprocess.run(["cc", "-shared", "-fPIC", flag, "-o", out, src], check=True)
        return out

    def read(self, path):
        with open(path, "rb") as f:
            return f.read()

    def bundle(self, name="app.aab", libs=None, skip=(), sign=True):
        path = os.path.join(self.dir, name)
        x64 = self.read(self.lib16)
        libs = libs if libs is not None else {
            "base/lib/x86_64/libmain.so": x64, "base/lib/x86_64/libdovyjni.so": x64,
            "base/lib/arm64-v8a/libmain.so": self.arm16, "base/lib/arm64-v8a/libdovyjni.so": self.arm16}
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
            for n, data in [("BundleConfig.pb", b"\x0a\x00"), ("base/manifest/AndroidManifest.xml", b"\x0a"),
                            ("base/resources.pb", b"\x0a"), ("base/dex/classes.dex", b"dex\n035\x00")] + list(libs.items()):
                if n not in skip:
                    z.writestr(n, data)
        if sign:
            subprocess.run(["jarsigner", "-keystore", self.keystore, "-storepass", "secret1", path, "upload"],
                           check=True, capture_output=True)
        return path

    def test_a_good_bundle_passes(self):
        problems, notes = aab_check.check(self.bundle(), ["arm64-v8a", "x86_64"])
        self.assertEqual(problems, [])
        self.assertEqual(len(notes), 4)

    def test_the_command_says_ok(self):
        r = subprocess.run(["python3", os.path.join(HERE, "..", "aab-check.py"), self.bundle(), "x86_64"],
                           capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("base/lib/x86_64/libmain.so", r.stdout)

    def test_4k_pages_are_refused(self):
        x4 = self.read(self.lib4)
        path = self.bundle(libs={"base/lib/x86_64/libmain.so": x4, "base/lib/x86_64/libdovyjni.so": x4})
        problems, _ = aab_check.check(path, ["x86_64"])
        self.assertTrue(any("not 16 KiB" in p for p in problems), problems)

    def test_the_wrong_machine_is_refused(self):
        x64 = self.read(self.lib16)
        path = self.bundle(libs={"base/lib/arm64-v8a/libmain.so": x64, "base/lib/arm64-v8a/libdovyjni.so": x64})
        problems, _ = aab_check.check(path, ["arm64-v8a"])
        self.assertTrue(any("not arm64-v8a" in p for p in problems), problems)

    def test_missing_pieces_are_named(self):
        x64 = self.read(self.lib16)
        path = self.bundle(libs={"base/lib/x86_64/libmain.so": x64}, skip=("base/resources.pb",), sign=False)
        problems, _ = aab_check.check(path, ["x86_64", "arm64-v8a"])
        text = "\n".join(problems)
        self.assertIn("libdovyjni.so", text)
        self.assertIn("no application library in base/lib/arm64-v8a/", text)
        self.assertIn("resources.pb", text)
        self.assertIn("no JAR signature", text)

    def test_an_apk_needs_aligned_libraries_and_a_signing_block(self):
        path = os.path.join(self.dir, "app.apk")
        x64 = self.read(self.lib16)
        with zipfile.ZipFile(path, "w") as z:
            z.writestr("AndroidManifest.xml", b"\x03\x00")
            z.writestr("classes.dex", b"dex\n035\x00")
            z.writestr(zipfile.ZipInfo("lib/x86_64/libmain.so"), x64)
            z.writestr(zipfile.ZipInfo("lib/x86_64/libdovyjni.so"), x64)
        problems, _ = aab_check.check(path, ["x86_64"])
        text = "\n".join(problems)
        self.assertIn("not on a 16 KiB boundary", text)
        self.assertIn("no APK signing block", text)


if __name__ == "__main__":
    unittest.main()
