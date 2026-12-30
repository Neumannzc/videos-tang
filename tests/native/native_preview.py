"""Exercise the embedded canvas and both audio paths on private test devices."""
from array import array
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time

from desktop import UI
from harness import Service, emit, ff, until
from patterns import film, folder, item, load
from studio_voice import Session
from visible import Screen


class Output:
    def __enter__(self):
        assert os.environ.get('TANG_TEST_PULSE') == '1'
        assert os.environ['PULSE_SERVER'].startswith('unix:/tmp/tang-sound-')
        self.peaks = []
        self.reader = subprocess.Popen([
            'parec', '-d', 'tang.monitor', '--raw', '--format=s16le', '--rate=48000',
            '--channels=2', '--latency-msec=30'], stdout=subprocess.PIPE)
        self.thread = threading.Thread(target=self.measure)
        self.thread.start()
        return self

    def measure(self):
        while packet := self.reader.stdout.read(9600):
            self.peaks.append(max(map(abs, array('h', packet))))

    def check(self, audible):
        # 250 ms of consecutive sound or silence, allowing for device latency.
        mark = len(self.peaks)
        until(lambda: len(self.peaks) >= mark + 5 and
              all((p > 100) == audible for p in self.peaks[-5:]), timeout=8)
        emit(audible=audible, peak=max(self.peaks[-5:]))

    def __exit__(self, *args):
        self.reader.terminate()
        self.reader.wait(timeout=4)
        self.thread.join()
        self.reader.stdout.close()


def check_frames(w, selector):
    r = w.js("""
        const r=query(arguments[0]).getBoundingClientRect()
        const width=Math.min(r.width,r.height*16/9), height=width*9/16
        return [r.x+(r.width-width)/2,r.y+(r.height-height)/2,width,height].map(Math.round)
    """, selector)
    screen = Screen()
    try:
        frames = []
        for _ in range(32):
            frames.append(screen.read(*r, False)[0])
            time.sleep(.033)
        emit(view=selector,distinct=len(set(frames)),first=frames[0],last=frames[-1])
        assert min(frames) >= 0 and len(set(frames)) >= 6 and frames == sorted(frames), frames
    finally:
        screen.close()


def run(d):
    with Service(d) as s:
        # Pair numbered frames with a continuous signal for the mute checks.
        src = d/'numbered.mp4'
        ff('-i',folder()/'long.mp4','-f','lavfi','-i','sine=frequency=220:sample_rate=48000',
           '-map','0:v','-map','1:a','-t','12','-c:v','copy','-c:a','aac',src)
        asset, = load(s, [src])
        f = film('监听检查')
        item(f, asset, length=12000)
        s('studio.create', dict(film=f))
    window = Session if os.getenv('TANG_PRIVATE_WAYLAND') == '1' else UI
    with window(d, d/'workspace', environment={'TANG_NATIVE_PREVIEW': '1'}) as w, Output() as out:
        w.ready()
        if w.x:
            w.size(1420, 920)  # Position the window at the framebuffer origin.
        assert w.js('return tang.nativePreview')
        w.dock('library')
        w.click('.open-asset')
        w.wait('query(".detail-media img")?.naturalWidth>0')
        assert not w.js('return !!document.querySelector(".detail-media video")')
        w.button('播放原片')
        w.wait('query(".detail-media canvas")?.width===640')
        out.check(True)
        check_frames(w, ".detail-media canvas")
        w.button('原片静音')
        out.check(False)
        w.button('恢复原声')
        out.check(True)
        w.button('暂停原片')
        out.check(False)
        w.label('原片进度', 2000)
        w.button('下一帧（→）')
        w.wait('query(".source-position").value==="2040"')
        w.button('上一帧（←）')
        w.wait('query(".source-position").value==="2000"')
        w.label('原片播放速度', 2)
        w.button('播放原片')
        out.check(True)
        at = int(w.value('原片进度'))
        time.sleep(.6)
        elapsed = int(w.value('原片进度')) - at
        assert 850 < elapsed < 1650, elapsed
        w.js("""
            const input=query('.source-position')
            const setter=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set
            for(const ms of [5400,2500,7400,1500,6000]){
                setter.call(input,ms)
                input.dispatchEvent(new Event('input',{bubbles:true}))
            }
        """)
        w.wait('Number(query(".source-position").value)>6300')
        out.check(True)
        w.button('返回素材库')
        out.check(False)
        w.dock('studio')
        w.see('.viewbox canvas')
        w.button('播放 空格')
        out.check(True)
        w.wait('Number(query(".monitor-range").value)>250')
        check_frames(w, '.viewbox>canvas')
        w.button('预览静音')
        out.check(False)
        w.button('恢复监听')
        out.check(True)
        w.button('暂停 空格')
        out.check(False)
        streams = json.loads(subprocess.check_output(['pactl','-f','json','list','sink-inputs']))
        assert all(s['properties'].get('application.name') != 'Tang Video' for s in streams)
        w.done()


if __name__ == '__main__':
    assert os.environ.get('TANG_PRIVATE_XVFB') == '1'
    with tempfile.TemporaryDirectory(prefix='tang-native-preview-') as d:
        run(Path(d))
