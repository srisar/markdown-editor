//! The menu of the toolbar, and choosing which buttons it has.
use super::*;
use crate::settings_window::DESIGNS;
use crate::toolbar_buttons;

impl App {
    pub(super) fn add_themes(&self, menu: &mut Menu) -> Result<()> {
        let chosen = self.settings.borrow().design;
        let mut themes = Menu::new()?;
        for (name, command, design) in DESIGNS {
            themes.item(command, name, true, design == chosen);
        }
        menu.submenu(icons::COLOURS, "Theme", themes, true);
        Ok(())
    }

    pub(super) fn add_group_names(&self, menu: &mut Menu) {
        let on = self.settings.borrow().group_names;
        menu.item(cmd::GROUP_NAMES, "Group names", self.toolbar.has_second(), on);
    }

    pub(super) fn add_coloured_icons(&self, menu: &mut Menu) {
        menu.item(cmd::COLOURED_ICONS, "Coloured icons", true, self.settings.borrow().coloured_icons);
    }

    /// Shows what the toolbar can have, after a right click on it. Returns false if that was somewhere else.
    pub(super) fn show_toolbar_menu(&self, lparam: LPARAM) -> Result<bool> {
        let Some(at) = menu::clicked(lparam) else { return Ok(false) };
        let mut inside = at;
        let _ = unsafe { ScreenToClient(self.hwnd, &mut inside) };
        let look = self.menu_look();
        if !(0..self.client().right).contains(&inside.x) || !(0..self.toolbar.rows_height(&look)).contains(&inside.y) {
            return Ok(false);
        }
        self.set_hot(None);
        let button = self.toolbar.button_at(inside.x, inside.y);
        let button = button.and_then(|command| Some((command, self.toolbar.name_of(command)?)));
        let is_second = self.toolbar.is_second(inside.y, &look);
        let mut menu = Menu::new()?;
        if let Some((_, name)) = button {
            menu.item(cmd::HIDE_BUTTON, &format!("Hide “{name}”"), true, false);
            menu.separator();
        }
        menu.item(cmd::TOOLBAR, "Row with tools", self.toolbar.has_tools(), self.settings.borrow().toolbar);
        self.add_group_names(&mut menu);
        menu.separator();
        self.add_themes(&mut menu)?;
        self.add_coloured_icons(&mut menu);
        menu.item(cmd::CHOOSE_BUTTONS, "Choose buttons…", true, false);
        match (menu.show(self.hwnd, at.x, at.y, &look), button) {
            (Some(cmd::HIDE_BUTTON), Some((command, name))) => {
                let mut names = self.settings.borrow().hidden_buttons.clone();
                toolbar_buttons::switch(&mut names, command);
                self.set_hidden_buttons(&names);
                self.keep_buttons();
                self.notify(&format!("“{name}” is hidden. Right-click the toolbar to get it back."));
            }
            (Some(cmd::CHOOSE_BUTTONS), _) => {
                // These are in the first row, but only for markdown.
                let is_view = |(command, _)| (cmd::VIEW_EDITOR..=cmd::VIEW_PREVIEW).contains(&command);
                self.choose_buttons(is_second || button.is_some_and(is_view));
            }
            (Some(command), _) => self.command(command),
            _ => {}
        }
        Ok(true)
    }

    fn set_hidden_buttons(&self, names: &[String]) {
        self.settings.borrow_mut().hidden_buttons = names.to_vec();
        self.update_status();
    }

    /// How the guide looks isn't kept.
    fn keep_buttons(&self) {
        if !self.shows_guide() {
            self.save_settings();
        }
    }

    /// Opens the window with all buttons of the toolbar. It starts with those for every file, or for this kind.
    pub(super) fn choose_buttons(&self, for_kind: bool) {
        let field = self.find.focused();
        let page = match self.kind() {
            _ if !for_kind => 0,
            Kind::Markdown => 1,
            Kind::Code(_) => 2,
            Kind::Plain => 3,
        };
        let hidden = self.settings.borrow().hidden_buttons.clone();
        let apply = |names: &[String]| self.set_hidden_buttons(names);
        let parts = self.toolbar.choices();
        let shown = toolbar_buttons::show(self.hwnd, self.menu_look(), parts, page, hidden, &apply);
        match field {
            Some(field) => self.find.focus(field),
            None => self.focus_document(),
        }
        match shown {
            Ok(()) => self.keep_buttons(),
            Err(error) => self.notify(&format!("Can't show the buttons: {error}")),
        }
    }
}
