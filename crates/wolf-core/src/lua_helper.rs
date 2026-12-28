//! The `_G.wolf_*` helpers of `runtime/nvim/init.lua` that core calls over `nvim_exec_lua`.
//!
//! [`LuaHelper`] names every one of them, and core builds the Lua code of each call from a
//! variant, never from a name typed into the code, so
//! `crates/wolf-core/tests/lua_contract.rs` checks each name against a live Neovim's `_G`. What
//! each helper does is its entry in `specs/init-lua-contract.md` or `specs/init-lua-helpers.md`.
//!
//! A call with arguments passes them as `...`, and a call with none names the helper bare, as
//! `wolf_toggle_full_width()`. Both run the helper the same way.

/// Emits [`LuaHelper`] and its name tables from one list, so [`LuaHelper::ALL`] holds every
/// variant; do not unwrap it into a plain `enum`.
macro_rules! declare_helpers {
    ($($variant:ident => $name:literal,)+) => {
        /// A `_G.wolf_*` helper of `runtime/nvim/init.lua` that core calls.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum LuaHelper {
            $(
                #[doc = concat!("`_G.", $name, "`.")]
                $variant,
            )+
        }

        impl LuaHelper {
            /// Every helper core calls.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The helper's global name in `init.lua`.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            /// The `nvim_exec_lua` code that calls the helper with the call's arguments and
            /// discards what it returns.
            pub(crate) const fn call(self) -> &'static str {
                match self {
                    $(Self::$variant => concat!($name, "(...)"),)+
                }
            }

            /// The `nvim_exec_lua` code that calls the helper with the call's arguments and
            /// returns what it returns.
            pub(crate) const fn call_returning(self) -> &'static str {
                match self {
                    $(Self::$variant => concat!("return ", $name, "(...)"),)+
                }
            }

            /// The `nvim_exec_lua` code that calls the helper with no arguments and discards
            /// what it returns.
            pub(crate) const fn call_without_args(self) -> &'static str {
                match self {
                    $(Self::$variant => concat!($name, "()"),)+
                }
            }

            /// The `nvim_exec_lua` code that calls the helper with no arguments and returns
            /// what it returns.
            pub(crate) const fn call_returning_without_args(self) -> &'static str {
                match self {
                    $(Self::$variant => concat!("return ", $name, "()"),)+
                }
            }
        }
    };
}

declare_helpers! {
    BufPathCmd => "wolf_buf_path_cmd",
    ClosePane => "wolf_close_pane",
    CloseTab => "wolf_close_tab",
    EditInOther => "wolf_edit_in_other",
    EditSource => "wolf_edit_source",
    HasUnsaved => "wolf_has_unsaved",
    HighlightCodeBlocks => "wolf_highlight_code_blocks",
    HistoryOpen => "wolf_history_open",
    HistorySetBuf => "wolf_history_set_buf",
    NameUntitledCurrent => "wolf_name_untitled_current",
    NewUntitled => "wolf_new_untitled",
    OpenPreview => "wolf_open_preview",
    OpenSplitLeft => "wolf_open_split_left",
    OpenTerminal => "wolf_open_terminal",
    PageClick => "wolf_page_click",
    PathCmd => "wolf_path_cmd",
    PreviewBuffer => "wolf_preview_buffer",
    PreviewFile => "wolf_preview_file",
    PreviewInOther => "wolf_preview_in_other",
    RebuildLayout => "wolf_rebuild_layout",
    RecountScrollRows => "wolf_recount_scroll_rows",
    RefuseUnsaved => "wolf_refuse_unsaved",
    ScrollToRow => "wolf_scroll_to_row",
    SetInPlace => "wolf_set_in_place",
    SetPageView => "wolf_set_page_view",
    SetPagerView => "wolf_set_pager_view",
    SetPreviewText => "wolf_set_preview_text",
    SetUnitTable => "wolf_set_unit_table",
    SetWindowCursor => "wolf_set_window_cursor",
    SetupCommands => "wolf_setup_commands",
    SetupCurrentFileTracking => "wolf_setup_current_file_tracking",
    SetupDirTracking => "wolf_setup_dir_tracking",
    SetupFsEvents => "wolf_setup_fs_events",
    SetupLayout => "wolf_setup_layout",
    SetupOpenFiles => "wolf_setup_open_files",
    SetupPreview => "wolf_setup_preview",
    SetupScrollRows => "wolf_setup_scroll_rows",
    SetupTabs => "wolf_setup_tabs",
    SetupTerminals => "wolf_setup_terminals",
    SetupThemeTracking => "wolf_setup_theme_tracking",
    SetupViewTracking => "wolf_setup_view_tracking",
    SetupWindowTracking => "wolf_setup_window_tracking",
    ShowSlice => "wolf_show_slice",
    SplitPane => "wolf_split_pane",
    SwitchBuffer => "wolf_switch_buffer",
    SyncWindows => "wolf_sync_windows",
    TerminalBind => "wolf_terminal_bind",
    TerminalClose => "wolf_terminal_close",
    TerminalExited => "wolf_terminal_exited",
    ToggleFullWidth => "wolf_toggle_full_width",
    ToggleTerminal => "wolf_toggle_terminal",
    WaitRegister => "wolf_wait_register",
}
