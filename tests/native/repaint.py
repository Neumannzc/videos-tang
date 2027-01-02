"""Build and run the local GstBaseSink lock ordering regression."""
from harness import ROOT, isolated
from version_data import VERSION
from pathlib import Path
import subprocess
import tempfile

if __name__=='__main__':
    with tempfile.TemporaryDirectory(dir='/tmp',prefix='tang-repaint-') as tmp:
        folder=Path(tmp)
        flags=subprocess.check_output(['pkg-config','--cflags','--libs','gstreamer-base-1.0'],text=True)
        subprocess.run(['cc','-O2','-Wall','-Wextra','-Werror',f'-DTANG_VERSION="{VERSION}"',ROOT/'tests/native/repaint.c',
                        *flags.split(),'-o',folder/'check'],check=True)
        subprocess.run([folder/'check'],check=True,timeout=15,env={
            **isolated(folder),'G_DEBUG':'fatal-warnings','GST_PLUGIN_SYSTEM_PATH_1_0':'',
            'GST_REGISTRY':str(folder/'registry.bin'),
        })
