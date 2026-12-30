"""Map behavioral requirements to native regression tests."""
import argparse
import json
from pathlib import Path
import re
import tomllib

ROOT=Path(__file__).resolve().parents[2]
DOC=ROOT/'docs/原生版回归对照.md'
EXTRA={
    'intent':('apps/engine/src/agent/intent.rs','fn exact_selection_table('),
    'providers':('apps/engine/src/agent/providers.rs','fn addresses('),
    'lanes':('apps/engine/src/task.rs','fn resource_lanes('),
    'actions':('apps/engine/src/agent/actions.rs','fn reject_expansion('),
    'guest':('tests/native/guest.sh','tang-video-cli'),
    'editor':('tests/native/editor.test.mjs','test('),
}
GROUPS={
    'desktop':'工作区、素材浏览、三种快剪对比、重剪和回收站',
    'panels':'设置、模型渠道切换、流式回答、打断和会话管理',
    'daily':'导入、项目、下载、任务、窗口和常用入口',
    'studio':'多轨、字幕、切分、关键帧、录音、混音和导出',
    'gestures':'真实拖放、修剪把手、快捷键、录音保护、冲突另存与退出保存',
    'reconnect':'编辑中断盘、同路径冒名盘、原盘接入和撤销',
    'screens':'多页面、明暗主题和界面截图',
    'storage-ui':'备份、恢复、失效重连和清理操作',
    'production-ui':'制作中心、锁定、替换、审批和交付',
    'automation':'图文检索、语音、镜头定位、确认创建粗剪和批量封面',
    'background':'十条必用素材、关窗重连、换段、旧审批拦截、停止与恢复',
    'upgrade-ui':'识别旧版工作区、取消导入、校验副本、无参数重启和从设置手动导入',
}
CASES={}
def register(numbers,tests,remark=''):
    for group in numbers.split():
        ends=list(map(int,group.split('-')))
        for n in range(ends[0],ends[-1]+1):
            assert n not in CASES
            CASES[n]=(tests.split(),remark)

register('1','decisions panels story','会话和工具改由 Rust 管理。停止对话与取消后台任务分开。')
register('2','providers health decisions')
register('3','guest guest_ui health','系统密钥环不可用时仅存于进程。旧工作区的凭据不能跨服务读取。')
register('4','intent decisions')
register('5','sites collection decisions')
register('6','intelligence automation decisions')
register('7','actions intent decisions')
register('8','catalog backup')
register('9','catalog space storage-ui')
register('10','backup upgrade','完整备份默认包含交付物。轻量备份可不带成片。')
register('11','integrity backup')
register('12','backup')
register('13-15','catalog')
register('16','coverage')
register('17','transfer sites','站点使用隔离回放。未访问个人账号。')
register('18','sites collection')
register('19','transfer')
register('20-22','transfer')
register('23','sites collection')
register('24','media')
register('25-28','frame_order timeline')
register('29-30','frame_order timeline')
register('31','offline intelligence automation')
register('32','boards','固定样例对比。真人评价另列。')
register('33','intelligence')
register('34-35 37-40','intent decisions')
register('36','health decisions')
register('41','media desktop')
register('42','media')
register('43','catalog')
register('44','connections production-ui background candidates visibility')
register('45-46','collection story')
register('47','crash collection background')
register('48','lanes')
register('49','story decisions production-ui candidates','本地协议服务回放两种模型渠道，调用真实的引擎工具。')
register('50','transfer connections')
register('51','collection story')
register('52-53','connections reconnect')
register('54','media integrity crash','完整的对比结果允许复用，不完整的结果失效。')
register('55-56','integrity')
register('57','recovery','数据库提交前失败时保留旧版。提交后按待保存记录恢复，阻止并发覆盖。')
register('58','integrity')
register('59','recovery','重启先核对修订和磁盘内容，再补齐本次写入。')
register('60-61','integrity reconnect')
register('62','connections')
register('63-64','transfer')
register('65','recovery backup')
register('66-68','intelligence automation')
register('69','upgrade upgrade-ui connections','格式 2、3 只读复制导入，保留旧目录和索引快照。')
register('70','runtime guest','校验离线包、取消、回退与自选工具。镜像使用固定清单，联网可达性另验。')
register('71','integrity backup')
register('72','connections guest')
register('73','upgrade intelligence','格式 2、3 可直接通过副本导入格式 4，核验素材和工程后再切换。')
register('74','intelligence')
register('75','recovery backup')
register('76','space','失效记录仍受工程或历史引用时直接阻止移除。')
register('77-78','catalog')
register('79','transfer')
register('80','catalog space media')
register('81','space','递归计量，不跟随链接。保留已经核验的分段缓存。')
register('82-85','catalog')
register('86','studio visibility')
register('87','studio timeline')
register('88-89','studio')
register('90','editor gestures')
register('91','backup recovery gestures')
register('92','studio media')
register('93','splits editor')
register('94','studio')
register('95-99','editor')
register('100-101','splits editor')
register('102-105','editor')
register('106','transfer','本机 HTTP 音视频分流，实际调用随包的 yt-dlp 和 FFmpeg 合并。')
register('107','runtime guest')
register('108','desktop daily backup media')
register('109','catalog media integrity reconnect')
register('110','sites transfer')
register('111','guide daily model_store')
register('112','model_store')
register('113','model_quality','加 --gpu 在支持 CUDA 的机器复测。参考样本不代表通用准确率。')
assert sorted(CASES)==list(range(1,114))

