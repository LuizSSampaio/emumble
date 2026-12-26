//! DXGI Desktop Duplication cursor shape capture and 3-format compositing.

#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dxgi::{
    DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTDUPL_POINTER_SHAPE_INFO,
    DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR, DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR,
    DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME, IDXGIOutputDuplication,
};

/// Cached DXGI hardware/software pointer shape and screen-relative position.
#[derive(Debug, Default)]
pub struct DxgiPointerState {
    shape_buf: Vec<u8>,
    width: u32,
    height: u32,
    pitch: u32,
    shape_type: i32,
    hot_x: i32,
    hot_y: i32,
    pos_x: i32,
    pos_y: i32,
    visible: bool,
    has_shape: bool,
}

impl DxgiPointerState {
    /// Updates cursor position and shape buffer from the latest `DXGI_OUTDUPL_FRAME_INFO`.
    #[cfg(target_os = "windows")]
    pub fn update_from_frame(
        &mut self,
        dupl: &IDXGIOutputDuplication,
        info: &DXGI_OUTDUPL_FRAME_INFO,
    ) {
        if info.LastMouseUpdateTime != 0 {
            self.visible = info.PointerPosition.Visible.as_bool();
            self.pos_x = info.PointerPosition.Position.x;
            self.pos_y = info.PointerPosition.Position.y;
        }
        if info.PointerShapeBufferSize > 0 {
            let needed = info.PointerShapeBufferSize as usize;
            if self.shape_buf.len() < needed {
                self.shape_buf.resize(needed, 0);
            }
            let mut required = 0u32;
            let mut shape_info = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
            // SAFETY: `shape_buf` is allocated with `needed` bytes and `shape_info` is valid.
            let res = unsafe {
                dupl.GetFramePointerShape(
                    self.shape_buf.len() as u32,
                    self.shape_buf.as_mut_ptr().cast(),
                    &mut required,
                    &mut shape_info,
                )
            };
            if res.is_ok() {
                self.width = shape_info.Width;
                self.height = shape_info.Height;
                self.pitch = shape_info.Pitch;
                self.shape_type = shape_info.Type as i32;
                self.hot_x = shape_info.HotSpot.x;
                self.hot_y = shape_info.HotSpot.y;
                self.has_shape = true;
            }
        }
    }

    /// Composites the cached cursor onto a tightly packed `BGRA8` frame buffer.
    #[cfg(target_os = "windows")]
    pub fn composite_onto_bgra(&self, frame_w: u32, frame_h: u32, bgra: &mut [u8]) {
        if !self.visible || !self.has_shape || self.width == 0 || self.height == 0 {
            return;
        }
        let origin_x = self.pos_x - self.hot_x;
        let origin_y = self.pos_y - self.hot_y;
        if self.shape_type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 {
            self.composite_monochrome(origin_x, origin_y, frame_w, frame_h, bgra);
        } else if self.shape_type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR.0 {
            self.composite_color(origin_x, origin_y, frame_w, frame_h, bgra);
        } else if self.shape_type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR.0 {
            self.composite_masked_color(origin_x, origin_y, frame_w, frame_h, bgra);
        }
    }

    fn composite_monochrome(
        &self,
        origin_x: i32,
        origin_y: i32,
        frame_w: u32,
        frame_h: u32,
        bgra: &mut [u8],
    ) {
        let actual_h = (self.height / 2) as usize;
        let cw = self.width as usize;
        let pitch = self.pitch as usize;
        let xor_base = actual_h * pitch;
        if xor_base + actual_h * pitch > self.shape_buf.len() {
            return;
        }

        for cy in 0..actual_h {
            let dy = origin_y + cy as i32;
            if dy < 0 || dy >= frame_h as i32 {
                continue;
            }
            for cx in 0..cw {
                let dx = origin_x + cx as i32;
                if dx < 0 || dx >= frame_w as i32 {
                    continue;
                }
                let mask_bit = 0x80u8 >> (cx % 8);
                let byte_idx = cx / 8;
                let and_set = (self.shape_buf[cy * pitch + byte_idx] & mask_bit) != 0;
                let xor_set = (self.shape_buf[xor_base + cy * pitch + byte_idx] & mask_bit) != 0;
                let off = ((dy as usize) * (frame_w as usize) + (dx as usize)) * 4;
                if off + 4 > bgra.len() {
                    continue;
                }
                match (and_set, xor_set) {
                    (false, false) => {
                        bgra[off] = 0;
                        bgra[off + 1] = 0;
                        bgra[off + 2] = 0;
                        bgra[off + 3] = 0xFF;
                    }
                    (false, true) => {
                        bgra[off] = 0xFF;
                        bgra[off + 1] = 0xFF;
                        bgra[off + 2] = 0xFF;
                        bgra[off + 3] = 0xFF;
                    }
                    (true, false) => {}
                    (true, true) => {
                        bgra[off] ^= 0xFF;
                        bgra[off + 1] ^= 0xFF;
                        bgra[off + 2] ^= 0xFF;
                        bgra[off + 3] = 0xFF;
                    }
                }
            }
        }
    }

