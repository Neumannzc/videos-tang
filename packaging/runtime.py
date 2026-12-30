"""Build a content-addressed offline kit. No system packages are installed."""
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / ".build"
DOWNLOAD = OUT / "download"
WHEELS = OUT / "wheels"
PY = Path(os.environ.get("TANG_PYTHON", Path.home() / ".local/share/uv/python/cpython-3.12.16-linux-x86_64-gnu"))
PYTHON = PY / "bin/python3.12"
PACK = ROOT / "packaging"
DEBS = {
    "ffmpeg": "15056a9a2e0c2e85a2b9dd141334a2f4585666fee60d0219017bac2e6f33b14c",
    "libavdevice62": "9ada042c097c737f8dc2cd5fd1b4609bcbcf11e272305d38f3f3b90b0b1a9397",
    "libsdl2-2.0-0": "816b2032649d7ba2b74c666a5a1e03ff8c41fc8b1be46db5dab45834a5233f8f",
    "libsdl2-classic": "207811ceab6ab784e6dd86de05ecea82c0860b99768c6526f0dc9937d9321a81",
}
BASE = set("aiohappyeyeballs aiohttp aiosignal attrs brotli certifi charset-normalizer frozenlist idna multidict mutagen propcache pycryptodomex requests typing-extensions urllib3 websockets yarl yt-dlp yt-dlp-ejs".split())
# The application never reads browser credentials, including during login refresh.
EXCLUDE = {"browser-cookie3", "jeepney", "lz4"}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(*args, **kw):
    subprocess.run(args, check=True, **kw)


def get_inputs(wheels):
    for d in (DOWNLOAD, WHEELS):
        d.mkdir(parents=True, exist_ok=True)
    if not PYTHON.is_file():
        sys.exit("请指定 TANG_PYTHON 为 uv 的可移植 CPython 3.12.16 根目录")
    for pkg, digest in DEBS.items():
        if not any(sha(p) == digest for p in DOWNLOAD.glob(pkg + "_*.deb")):
            run("apt-get", "download", pkg, cwd=DOWNLOAD)
    todo = []
    for name, meta in wheels.items():
        file = WHEELS / meta["filename"]
        if name == "qrcode-terminal":
            shutil.copyfile(PACK / "vendor" / file.name, file)
        if not file.exists() or sha(file) != meta["sha256"]:
            todo.append(f"{name}=={meta['version']} --hash=sha256:{meta['sha256']}")
    if todo:
        req = OUT / "fetch.txt"
        req.write_text("\n".join(todo) + "\n")
        run(PYTHON, "-I", "-m", "pip", "--isolated", "--disable-pip-version-check", "download",
            "-d", WHEELS, "--no-deps", "--only-binary=:all:", "--require-hashes", "-r", req,
            "-i", os.environ.get("TANG_PYPI", "https://mirrors.tuna.tsinghua.edu.cn/pypi/web/simple"))


def media(path, tmp):
    for pkg, digest in DEBS.items():
        deb = next((p for p in DOWNLOAD.glob(pkg + "_*.deb") if sha(p) == digest), None)
        if not deb:
            raise ValueError(f"{pkg} SHA-256 不匹配，请核对 Ubuntu 26.04 构建包")
        run("dpkg-deb", "-x", deb, tmp)
    for binary in ["ffmpeg", "ffprobe"]:
        shutil.copy2(tmp / "usr/bin" / binary, path / binary)
    libs = tmp / "usr/lib/x86_64-linux-gnu"
    (path / "lib").mkdir()
    for name in ("libavdevice.so.62", "libSDL2-2.0.so.0"):
        shutil.copy2(libs / name, path / "lib" / name)
    shutil.copytree(tmp / "usr/share/doc", path / "licenses", ignore_dangling_symlinks=True)
    run(path / "ffmpeg", "-hide_banner", "-version", stdout=subprocess.DEVNULL,
        env={"LD_LIBRARY_PATH": str(path / "lib")})


