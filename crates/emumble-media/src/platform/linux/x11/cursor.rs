//! XFixes cursor capture and premultiplied ARGB32 compositing onto `BGRA8`.

use x11rb::connection::Connection;
use x11rb::protocol::xfixes;

/// Fetches the current XFixes cursor image and composites it onto `bgra`.
///
/// `origin_in_root` is the top-left `(x, y)` of the captured region in root screen space.
pub fn composite_xfixes_cursor<C: Connection>(
    conn: &C,
    origin_in_root: (i16, i16),
    width: u32,
    height: u32,
    bgra: &mut [u8],
) {
    let Ok(cookie) = xfixes::get_cursor_image(conn) else {
        return;
    };
    let Ok(cursor) = cookie.reply() else {
        return;
    };

    let cw = usize::from(cursor.width);
    let ch = usize::from(cursor.height);
    if cw == 0 || ch == 0 || cursor.cursor_image.len() < cw * ch {
        return;
    }

    let start_x = i32::from(cursor.x) - i32::from(cursor.xhot) - i32::from(origin_in_root.0);
    let start_y = i32::from(cursor.y) - i32::from(cursor.yhot) - i32::from(origin_in_root.1);
    let frame_w = width as i32;
    let frame_h = height as i32;

    for cy in 0..ch {
        let dy = start_y + cy as i32;
        if dy < 0 || dy >= frame_h {
            continue;
        }
        let row_base = (dy as usize) * (width as usize) * 4;
        for cx in 0..cw {
            let dx = start_x + cx as i32;
            if dx < 0 || dx >= frame_w {
                continue;
            }
            let argb = cursor.cursor_image[cy * cw + cx];
            let a = (argb >> 24) & 0xFF;
            if a == 0 {
                continue;
            }
            let off = row_base + (dx as usize) * 4;
            if off + 4 > bgra.len() {
                continue;
            }
            let r = ((argb >> 16) & 0xFF) as u16;
            let g = ((argb >> 8) & 0xFF) as u16;
            let b = (argb & 0xFF) as u16;
            if a == 0xFF {
                bgra[off] = b as u8;
                bgra[off + 1] = g as u8;
                bgra[off + 2] = r as u8;
                bgra[off + 3] = 0xFF;
            } else {
                let inv_a = 255 - a as u16;
                bgra[off] = (b + ((u16::from(bgra[off]) * inv_a + 127) / 255)).min(255) as u8;
                bgra[off + 1] =
                    (g + ((u16::from(bgra[off + 1]) * inv_a + 127) / 255)).min(255) as u8;
                bgra[off + 2] =
                    (r + ((u16::from(bgra[off + 2]) * inv_a + 127) / 255)).min(255) as u8;
                bgra[off + 3] = 0xFF;
            }
        }
    }
}