def ref(name):
    if name in GROUPS:
        path,needle='tests/native/desktop.py','def '+name.replace('-','_')+'('
    elif name in EXTRA:
        path,needle=EXTRA[name]
    else:
        path,needle=f'tests/native/{name}.py','def '
    data=(ROOT/path).read_text()
    assert needle in data,(name,needle)
    return f'[{name}](../{path})'

def generate():
    source=json.loads((ROOT/'tests/native/cases.json').read_text())
    assert len(source)==len(CASES) and all(source)
    rows=[
        '# 棠剪原生版回归对照',
        '',
        '下表列出业务要求及其原生版测试入口。多条要求可以由同一个端到端用例覆盖。编号用于查找行为，不代表测试执行次数。',
        '',
        '用 `npm run test:fast` 核对清单、Rust 单元测试与编辑器。完整命令见[构建与复测](原生版构建与复测.md)。',
        '',
        '## 桌面场景',
        '',
        '| 场景 | 操作范围 |',
        '| --- | --- |',
    ]
    for n,(group,meaning) in enumerate(GROUPS.items(),1):
        rows.append(f'| {n if n<=9 else "新增"} · {ref(group)} | {meaning} |')
    rows.extend(['','## 业务用例','','| 序号 | 行为要求 | 新版入口 | 变化及测试边界 |','| ---: | --- | --- | --- |'])
    for n,title in enumerate(source,1):
        tests,remark=CASES[n]
        title=title.replace('|','｜').replace('[','【').replace(']','】')
        entries=' · '.join(map(ref,tests))
        rows.append(f'| {n} | {title} | {entries} | {remark} |')
    rows.extend(['','本表由 `python3 tests/native/coverage.py --write` 生成。工具同时核对工作区、窗口、前端版本与协议清单。',''])
    return '\n'.join(rows)


def main():
    args=argparse.ArgumentParser()
    args.add_argument('--write',action='store_true')
    options=args.parse_args()
    version=tomllib.loads((ROOT/'Cargo.toml').read_text())['workspace']['package']['version']
    for f in ['package.json','package-lock.json','apps/desktop/tauri.conf.json']:
        assert version==json.loads((ROOT/f).read_text())['version'],f
    schema=(ROOT/'packages/core/native-contracts.ts').read_text()
    sizes=[len(re.findall(r"^  \| '",part.split('\nexport ')[0],re.M)) for part in schema.split(' =\n')[1:4]]
    assert sizes==[98,29,12],sizes
    md=generate()
    if options.write:DOC.write_text(md)
    assert DOC.read_text()==md,'回归清单已过期，请执行 python3 tests/native/coverage.py --write'
    print(json.dumps(dict(requirements=len(CASES),desktop=len(GROUPS),desktopMethods=sizes[0],service=sizes[1],tools=sizes[2],version=version)))


if __name__=='__main__':main()