def python(path):
    (path / "bin").mkdir()
    shutil.copy2(PYTHON, path / "bin/python3.12")
    shutil.copytree(PY / "lib/python3.12", path / "lib/python3.12",
                    ignore=shutil.ignore_patterns("__pycache__", "direct_url.json", "*.pyc", "test", "tkinter", "idlelib",
                                                  "ensurepip", "turtledemo", "_tkinter.*", "config-3.12-*"))
    for name in ["libpython3.12.so.1.0", "libncursesw.so.6"]:
        shutil.copy2(PY / "lib" / name, path / "lib" / name)
    # uv writes the interpreter's installation prefix into sysconfig. Rebase
    # these strings on this process instead of leaking a build-machine path.
    for cfg in (path / "lib/python3.12").glob('_sysconfigdata*.py'):
        text = cfg.read_text().replace(str(PY.resolve()), '/__tang_private_python__')
        if str(Path.home()) in text:
            raise ValueError('sysconfig still contains a builder-specific path')
        cfg.write_text(text + """
import sys as _sys
build_time_vars = {key: value.replace('/__tang_private_python__', _sys.base_prefix)
                   if isinstance(value, str) else value for key, value in build_time_vars.items()}
""")
    run(path / "bin/python3.12", "-I", "-B", "-c",
        "import sys,ssl,pip,sqlite3;assert sys.version_info[:3]==(3,12,16)")


def package(path, wheellist):
    files = []
    for w in wheellist:
        file = WHEELS / w["filename"]
        if sha(file) != w["sha256"]:
            raise ValueError("校验失败 " + file.name)
        files.append(file)
    run(PYTHON, "-I", "-B", "-m", "pip", "--isolated", "--disable-pip-version-check", "--no-cache-dir", "install", "-q",
        "--no-index", "--no-deps", "--no-compile", "--target", path, *files)
    # Entry points embed the build interpreter path. The app invokes modules by name.
    shutil.rmtree(path / "bin", ignore_errors=True)
    for f in path.glob("*.dist-info/direct_url.json"):
        f.unlink()


def normalize(t):
    t.uid = t.gid = t.mtime = 0
    t.uname = t.gname = ""
    t.mode = 0o755 if t.isdir() or t.mode & 0o111 else 0o644
    return t


def main():
    constraints = dict(line.split("==") for line in (PACK / "ubuntu-constraints.txt").read_text().splitlines())
    wheels = json.loads((PACK / "wheels.json").read_text())
    wheels = {k: {**v, "version": constraints[k]} for k, v in wheels.items() if k not in EXCLUDE}
    get_inputs(wheels)
    index = {"os": "linux", "arch": "x64", "format": 1,
             "online": {k: wheels[k] for k in ("yt-dlp", "bilibili-cli")}, "items": {}}
    with tempfile.TemporaryDirectory(dir=OUT) as staging:
        tmp = Path(staging)
        kit = tmp / "runtime.tangkit"
        with kit.open("wb") as out:
            for name in ["python", "media", "base", "bili"]:
                dest = tmp / name
                dest.mkdir()
                if name == "python":
                    python(dest)
                elif name == "media":
                    media(dest, tmp / "deb")
                else:
                    package(dest, [w for k, w in wheels.items() if (k in BASE) == (name == "base")])
                for f in dest.rglob('*'):
                    if f.is_file() and str(Path.home()).encode() in f.read_bytes():
                        raise ValueError('Builder home found in ' + str(f.relative_to(tmp)))
                blob = tmp / f"{name}.tar.gz"
                with blob.open("wb") as f, gzip.GzipFile(filename="", mode="wb", fileobj=f, mtime=0, compresslevel=6) as gz:
                    with tarfile.open(mode="w", fileobj=gz) as t:
                        for p in sorted(dest.iterdir()):
                            t.add(p, arcname=p.name, filter=normalize)
                index["items"][name] = dict(offset=out.tell(), bytes=blob.stat().st_size,
                                             sha256=sha(blob), size=sum(p.stat().st_size for p in dest.rglob("*") if p.is_file()))
                out.write(blob.read_bytes())
                print(name, blob.stat().st_size, flush=True)
        index.update(sha256=sha(kit), size=kit.stat().st_size)
        kit.replace(OUT / "runtime.tangkit")
    (OUT / "runtime.json").write_text(json.dumps(index, indent=2) + "\n")
    print("runtime.tangkit", index["sha256"])


if __name__ == "__main__":
    main()
