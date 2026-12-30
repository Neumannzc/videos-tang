"""Produce independent, catalog-verified .tangmodel archives from local files."""
import argparse
import hashlib
import json
from pathlib import Path
import tarfile
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CATALOG = json.loads((HERE/'models.json').read_text())


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def pack(name, source, dest):
    item = CATALOG[name]
    if not item['verified']:
        raise ValueError(f'尚未开放 {name}')
    dest.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        path = Path(tmp)/(name+'.tangmodel')
        with tarfile.open(path, 'w', format=tarfile.USTAR_FORMAT) as archive:
            for filename, spec in sorted(item['files'].items()):
                raw = source/name/filename
                if raw.is_symlink() or raw.stat().st_size != spec['bytes'] or digest(raw) != spec['sha256']:
                    raise ValueError(f'组件文件校验失败 {raw}')
                entry = tarfile.TarInfo(filename)
                entry.size = spec['bytes']
                entry.mode = 0o600
                with raw.open('rb') as f:
                    archive.addfile(entry, f)
        checksum = digest(path)
        path.replace(dest/path.name)
        print(name, checksum, flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--source', type=Path, default=ROOT/'.build/models/raw')
    parser.add_argument('--output', type=Path, default=ROOT/'.build/models/packages')
    parser.add_argument('ids', nargs='*')
    args = parser.parse_args()
    for name in args.ids or CATALOG:
        pack(name, args.source, args.output)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        checksum = Path(tmp)/'SHA256SUMS'
        checksum.write_text(''.join(f'{digest(f)}  {f.name}\n' for f in sorted(args.output.glob('*.tangmodel'))))
        checksum.replace(args.output/checksum.name)
