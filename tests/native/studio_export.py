"""Check the revision actually submitted by the editor and project grid."""
from pathlib import Path
import tempfile

from desktop import UI, emit, job, open_edit, root, saved, seed
from harness import until


def run(d):
    (red, blue), f = seed(d, 2, True)
    with UI(d, root(d)) as w:
        open_edit(w)

        def renders():
            return [j for j in w.api('snapshot')['lib']['jobs'] if j['kind'] == 'render']

        def reject():
            w.button('加入导出队列', '.output-panel')
            w.wait('query(".toast")?.innerText.includes("工程版本已变化")', timeout=6)
            assert not renders()
            w.button('取消', '.output-panel')
            w.click('.toast')
            w.gone('.toast')

        # A local checkpoint advances the saved revision independently of
        # the in-memory undo snapshot. Then a second writer changes the shot.
        w.button('保存历史版本 Ctrl+S')
        doc = saved(w, f['id'], f['revision'] + 1)
        w.button('导出', '.studio-frame')
        w.see('.output-panel')
        assert doc['items'][0]['asset'] == red['id']
        doc['items'][0].update(asset=blue['id'], sha=blue['sha'], name=blue['title'])
        latest = w.api('studio.save', dict(film=doc, checkpoint=True))
        reject()
        w.dismiss('studio')

        # The grid refreshes while the dialog is open. The selection and
        # revisions must remain those of the original two cards.
        w.api('studio.copy', dict(id=f['id'], name='同时导出'))
        w.dock('projects')
        w.click('[aria-label="选择工程 同时导出"]')
        w.click('[aria-label="选择工程 剪辑测试"]')
        w.button('批量导出 · 2')
        w.see('.output-panel')
        doc = w.api('studio.open', dict(id=f['id']))
        assert doc['revision'] == latest['revision']
        doc['name'] = '已修改的工程'
        latest = w.api('studio.save', dict(film=doc, checkpoint=True))
        w.see('[aria-label="选择工程 已修改的工程"]')
        reject()
        w.dismiss('projects')

        # The latest version, explicitly reopened and saved, can be exported.
        w.dock('studio')
        saved(w, f['id'], latest['revision'])
        w.button('保存历史版本 Ctrl+S')
        revision = latest['revision'] + 1
        saved(w, f['id'], revision)
        w.button('导出', '.studio-frame')
        w.label('编码设备', 'cpu')
        w.button('加入导出队列', '.output-panel')
        request, = until(renders, timeout=10)
        result = job(w, request['id'])
        assert result['state'] == 'done' and f'版本 {revision}' in result['message'], result
        w.done()
        emit(case='export-revision', staleRejected=True, batchRejected=True, exported=revision)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='tang-export-revision-') as folder:
        run(Path(folder))
