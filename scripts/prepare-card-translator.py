"""Stage a private local offline runtime from an existing MLX venv on macOS.
Run with the same standalone Python 3.12 used to create the venv.
No downloads and no change to the original interpreter, venv or model.
"""
import os
import subprocess
import sys
from pathlib import Path

def clone(src, dst):
    subprocess.run(["/bin/cp", "-cR", str(src), str(dst)], check=True)

def stage(venv, target, snapshot):
    base = Path(sys.base_prefix)
    library = Path("lib") / ("python%d.%d" % sys.version_info[:2])
    site = venv / library / "site-packages"
    assert (site / "mlx_lm").is_dir() and (snapshot / "model.safetensors").is_file()
    os.umask(0o077)
    target.mkdir(parents=True, exist_ok=False)
    (target / "bin").mkdir()
    (target / library).mkdir(parents=True)
    clone(Path(sys.executable).resolve(), target / "bin/python3")
    for file in (base / "lib").glob("libpython*.dylib"):
        clone(file, target / "lib" / file.name)
    for item in (base / library).iterdir():
        if item.name not in {"site-packages", "__pycache__", "test", "idlelib", "ensurepip"}:
            clone(item, target / library / item.name)
    clone(site, target / library / "site-packages")
    (target / "model").mkdir()
    for file in snapshot.iterdir():
        if file.suffix in {".json", ".safetensors", ".txt"} and file.is_file():
            clone(file.resolve(), target / "model" / file.name)
    subprocess.run([str(target / "bin/python3"), "-I", "-B", "-c", "import mlx_lm; print(mlx_lm.__version__)"], check=True)

if __name__=="__main__":
    stage(*(Path(arg) for arg in sys.argv[1:]))

