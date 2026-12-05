//! Названия клавиш для показа в окне.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyNameTextW, MapVirtualKeyW, MAPVK_VK_TO_VSC};

/// Можно ли назначить vk горячей клавишей.
/// ЛКМ и ПКМ нельзя (ими пользуются постоянно), Esc — отмена назначения,
/// общие Shift/Ctrl/Alt заменяются на левый/правый вариант.
pub fn allowed(vk: u32) -> bool {
    (0x03..=0xFE).contains(&vk) && !matches!(vk, 0x07 | 0x0A..=0x0B | 0x0E..=0x0F | 0x10..=0x12 | 0x1B | 0xFF)
}

pub fn name(vk: u32) -> String {
    let fixed = match vk {
        0x03 => "Ctrl+Break",
        0x04 => "Колесо мыши",
        0x05 => "Мышь 4",
        0x06 => "Мышь 5",
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x13 => "Pause",
        0x14 => "Caps Lock",
        0x20 => "Пробел",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Стрелка ←",
        0x26 => "Стрелка ↑",
        0x27 => "Стрелка →",
        0x28 => "Стрелка ↓",
        0x2C => "Print Screen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x5B => "Левый Win",
        0x5C => "Правый Win",
        0x5D => "Меню",
        0x6A => "Num *",
        0x6B => "Num +",
        0x6D => "Num -",
        0x6E => "Num .",
        0x6F => "Num /",
        0x90 => "Num Lock",
        0x91 => "Scroll Lock",
        0xA0 => "Левый Shift",
        0xA1 => "Правый Shift",
        0xA2 => "Левый Ctrl",
        0xA3 => "Правый Ctrl",
        0xA4 => "Левый Alt",
        0xA5 => "Правый Alt",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    match vk {
        0x30..=0x39 | 0x41..=0x5A => return char::from(vk as u8).to_string(),
        0x60..=0x69 => return format!("Num {}", vk - 0x60),
        0x70..=0x87 => return format!("F{}", vk - 0x6F),
        _ => {}
    }
    // остальное — как называет Windows
    unsafe {
        let sc = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC);
        if sc != 0 {
            let mut buf = [0u16; 64];
            let n = GetKeyNameTextW((sc << 16) as i32, buf.as_mut_ptr(), buf.len() as i32);
            if n > 0 {
                return String::from_utf16_lossy(&buf[..n as usize]);
            }
        }
    }
    format!("Клавиша {:#04X}", vk)
}
