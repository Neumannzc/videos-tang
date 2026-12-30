"""Isolated stdlib worker. Only names and digests from the embedded catalog
can reach the staging directory. Never extract archive-provided paths."""
import hashlib
import http.client
import json
import os
from pathlib import Path
import stat
import sys
import tarfile
import time
import urllib.request
import zipfile

CHUNK = 256 * 1024


def check(ok, message):
    if not ok:
        raise ValueError(message)


def regular(path, flags=os.O_RDONLY):
    fd = os.open(path, flags | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
    meta = os.fstat(fd)
    check(stat.S_ISREG(meta.st_mode) and (not flags or meta.st_nlink == 1), '拒绝特殊文件或链接')
    return os.fdopen(fd, 'wb' if flags else 'rb')


def valid(path, spec):
    with regular(path) as f:
        return (os.fstat(f.fileno()).st_size == spec['bytes'] and
                hashlib.file_digest(f, 'sha256').hexdigest() == spec['sha256'])


class Redirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        check(newurl.startswith('https://'), '下载重定向必须使用 HTTPS')
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def download(url, path, size, emit):
    offset = path.lstat().st_size if path.exists() else 0
    check(offset < size, '缓存异常')
    headers = {'Accept-Encoding': 'identity', 'User-Agent': 'TangVideo/1.4'}
    if offset:
        headers['Range'] = f'bytes={offset}-'
    request = urllib.request.Request(url, headers=headers)
    with urllib.request.build_opener(Redirect()).open(request, timeout=30) as r:
        check(r.status in (200, 206), '服务器未返回文件')
        if r.status == 206:
            check(r.headers.get('Content-Range') == f'bytes {offset}-{size-1}/{size}', '分段响应范围不匹配')
        else:
            offset = 0
        check(int(r.headers.get('Content-Length', size-offset)) == size-offset, '服务器文件大小不匹配')
        with regular(path, os.O_WRONLY | os.O_CREAT) as f:
            f.truncate(offset)
            f.seek(offset)
            emit(offset, True)
            while block := r.read1(CHUNK):
                offset += len(block)
                check(offset <= size, '文件超过清单长度')
                f.write(block)
                emit(offset, False)
            f.flush()
            os.fsync(f.fileno())
            check(offset == size, '下载中断，请继续任务')


def fetch(job, artifact, start, progress):
    path = Path(job['cache']) / (artifact['sha256'] + '.part')
    size = artifact['bytes']
    url = artifact.get('url', '')
    option = job['source']
    mirror = job['mirror']
    primary = url.replace('https://huggingface.co/', 'https://hf-mirror.com/')
    custom = mirror.rstrip('/') + '/' + job['id'] + '/' + (url.rsplit('/', 1)[-1] if url else artifact['mirrorFile'])
    if option == 'custom':
        urls = [custom]
    elif not url:
        check(bool(mirror) and option == 'auto', '此转换版需要自定义镜像或离线组件包')
        urls = [custom]
    elif option == 'mirror':
        urls = [primary]
    elif option == 'auto':
        urls = list(dict.fromkeys(([custom] if mirror else []) + [url, primary]))
    else:
        urls = [url]
    if path.exists() and path.lstat().st_size >= size:
        if valid(path, artifact):
            progress(start+size, '缓存', True)
            return path
        path.unlink()
    for attempt in range(2):
        for source in urls:
            try:
                host = urllib.parse.urlsplit(source).hostname
                progress(start + (path.lstat().st_size if path.exists() else 0), host, True)
                download(source, path, size, lambda n,force:progress(start+n, host, force))
                if not valid(path, artifact):
                    path.unlink()
                    raise ValueError('下载内容 SHA-256 校验失败')
                progress(start+size, host, True)
                return path
            except (OSError, ValueError, EOFError, http.client.HTTPException) as exc:
                error = str(exc)[:180]
        if attempt == 0:
            time.sleep(0.4)
    raise ValueError(error)


def convert(job, progress):
    # The upstream checkpoint is FP32. The two smaller variants are built
    # locally from this pinned input with an isolated, temporary toolchain.
    scratch = Path(job['target']).parent
    packages = scratch/'tools'
    packages.mkdir()
    start = 0
    for wheel in job['convert']['conversionTools']:
        path = fetch(job, wheel, start, progress)
        start += wheel['bytes']
        with regular(path) as stream:
            check(hashlib.file_digest(stream, 'sha256').hexdigest() == wheel['sha256'], '转换工具校验失败')
            stream.seek(0)
            # Only exact, catalog-pinned PyPI wheels; no pip or setup hooks.
            with zipfile.ZipFile(stream) as archive:
                archive.extractall(packages)
    inputs = {}
    for artifact in job['convert']['artifacts']:
        name = artifact['members']['']
        path = fetch(job, artifact, start, progress)
        start += artifact['bytes']
        inputs[name] = path
    print(json.dumps(dict(phase='本机转换精度', speed=0)), flush=True)
    sys.path.insert(0, str(packages))
    import onnxruntime
    onnxruntime.disable_telemetry_events()
    import onnx
    for name, path in inputs.items():
        out = Path(job['target'])/name
        if name == 'vocab.txt':
            out.write_bytes(path.read_bytes())
        elif job['item']['precision'] == 'FP16':
            from onnxruntime.transformers.float16 import convert_float_to_float16
            onnx.save(convert_float_to_float16(str(path), keep_io_types=True), str(out))
        else:
            from onnxruntime.quantization import QuantType, quantize_dynamic
            quantize_dynamic(str(path), str(out), per_channel=True,
                             weight_type=QuantType.QInt8, op_types_to_quantize=['MatMul', 'Gemm', 'Gather'])


def install(job):
    files = job['item']['files']
    target = Path(job['target'])
    pending = set(files)

    def write(name, stream):
        check(name in pending, '组件包含重复或未知文件')
        pending.remove(name)
        with (target/name).open('xb') as f:
            remaining = files[name]['bytes']
            while block := stream.read(CHUNK):
                remaining -= len(block)
                check(remaining >= 0, '组件超出预期大小')
                f.write(block)
            check(not remaining, '组件文件不完整')
            f.flush()
            os.fsync(f.fileno())

    def unpack(path, members, wheel=False):
        with regular(path) as src:
            if '' in members:
                write(members[''], src)
            elif wheel:
                with zipfile.ZipFile(src) as archive:
                    for key, name in members.items():
                        with archive.open(key) as stream:
                            write(name, stream)
            else:
                with tarfile.open(fileobj=src, mode='r|*') as archive:
                    wanted = dict(members)
                    for entry in archive:
                        if entry.name not in wanted:
                            continue
                        name = wanted.pop(entry.name)
                        check(entry.isfile() and entry.size == files[name]['bytes'], '组件成员无效')
                        with archive.extractfile(entry) as stream:
                            write(name, stream)
                        if not wanted:
                            break
                    check(not wanted, '组件清单不匹配')

    if job.get('path'):
        path = Path(job['path'])
        if path.suffix == '.tangmodel' and not path.is_dir():
            unpack(path, {name:name for name in files})
        elif path.suffix == '.bz2' and not path.is_dir():
            a, = job['item']['artifacts']
            check(valid(path, a), '组件包校验失败')
            unpack(path, a['members'])
        else:
            root = path if path.is_dir() else path.parent
            for name, spec in files.items():
                source = root/name
                if not source.is_file():
                    matches = [f for f in root.iterdir() if f.is_file() and f.stat().st_size == spec['bytes'] and valid(f,spec)]
                    check(len(matches)==1, '请在同一目录提供 '+name)
                    source = matches[0]
                with regular(source) as stream:
                    write(name, stream)
    else:
        last = 0
        baseline = None
        def progress(n, host, force):
            nonlocal last, baseline
            now = time.monotonic()
            if force or baseline is None or n < baseline[1]:
                baseline = (now, n)
            if force or now-last > .3:
                speed = int((n-baseline[1])/max(now-baseline[0], .001))
                print(json.dumps(dict(done=n, host=host, speed=speed)), flush=True)
                last = now
        if job.get('convert'):
            convert(job, progress)
            return
        offset = 0
        for artifact in job['item']['artifacts']:
            baseline = None
            path = fetch(job, artifact, offset, progress)
            unpack(path, artifact['members'], artifact.get('url', '').endswith('.whl'))
            offset += artifact['bytes']
    check(not pending, '缺少文件')


if __name__ == '__main__':
    try:
        install(json.load(sys.stdin))
    except Exception as error:
        sys.exit(str(error)[:300] or '组件格式错误')
