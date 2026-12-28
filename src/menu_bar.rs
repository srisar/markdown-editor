//! Going from one menu of the toolbar to the next while one is open, with the mouse or the arrow keys.
//! Windows only does that for menu bars of its own.
use std::cell::Cell;
use std::ptr::null;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::PtInRect;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::menu::items_area;

pub struct MenuBar {
    /// The commands that open the menus, and where their buttons are on the screen, from left to right.
    menus: Vec<(u16, RECT)>,
    /// The command and handle of the open menu.
    open: Cell<(u16, HMENU)>,
    /// Where the mouse was last seen. Windows also reports it when something opens under it.
    mouse: Cell<POINT>,
    /// The menu to open instead of this one.
    next: Cell<Option<u16>>,
}

thread_local! {
    /// The bar with the open menu, for the hook.
    static BAR: Cell<*const MenuBar> = const { Cell::new(null()) };
}

impl MenuBar {
    pub fn new(menus: Vec<(u16, RECT)>) -> MenuBar {
        let mut mouse = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut mouse);
        }
        MenuBar { menus, open: Cell::default(), mouse: Cell::new(mouse), next: Cell::new(None) }
    }

    /// Calls `show`, which has to show this menu. Returns what was chosen from it and, if the menu was left
    /// for another one, the command of that.
    pub fn show(
        &self, command: u16, menu: HMENU, show: impl FnOnce() -> Option<u16>,
    ) -> (Option<u16>, Option<u16>) {
        if !self.menus.iter().any(|(other, _)| *other == command) {
            return (show(), None);
        }
        self.open.set((command, menu));
        unsafe {
            let hook = SetWindowsHookExW(WH_MSGFILTER, Some(hook), None, GetCurrentThreadId());
            BAR.set(self);
            let chosen = show();
            BAR.set(null());
            if let Ok(hook) = hook {
                let _ = UnhookWindowsHookEx(hook);
            }
            (chosen, self.next.take())
        }
    }

    /// The menu before or after the open one. After the last comes the first.
    fn beside(&self, forward: bool) -> Option<u16> {
        let count = self.menus.len();
        let at = self.menus.iter().position(|(command, _)| *command == self.open.get().0)?;
        Some(self.menus[(at + if forward { 1 } else { count - 1 }) % count].0)
    }

    /// The menu whose button is there. Several can share the button for more, and then the open one stays.
    fn button_at(&self, point: POINT) -> Option<u16> {
        let open = self.open.get().0;
        let is_here = |menu: &&(u16, RECT)| unsafe { PtInRect(&menu.1, point) }.as_bool();
        let here = || self.menus.iter().filter(is_here).map(|(command, _)| *command);
        here().find(|command| *command == open).or_else(|| here().next())
    }

    /// Leaves the open menu, for another one or for none.
    fn leave(&self, next: Option<u16>) {
        self.next.set(next);
        unsafe {
            let _ = EndMenu();
        }
    }

    /// Looks at a message for the open menu. Returns true if the menu must not have it.
    fn handle(&self, message: &MSG) -> bool {
        let (open, menu) = self.open.get();
        match message.message {
            WM_MOUSEMOVE | WM_LBUTTONDOWN => {
                // For a menu, this is a point of the screen and not of the window.
                let point = POINT { x: message.lParam.0 as i16 as i32, y: (message.lParam.0 >> 16) as i16 as i32 };
                let has_moved = self.mouse.replace(point) != point;
                // Near the bottom of the screen a menu can cover the buttons.
                let Some(button) = self.button_at(point).filter(|_| !unsafe { covers(menu, point) }) else {
                    return false;
                };
                if message.message == WM_LBUTTONDOWN && button == open {
                    self.leave(None);
                } else if message.message == WM_MOUSEMOVE && has_moved && button != open {
                    self.leave(Some(button));
                } else {
                    return false;
                }
                true
            }
            WM_KEYDOWN => {
                let forward = match VIRTUAL_KEY(message.wParam.0 as u16) {
                    VK_RIGHT => true,
                    VK_LEFT => false,
                    _ => return false,
                };
                if unsafe { is_for_submenu(menu, forward) } {
                    return false;
                }
                self.leave(self.beside(forward));
                // As with the menus of Windows, the arrow keys also choose the first item.
                unsafe {
                    let _ = PostMessageW(Some(message.hwnd), WM_KEYDOWN, WPARAM(VK_DOWN.0 as usize), LPARAM(1));
                }
                true
            }
            _ => false,
        }
    }
}

