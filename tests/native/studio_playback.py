"""Read numbered frames from the private display, including during playback."""
import os
from pathlib import Path
import tempfile
import time

from desktop import UI, open_edit
from patterns import Service, emit, film, folder, item, load
from visible import Screen


def check_motion(w, screen, selector, play, pause, clock, paused):
    # Both views fit the 16:9 card inside a potentially taller or wider box.
    rect = w.js("""
        const r=query(arguments[0]).getBoundingClientRect()
        const width=Math.min(r.width,r.height*16/9),height=width*9/16
        return [Date.now(),...[r.x+(r.width-width)/2,r.y+(r.height-height)/2,width,height].map(Math.round)]
    """, selector)
    _, error = screen.latency(rect, paused, timeout=5000)
    assert not error, error
    w.button(play)
    # An idle virtual audio device can delay the clock. Check the picture
    # throughout startup as well, so a flash of frame zero cannot pass.
    frames = []
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline and len(frames) < 12:
        frame, pixels = screen.read(*rect[1:], False)
        assert frame >= paused - 1, (selector, frames, pixels)
        if not frames or frame != frames[-1]:
            frames.append(frame)
        time.sleep(.012)
    assert len(set(frames)) >= 8 and frames[-1] > paused, (selector, frames)
    w.wait(f'({clock}) > arguments[0]', paused*40 + 400, timeout=5)
    w.button(pause)
    emit(view=selector, paused=paused, playing=frames)


def run(d):
    with Service(d) as s:
        asset, = load(s, [folder()/'gop.mp4'])
        f = film('播放画面', 1280, 720)
        item(f, asset, length=12000)
        s('studio.create', dict(film=f))
    screen = Screen()
    try:
        with UI(d, d/'workspace') as w:
            open_edit(w)
            w.label('预览进度', 2000)
            w.wait('query(".viewbox>canvas").dataset.frame==="50"')
            timeline = ('.viewbox>canvas', '播放 空格', '暂停 空格', 'Number(query(".monitor-range").value)')
            check_motion(w, screen, *timeline, 50)
            w.wait('Number(query(".viewbox>canvas").dataset.frame)>50')
            paused = w.js('return Number(query(".viewbox>canvas").dataset.frame)')
            w.button('预览静音')
            check_motion(w, screen, *timeline, paused)
            w.click('.choose-range')
            w.label('素材定位滑块', 2000)
            check_motion(w, screen, '.source-range video', '播放素材', '暂停素材',
                         'query(".source-range video").currentTime*1000', 50)
            w.done()
    finally:
        screen.close()


if __name__ == '__main__':
    # The usual software-only UI environment masks GL sink failures.
    for key in ('LIBGL_ALWAYS_SOFTWARE', 'WEBKIT_DISABLE_DMABUF_RENDERER', 'WEBKIT_GST_DISABLE_GL_SINK'):
        os.environ.pop(key, None)
    with tempfile.TemporaryDirectory(prefix='tang-playback-') as td:
        run(Path(td))
