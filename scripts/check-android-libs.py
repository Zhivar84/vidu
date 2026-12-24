"""Check the packaged ELF dependencies, not just the intermediate build."""
import re
import subprocess
import sys
import tempfile
import zipfile

with zipfile.ZipFile(sys.argv[1]) as archive, tempfile.NamedTemporaryFile() as temp:
    prefix = "base/lib/" if sys.argv[1].endswith(".aab") else "lib/"
    for abi in ("arm64-v8a", "armeabi-v7a", "x86_64"):
        folder = prefix + abi + "/"
        for lib in ("libvidu_ffi.so", "libmpv.so", "libvidu_jni.so"):
            assert folder + lib in archive.namelist(), folder + lib
        for path in archive.namelist():
            if not path.startswith(folder) or not path.endswith(".so"):
                continue
            temp.seek(0)
            temp.truncate()
            temp.write(archive.read(path))
            temp.flush()
            info = subprocess.check_output(["readelf", "-d", "-lW", temp.name], text=True)
            dependencies = re.findall(r"NEEDED.*?\[([^]]+)\]", info)
            assert all("/" not in name for name in dependencies), (path, dependencies)
            if path.endswith("/libvidu_jni.so"):
                assert "libvidu_ffi.so" in dependencies, dependencies
            if abi != "armeabi-v7a":
                loads = [int(line.split()[-1], 16) for line in info.splitlines()
                         if line.strip().startswith("LOAD ")]
                assert loads and min(loads) >= 16384, (path, loads)
            print("OK", path)