/// The item of a menu that the mouse or the keyboard is at: its submenu, if that can be opened.
unsafe fn chosen(menu: HMENU) -> Option<Option<HMENU>> {
    let count = unsafe { GetMenuItemCount(Some(menu)) }.max(0) as u32;
    (0..count).find_map(|index| {
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_STATE | MIIM_SUBMENU,
            ..Default::default()
        };
        unsafe { GetMenuItemInfoW(menu, index, true, &mut info) }.ok()?;
        let has = |state: MENU_ITEM_STATE| info.fState.0 & state.0 != 0;
        has(MFS_HILITE).then(|| Some(info.hSubMenu).filter(|menu| !menu.is_invalid() && !has(MFS_DISABLED)))
    })
}

/// Whether the right or the left arrow key goes into a submenu or out of one.
unsafe fn is_for_submenu(menu: HMENU, forward: bool) -> bool {
    match unsafe { chosen(menu) } {
        Some(Some(submenu)) => match unsafe { chosen(submenu) } {
            Some(inner) => !forward || inner.is_some(),
            None => forward,
        },
        _ => false,
    }
}

/// Whether the menu or its open submenu is at this point of the screen.
unsafe fn covers(menu: HMENU, point: POINT) -> bool {
    unsafe {
        items_area(menu).is_some_and(|area| PtInRect(&area, point).as_bool())
            || chosen(menu).flatten().is_some_and(|submenu| covers(submenu, point))
    }
}

extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == MSGF_MENU as i32
            && let Some(bar) = BAR.get().as_ref()
            && bar.handle(&*(lparam.0 as *const MSG))
        {
            return LRESULT(1);
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;

    fn bar(open: u16) -> MenuBar {
        let area = |left| RECT { left, top: 0, right: left + 10, bottom: 10 };
        let bar = MenuBar::new(vec![(50, area(0)), (51, area(10)), (52, area(20))]);
        bar.open.set((open, HMENU::default()));
        bar
    }

    #[test]
    fn the_arrow_keys_go_round() {
        assert_eq!([bar(50).beside(true), bar(52).beside(true)], [Some(51), Some(50)]);
        assert_eq!([bar(51).beside(false), bar(50).beside(false)], [Some(50), Some(52)]);
        assert_eq!(bar(9).beside(true), None);
    }

    #[test]
    fn the_mouse_finds_a_button() {
        let at = |x, y| bar(50).button_at(POINT { x, y });
        assert_eq!([at(9, 5), at(10, 5), at(30, 5), at(5, 10)], [Some(50), Some(51), None, None]);
    }

    #[test]
    fn the_open_menu_stays_where_several_share_a_button() {
        let area = RECT { left: 0, top: 0, right: 10, bottom: 10 };
        let bar = MenuBar::new(vec![(50, area), (51, area)]);
        for open in [50, 51] {
            bar.open.set((open, HMENU::default()));
            assert_eq!(bar.button_at(POINT { x: 5, y: 5 }), Some(open));
        }
    }

    #[test]
    fn the_mouse_goes_to_another_menu_by_its_place_on_the_screen() {
        let bar = bar(50);
        bar.mouse.set(POINT { x: 5, y: 5 });
        let mouse = |message, x: i32| MSG { message, lParam: LPARAM((5 << 16 | x) as isize), ..Default::default() };
        // Not moved, moved on the button of the open menu, and moved beside the buttons.
        assert_eq!([5, 6, 40].map(|x| bar.handle(&mouse(WM_MOUSEMOVE, x))), [false; 3]);
        assert_eq!((bar.handle(&mouse(WM_MOUSEMOVE, 25)), bar.next.take()), (true, Some(52)));
        assert_eq!((bar.handle(&mouse(WM_LBUTTONDOWN, 5)), bar.next.take()), (true, None));
    }

    #[test]
    fn the_arrow_keys_are_left_to_submenus() {
        // Whether the right and the left key belong to the submenu, with these items chosen. The first item of
        // the menu is plain and the second has a submenu.
        let keys = |chosen_item: Option<u32>, is_inside: bool| unsafe {
            let state = |on| if on { MF_HILITE } else { MF_UNHILITE };
            let (menu, inner) = (CreatePopupMenu().unwrap(), CreatePopupMenu().unwrap());
            AppendMenuW(inner, MF_STRING | state(is_inside), 1, w!("a")).unwrap();
            AppendMenuW(menu, MF_STRING | state(chosen_item == Some(0)), 2, w!("b")).unwrap();
            AppendMenuW(menu, MF_POPUP | state(chosen_item == Some(1)), inner.0 as usize, w!("c")).unwrap();
            let keys = [is_for_submenu(menu, true), is_for_submenu(menu, false)];
            DestroyMenu(menu).unwrap();
            keys
        };
        assert_eq!(keys(None, false), [false, false]);
        assert_eq!(keys(Some(0), false), [false, false]);
        assert_eq!(keys(Some(1), false), [true, false]);
        assert_eq!(keys(Some(1), true), [false, true]);
    }
}
