use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    env,
    io::{self, Read, Write},
    os::unix::process::CommandExt,
    path::PathBuf,
    process::Command,
    thread,
    time::Duration,
};
use tang_protocol::{line, reply, send, Client, Request, MAX_REQUEST, METHODS};

const HELP: &str = concat!(
    "棠剪 ",
    env!("CARGO_PKG_VERSION"),
    " · Rust 视频工作区
  tang-video-cli -w <目录> [--init] [--events] [--operation <编号>] <命令> [JSON|-]
  tang-video-cli -w <旧版目录> upgrade_copy <副本父目录> [--with-chat]
  tang-video-cli -w <目录> serve [--socket /私有目录/tang.sock]
  tang-video-cli --connect <套接字> [--wait] <命令> [JSON|-]
不指定 --init 不会新建工作区。单次调用等待任务，--async 立即返回。
methods 列出制作命令，info 显示工作区，events 查询进度，shutdown 安全退出。
每个操作编号只能绑定一次请求。管道模式每行一个 JSON 对象。"
);

pub fn run() -> Result<()> {
    let mut chat = false;
    let mut args = env::args().skip(1);
    let mut pos = vec![];
    let (mut workspace, mut socket, mut connect, mut operation) = (None, None, None, None);
    let (mut wait, mut init, mut bili, mut events, mut background) =
        (false, false, false, false, false);
    while let Some(x) = args.next() {
        match x.as_str() {
            "--help" | "-h" | "help" => {
                println!("{HELP}");
                return Ok(());
            }
            "--version" => {
                println!("{}", tang_protocol::VERSION);
                return Ok(());
            }
            "--workspace" | "-w" => {
                workspace = Some(std::path::absolute(args.next().context("缺少工作区路径")?)?)
            }
            "--socket" => socket = Some(PathBuf::from(args.next().context("缺少套接字路径")?)),
            "--connect" => connect = Some(PathBuf::from(args.next().context("缺少套接字路径")?)),
            "--operation" => operation = Some(args.next().context("请指定操作编号")?),
            "--with-chat" => chat = true,
            "--init" => init = true,
            "--events" => events = true,
            "--wait" => wait = true,
            "--async" => background = true,
            "--bili" => bili = true,
            _ => {
                ensure!(!x.starts_with("--"), "未知参数 {x}");
                pos.push(x);
            }
        }
    }
    if pos.is_empty() {
        println!("{HELP}");
        return Ok(());
    }
    let method = pos.remove(0);
    ensure!(
        pos.len() <= 1
            && (method != "serve" || pos.is_empty())
            && (socket.is_none() || method == "serve"),
        "请检查命令参数"
    );
    ensure!(!(wait && background), "--wait 和 --async 不可并用");
    if method == "upgrade_copy" {
        ensure!(
            !init
                && !bili
                && !wait
                && !events
                && !background
                && operation.is_none()
                && connect.is_none(),
            "副本导入不能附带其他操作"
        );
        let src = workspace.context("请指定旧工作区")?;
        let folder = std::path::absolute(pos.pop().context("请指定副本父目录")?)?;
        let result = tang_protocol::upgrade_copy(&src, &folder, chat)?;
        return send(&mut io::stdout(), &reply(&Value::Null, Ok(result)));
    }
    ensure!(!chat, "--with-chat 仅用于副本导入");
    if let Some(s) = socket {
        let root = workspace.context("请指定工作区")?;
        ensure!(connect.is_none() && !background, "套接字参数冲突");
        let mut cmd = Command::new(env::current_exe()?.with_file_name("tangd"));
        cmd.arg("-w").arg(root).arg("--socket").arg(s);
        if init {
            cmd.arg("--init");
        }
        if bili {
            cmd.arg("--bili");
        }
        return Err(cmd.exec().into());
    }
    let client = if let Some(sock) = connect {
        ensure!(
            workspace.is_none() && !init && !bili && method != "serve",
            "连接时不能改变工作区"
        );
        Client::connect(&sock)?
    } else {
        wait = !background;
        let root = workspace.context("请使用 --workspace 指定工作区")?;
        ensure!(
            init || root.join(".tang-workspace/index.sqlite").is_file(),
            "未找到工作区，新建时请使用 --init"
        );
        Client::launch(&root, init, None)?
    };
    if bili {
        client.call("runtime.configure", json!({"action":"enable"}))?;
    }
    if events {
        let c = client.clone();
        let mut seq = c.call("info", json!({}))?["sequence"].as_u64().unwrap_or(0);
        thread::spawn(move || loop {
            let Ok(v) = c.call("events", json!({"after":seq})) else {
                return;
            };
            if let Some(rows) = v["events"].as_array() {
                for e in rows {
                    if send(&mut io::stderr(), e).is_err() {
                        return;
                    }
                }
            }
            seq = v["sequence"].as_u64().unwrap_or(seq);
            thread::sleep(Duration::from_millis(150));
        });
    }
    if method == "serve" {
        let mut first = client.call("info", json!({}))?;
        first["methods"] = json!(METHODS);
        send(&mut io::stdout(), &json!({"event":"ready","data":first}))?;
        let mut reader = io::stdin().lock();
        while let Some(buf) = line(&mut reader, MAX_REQUEST)? {
            if buf.iter().all(|b| b.is_ascii_whitespace()) {
                continue;
            }
            let response = match serde_json::from_slice::<Request>(&buf) {
                Ok(r) => client
                    .request(r)
                    .unwrap_or_else(|e| reply(&Value::Null, Err(e))),
                Err(_) => reply(&Value::Null, Err(anyhow::anyhow!("JSON 请求无效"))),
            };
            send(&mut io::stdout(), &response)?;
        }
        return Ok(());
    }
    let body = match pos.pop() {
        Some(k) if k == "-" => {
            let mut v = Vec::new();
            io::stdin()
                .take(MAX_REQUEST as u64 + 1)
                .read_to_end(&mut v)?;
            v
        }
        Some(k) => k.into_bytes(),
        None => b"{}".to_vec(),
    };
    ensure!(body.len() <= MAX_REQUEST, "参数超过 2 MiB");
    let mut r = Request::new(
        &method,
        serde_json::from_slice(&body).context("JSON 参数无效")?,
    );
    r.wait = wait;
    r.operation = operation;
    let response = client.request(r)?;
    let mut out = io::stdout().lock();
    send(&mut out, &response)?;
    out.flush()?;
    if response["ok"] != true {
        std::process::exit(1)
    }
    Ok(())
}
