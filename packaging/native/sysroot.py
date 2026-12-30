"""Relocate the extracted Ubuntu dev packages under .build/native (optional)."""
from pathlib import Path
import subprocess
base=Path(__file__).resolve().parents[2]/'.build/native'
sys=base/'sysroot'
for p in sorted((base/'debs').glob('*.deb')):
    subprocess.run(['dpkg-deb','-x',p,sys],check=True)
lib=sys/'usr/lib/x86_64-linux-gnu'
for link in lib.glob('*.so'):
    if link.is_symlink() and not link.exists():
        dest=Path('/usr/lib/x86_64-linux-gnu')/link.readlink().name
        if dest.is_file():
            link.unlink()
            link.symlink_to(dest)
for pc in [*lib.glob('pkgconfig/*.pc'),*sys.glob('usr/share/pkgconfig/*.pc')]:
    pc.write_text(pc.read_text().replace('prefix=/usr\n',f'prefix={sys}/usr\n'))
    if pc.name == 'libcurl.pc':
        # CI links Ubuntu's shared libcurl. Do not require headers of its
        # private compression, TLS and Kerberos libraries for a dynamic link.
        pc.write_text('\n'.join(line.replace('=/usr/', f'={sys}/usr/') for line in pc.read_text().splitlines()
                                if not line.startswith(('Requires.private:', 'Libs.private:', 'Cflags.private:'))) + '\n')
