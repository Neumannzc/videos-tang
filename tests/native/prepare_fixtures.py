"""Prepare only the pinned speech sample and an artificial guest video.

The regular test runner does not download files or need the legacy model tree.
"""
from pathlib import Path
import argparse
import hashlib
import json
import os
import subprocess
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
VOICE = ROOT/'.build/intelligence/zh.wav'
DIGEST = 'b77f1794fe374a0ba1ee1dc458bfaf9349496cbbfc32780c50ba3c5a7ad8e373'


def check(path, expected):
    if not path.is_file():
        return False
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest() == expected


def speech(fetch):
    if check(VOICE, DIGEST):
        return
    catalog = json.loads((ROOT/'packaging/native/models.json').read_text())
    spec, = catalog['sensevoice-int8']['artifacts']
    url, expected = spec['url'], spec['sha256']
    directory = url.split('/')[-1].removesuffix('.tar.bz2')
    archive = VOICE.parent/'speech.tar.bz2'
    archive.parent.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=archive.parent) as scratch:
        if not check(archive, expected):
            if not fetch or archive.exists():
                raise SystemExit(f'请检查 {archive}，缺少压缩包时可加 --fetch 下载。')
            part = Path(scratch)/'speech.part'
            subprocess.run(['curl', '--proto', '=https', '--fail', '--location', '--retry', '2',
                            url, '-o', part], check=True)
            if not check(part, expected):
                raise SystemExit('语音样本来源校验失败')
            part.replace(archive)
        sample = Path(scratch)/'zh.wav'
        with tarfile.open(archive, 'r:bz2') as src:
            sample.write_bytes(src.extractfile(directory+'/test_wavs/zh.wav').read())
        if not check(sample, DIGEST):
            raise SystemExit('语音样本校验失败')
        sample.replace(VOICE)


def movie():
    path = ROOT/'.build/vm/source.mp4'
    path.parent.mkdir(exist_ok=True, parents=True)
    if not path.exists():
        with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
            film = Path(tmp)/'source.mp4'
            subprocess.run([os.environ.get('TANG_FFMPEG','/usr/bin/ffmpeg'), '-nostdin', '-v', 'error',
                            '-f','lavfi','-i','testsrc2=size=640x360:rate=25',
                            '-f','lavfi','-i','sine=frequency=330:sample_rate=44100',
                            '-t','8','-c:v','libx264','-threads','2','-pix_fmt','yuv420p','-c:a','aac',film],check=True)
            film.replace(path)
    info = subprocess.check_output([os.environ.get('TANG_FFPROBE','/usr/bin/ffprobe'), '-v','error',
                                   '-select_streams','v:0','-show_entries','stream=width,height,duration,nb_frames',
                                   '-of','csv=p=0',path],text=True).strip()
    if info != '640,360,8.000000,200':
        raise SystemExit(f'客机测试视频规格不一致 {info}')


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--fetch', action='store_true')
    args=parser.parse_args()
    speech(args.fetch)
    movie()
    print('已核对中文测试样本和 8 秒虚拟机测试视频。')
