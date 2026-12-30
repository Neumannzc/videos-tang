//! The native decoder is loaded only inside a media worker. A request is
//! addressed by presentation timestamp, independent of the average frame rate.
use crate::{common::*, graphics::Layer};
use libloading::Library;
use std::{ffi::c_void, os::fd::AsRawFd};
type Open = unsafe extern "C" fn(i32) -> *mut c_void;
type ReadAt = unsafe extern "C" fn(*mut c_void, i64, *mut u8, i32, i32, i32, *mut i64) -> i32;
type Release = unsafe extern "C" fn(*mut c_void);
pub struct Reader {
    _lib: Library,
    handle: *mut c_void,
    read: ReadAt,
    release: Release,
    rotation: i32,
}
impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { (self.release)(self.handle) }
    }
}
impl Reader {
    pub fn open(library: &Path, path: &Path, rotation: i64) -> Result<Self> {
        let f = open_regular(path)?;
        ensure!(
            matches!(rotation, 0 | 90 | 180 | 270),
            "不支持非直角的旋转元数据"
        );
        unsafe {
            let lib = Library::new(library).context("无法加载按时间戳定位的解码组件")?;
            let open = *lib.get::<Open>(b"tang_reader_open")?;
            let read = *lib.get::<ReadAt>(b"tang_reader_at")?;
            let release = *lib.get::<Release>(b"tang_reader_free")?;
            let handle = open(f.as_raw_fd());
            ensure!(!handle.is_null(), "无法打开视频流");
            Ok(Self {
                _lib: lib,
                handle,
                read,
                release,
                rotation: rotation as i32,
            })
        }
    }
    pub fn step(&mut self, at: i64, direction: i64) -> Result<i64> {
        type Step = unsafe extern "C" fn(*mut c_void, i64, i32) -> i64;
        let ms = unsafe {
            let step = self._lib.get::<Step>(b"tang_reader_step")?;
            step(self.handle, at, direction as i32)
        };
        ensure!(ms >= 0, "无法定位相邻帧");
        Ok(ms)
    }
    pub fn sample(&mut self, at: f64, layer: &mut Layer) -> Result<i64> {
        ensure!(layer.w * layer.h * 4 == layer.pixels.len(), "帧缓冲区无效");
        let mut stamp = 0;
        let ok = unsafe {
            (self.read)(
                self.handle,
                (at * 1000. - 1e-6).ceil() as i64,
                layer.pixels.as_mut_ptr(),
                layer.w as i32,
                layer.h as i32,
                self.rotation,
                &mut stamp,
            )
        };
        ensure!(ok == 0, "无法解码指定位置");
        Ok(stamp)
    }
}

impl Reader {
    pub fn write_jpeg(&self, file: &File, image: &Layer) -> Result<()> {
        type Write = unsafe extern "C" fn(i32, *const u8, i32, i32) -> i32;
        ensure!(
            image.pixels.len() == image.w * image.h * 4,
            "预览画面大小异常"
        );
        unsafe {
            let save = self._lib.get::<Write>(b"tang_save_jpeg")?;
            ensure!(
                save(
                    file.as_raw_fd(),
                    image.pixels.as_ptr(),
                    image.w as i32,
                    image.h as i32
                ) == 0,
                "无法保存预览帧"
            );
        }
        Ok(())
    }
}