    fn composite_color(
        &self,
        origin_x: i32,
        origin_y: i32,
        frame_w: u32,
        frame_h: u32,
        bgra: &mut [u8],
    ) {
        let cw = self.width as usize;
        let ch = self.height as usize;
        let pitch = self.pitch as usize;
        if ch * pitch > self.shape_buf.len() {
            return;
        }
        for cy in 0..ch {
            let dy = origin_y + cy as i32;
            if dy < 0 || dy >= frame_h as i32 {
                continue;
            }
            for cx in 0..cw {
                let dx = origin_x + cx as i32;
                if dx < 0 || dx >= frame_w as i32 {
                    continue;
                }
                let src_off = cy * pitch + cx * 4;
                let dst_off = ((dy as usize) * (frame_w as usize) + (dx as usize)) * 4;
                if src_off + 4 > self.shape_buf.len() || dst_off + 4 > bgra.len() {
                    continue;
                }
                let a = u16::from(self.shape_buf[src_off + 3]);
                if a == 0 {
                    continue;
                }
                if a == 255 {
                    bgra[dst_off..dst_off + 4]
                        .copy_from_slice(&self.shape_buf[src_off..src_off + 4]);
                } else {
                    let inv_a = 255 - a;
                    for c in 0..3 {
                        let s = u16::from(self.shape_buf[src_off + c]);
                        let d = u16::from(bgra[dst_off + c]);
                        bgra[dst_off + c] = (s + ((d * inv_a + 127) / 255)).min(255) as u8;
                    }
                    bgra[dst_off + 3] = 0xFF;
                }
            }
        }
    }

    fn composite_masked_color(
        &self,
        origin_x: i32,
        origin_y: i32,
        frame_w: u32,
        frame_h: u32,
        bgra: &mut [u8],
    ) {
        let cw = self.width as usize;
        let ch = self.height as usize;
        let pitch = self.pitch as usize;
        if ch * pitch > self.shape_buf.len() {
            return;
        }
        for cy in 0..ch {
            let dy = origin_y + cy as i32;
            if dy < 0 || dy >= frame_h as i32 {
                continue;
            }
            for cx in 0..cw {
                let dx = origin_x + cx as i32;
                if dx < 0 || dx >= frame_w as i32 {
                    continue;
                }
                let src_off = cy * pitch + cx * 4;
                let dst_off = ((dy as usize) * (frame_w as usize) + (dx as usize)) * 4;
                if src_off + 4 > self.shape_buf.len() || dst_off + 4 > bgra.len() {
                    continue;
                }
                let mask = self.shape_buf[src_off + 3];
                if mask != 0 {
                    bgra[dst_off] ^= self.shape_buf[src_off];
                    bgra[dst_off + 1] ^= self.shape_buf[src_off + 1];
                    bgra[dst_off + 2] ^= self.shape_buf[src_off + 2];
                } else {
                    bgra[dst_off] = self.shape_buf[src_off];
                    bgra[dst_off + 1] = self.shape_buf[src_off + 1];
                    bgra[dst_off + 2] = self.shape_buf[src_off + 2];
                }
                bgra[dst_off + 3] = 0xFF;
            }
        }
    }
}
