use crate::{
    common::*,
    process::{capture, isolated},
};
use std::collections::BTreeSet;

fn devices() -> Vec<V> {
    let mut cmd = isolated("/usr/bin/nvidia-smi");
    cmd.args(["--query-gpu=index,uuid,name,memory.total,memory.free,display_active,driver_version,compute_cap","--format=csv,noheader,nounits"]);
    let out = capture(&mut cmd, &[], &Cancel::new(), 5, 65536).unwrap_or_default();
    String::from_utf8_lossy(&out)
        .lines()
        .filter_map(parse_device)
        .collect()
}
fn parse_device(line: &str) -> Option<V> {
    let f = line.split(',').map(str::trim).collect::<Vec<_>>();
    if f.len() != 8 || !f[1].starts_with("GPU-") {
        return None;
    }
    Some(
        json!({"index":f[0].parse::<usize>().ok()?,"uuid":f[1],"name":f[2],
      "total":f[3].parse::<u64>().ok()?*1048576,"free":f[4].parse::<u64>().ok()?*1048576,
      "display":f[5]=="Enabled","driver":f[6],"compute":f[7].parse::<f64>().ok()?}),
    )
}
pub fn supported(g: &V) -> bool {
    static REQUIREMENTS: std::sync::OnceLock<V> = std::sync::OnceLock::new();
    let req =
        REQUIREMENTS.get_or_init(|| serde_json::from_str::<V>(super::SPEC).unwrap()["cuda"].take());
    g.f("compute", 0.) >= req.f("minCompute", 0.)
        && g.s("driver")
            .split('.')
            .next()
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|v| i64::from(v) >= req.n("minDriver", 0))
}
pub fn select<'a>(devices: &'a [V], pref: &str) -> Option<&'a V> {
    match pref {
        "cpu" => None,
        "auto" => devices
            .iter()
            .filter(|d| supported(d))
            .min_by_key(|d| (d.b("display"), -d.n("free", 0), d.n("index", 0))),
        _ => devices.iter().find(|d| d["uuid"] == pref && supported(d)),
    }
}
pub fn detect(root: &Path, pref: &str) -> Result<V> {
    let data = fs::read_to_string("/proc/cpuinfo")?;
    let mut cores = BTreeSet::new();
    let mut cpu = "";
    let mut threads = 0;
    for block in data.split("\n\n") {
        let field = |key: &str| {
            block
                .lines()
                .filter_map(|l| l.split_once(':'))
                .find_map(|(k, v)| (k.trim() == key).then(|| v.trim()))
        };
        if field("processor").is_none() {
            continue;
        }
        threads += 1;
        cpu = field("model name").unwrap_or(cpu);
        if let Some(id) = field("core id") {
            cores.insert((field("physical id"), id));
        }
    }
    let mem = fs::read_to_string("/proc/meminfo")?;
    let amount = |name: &str| {
        mem.lines()
            .find_map(|l| {
                l.strip_prefix(name)?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
            .unwrap_or(0)
            * 1024
    };
    let path = std::ffi::CString::new(root.as_os_str().as_encoded_bytes())?;
    let mut disk = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    ensure!(
        unsafe { libc::statvfs(path.as_ptr(), disk.as_mut_ptr()) } == 0,
        "无法读取模型磁盘"
    );
    let disk = unsafe { disk.assume_init() };
    let gpus = devices();
    let selected = select(&gpus, pref);
    Ok(json!({"cpu":cpu,"cores":cores.len(),"threads":threads,
        "memory":{"total":amount("MemTotal:"),"free":amount("MemAvailable:")},
        "disk":{"total":disk.f_blocks*disk.f_frsize,"free":free(root)},
        "gpus":gpus,"device":pref,"selected":selected,"driver":Path::new("/proc/driver/nvidia/version").is_file()}))
}

pub fn fit(hw: &V, item: &V, needed: i64, cuda: bool) -> (&'static str, &'static str) {
    let ram = item.n("ram", 0) * 1048576;
    let gpu = &hw["selected"];
    if item["verified"] != true {
        return ("unsupported", "尚未完成适配验证");
    }
    if needed > hw["disk"].n("free", 0) {
        return ("unsupported", "模型目录磁盘空间不足");
    }
    if hw["memory"].n("total", 0) < ram {
        return ("unsupported", "物理内存低于最低需求");
    }
    if item["kind"] == "runtime" && item["vram"] != 0 && !hw.arr("gpus").iter().any(supported) {
        return ("unsupported", "未检测到兼容的 NVIDIA 驱动和显卡");
    }
    if hw["memory"].n("free", 0) < ram {
        return ("tight", "可用内存偏低，建议先关闭其他程序");
    }
    if item["vram"] != 0 && !gpu.is_null() && (cuda || item["kind"] == "runtime") {
        if gpu.n("free", 0) < item.n("vram", 0) * 1048576 {
            return ("tight", "显存偏低，将回退 CPU");
        }
        return ("recommended", "显存和可用内存充足");
    }
    if item["precision"] == "FP16" {
        return ("runnable", "CPU 可运行，建议安装 CUDA 环境并选择显卡");
    }
    if hw["memory"].n("free", 0) < ram * 2 || hw.n("threads", 0) < 4 {
        return ("runnable", "满足 CPU 运行要求");
    }
    if item["precision"] == "FP32" {
        return ("runnable", "全精度计算开销较大，可用 CPU 推理");
    }
    ("recommended", "CPU 资源充足，无需独立显卡")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn low_vram_reports_cpu_fallback() {
        let hw = json!({"threads":8,"selected":{"free":1024},"memory":{"total":8589934592_i64,"free":4294967296_i64}});
        let catalog: V = serde_json::from_str(super::super::SPEC).unwrap();
        assert_eq!(fit(&hw, &catalog["clip-fp16"], 0, true).0, "tight");
        assert_eq!(fit(&hw, &catalog["cpu"], 0, true).0, "recommended");
    }
    #[test]
    fn prefer_headless_and_honor_uuid() {
        let devices = [
            "1,GPU-b,desktop,4096,3300,Enabled,620.1,7.5",
            "0,GPU-a,idle,4096,3000,Disabled,620.1,7.5",
        ]
        .map(|l| parse_device(l).unwrap());
        assert_eq!(select(&devices, "auto").unwrap()["index"], 0);
        assert_eq!(select(&devices, "GPU-b").unwrap()["index"], 1);
        assert!(select(&devices, "cpu").is_none());
        assert!(select(&devices, "GPU-missing").is_none());
    }
}
