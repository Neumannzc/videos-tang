'use strict';
(() => {
  const local = location.protocol === 'file:';
  const origin = 'http://127.0.0.1:18766';
  const link = $('link'), folder = $('folder'), mode = $('mode');
  let key, job, poll, debounce, busy = false, online = false, revision = 0;

  function loadKey() {
    return new Promise((resolve, reject) => {
      const s = document.createElement('script');
      s.src = 'assets/local-key.js?' + Date.now();
      s.onload = () => { s.remove(); resolve(window.tangKey); };
      s.onerror = () => { s.remove(); reject(new Error('请启动下载器。')); };
      document.head.append(s);
    });
  }

  async function request(name, body, retry=true) {
    const headers = {'X-Tang-Client':local ? await (key ||= loadKey()) : 'web'};
    if (body) headers['Content-Type'] = 'application/json';
    const response = await fetch(origin + '/api/' + name, {
      method: body ? 'POST' : 'GET', headers, body:JSON.stringify(body),
      signal:AbortSignal.timeout(name === 'choose' ? 185000 : 10000)
    });
    if (response.status === 403 && local && retry) {
      key = null;
      return request(name, body, false);
    }
    const data = await response.json();
    if (!response.ok) {
      throw new Error(data.message || '操作未完成。');
    }
    return data;
  }

  function layout() {
    $('directory').hidden = folder.disabled = mode.checked;
    $('classification').hidden = $('topic').disabled = !mode.checked;
  }
  mode.onchange = layout;
  function inspect() {
    const version = ++revision;
    clearTimeout(debounce);
    $('clear').hidden = !link.value;
    $('library').hidden = true;
    mode.checked = false;
    layout();
    const hint = $('hint');
    hint.dataset.kind = '';
    hint.textContent = link.value.trim() ? '正在识别…' : '支持 B 站分 P 和抖音精选页链接。';
    if (!link.value.trim()) return;
    debounce = setTimeout(async () => {
      try {
        const info = await request('inspect', {link:link.value});
        if (version !== revision) return;
        hint.dataset.kind = 'ok';
        hint.textContent = [info.site, info.key, info.library ? '第 ' + info.page + ' P · 最高 1080p' : '',
          info.site === 'SoundCloud' ? '音频' : ''].filter(Boolean).join(' · ');
        $('library').hidden = !info.library;
      } catch (e) {
        if (version !== revision) return;
        hint.dataset.kind = 'error';
        hint.textContent = e.message;
      }
    }, 160);
  }
  link.oninput = inspect;
  $('clear').onclick = () => { link.value = ''; inspect(); link.focus(); };
  document.addEventListener('paste', e => {
    if (!online || busy || e.target.closest('input,textarea,[contenteditable]')) return;
    const text = e.clipboardData.getData('text/plain').trim();
    if (text) { e.preventDefault(); link.value = text; inspect(); link.focus(); }
  });
  $('choose').onclick = async () => {
    $('choose').disabled = true;
    try {
      const data = await request('choose', {});
      if (data.folder) folder.value = data.folder;
    } catch(e) { report(e); }
    finally { $('choose').disabled = false; }
  };
  $('open').onclick = () => request('open', {job}).catch(report);

  function render(state, pollStatus = true) {
    clearTimeout(poll);
    busy = state.status === 'running';
    $('fields').disabled = busy || !online;
    $('result').hidden = state.status === 'idle';
    $('result').dataset.kind = state.status;
    $('progress').hidden = !busy;
    $('open').hidden = !state.path;
    $('file').textContent = state.path || '';
    let message = state.message;
    if (busy) {
      message = [state.site, state.stage].filter(Boolean).join(' · ');
      $('progress').removeAttribute('value');
      if (state.stage === '下载中' && state.received) {
        message += ' · ' + bytes(state.received);
        if (state.total) {
          $('progress').value = state.received / state.total;
          message += ' / ' + bytes(state.total);
        }
      }
      if (pollStatus) poll = setTimeout(check, 900);
    } else if (state.path) {
      message = [state.status === 'existing' ? '文件已存在' : '已保存', state.site,
        state.width && state.width + ' × ' + state.height, state.size && bytes(state.size),
        state.warning].filter(Boolean).join(' · ');
    }
    $('message').textContent = message || '';
  }
  function offline() {
    online = false;
    key = null;
    $('fields').disabled = true;
    $('support').hidden = true;
    $('offline').hidden = false;
    clearTimeout(poll);
  }
  async function check() {
    try {
      const state = await request('status');
      if (job && job !== state.job) {
        job = null;
        render({status:'error', message:'下载任务已切换，请在原保存目录核对结果。'});
        return;
      }
      job = state.job;
      render(state);
    } catch { offline(); }
  }
  async function connect() {
    $('retry').disabled = true;
    try {
      const config = await request('config');
      online = true;
      $('offline').hidden = true;
      $('support').hidden = false;
      $('sites').textContent = config.sites.join('、');
      $('topics').replaceChildren(...(config.topics || []).map(t => new Option(t, t)));
      let last;
      try { last = localStorage.getItem('tang.download.folder'); } catch {}
      folder.value ||= last || config.folder;
      await check();
    } catch { offline(); }
    finally { $('retry').disabled = false; }
  }
  $('retry').onclick = connect;
  $('form').onsubmit = async e => {
    e.preventDefault();
    if (busy || !online) return;
    const data = {link:link.value, ...(mode.checked ? {topic:$('topic').value} : {folder:folder.value})};
    job = null;
    render({status:'running', stage:'正在提交'}, false);
    try {
      const state = await request('download', data);
      job = state.job;
      if (data.folder) {
        try { localStorage.setItem('tang.download.folder', data.folder); } catch {}
      }
      render(state);
    } catch (e) {
      render({status:'error', message:e.message});
      if (e instanceof TypeError) offline();
    }
  };
  connect();
})();
