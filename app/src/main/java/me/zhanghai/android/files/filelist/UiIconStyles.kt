/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.filelist

import androidx.annotation.DrawableRes
import me.zhanghai.android.files.R
import me.zhanghai.android.files.settings.Settings
import me.zhanghai.android.files.storage.FileSystemRoot
import me.zhanghai.android.files.storage.PrimaryStorageVolume
import me.zhanghai.android.files.storage.Storage
import me.zhanghai.android.files.util.valueCompat

/**
 * The style of the app's own icons: the side bar entries and the bottom bar buttons.
 * Classic draws glyphs on round theme-tinted badges. 3D and Modern (3.0.4) swap in full-color
 * objects from tools/icons/gen_ui_icons.py without a badge.
 * Simple (3.6.2) uses background-free crafted duotone objects (tools/icons/gen_simple_ui_icons.py)
 * aligned with the monochrome/graphite Duotone pack and keeping their own colors without a tile.
 * Linear (3.0.8) uses Lucide's icons (tools/icons/gen_lucide_styles.py, ISC): 2 dp monochrome
 * strokes tinted with the theme's accent or icon color, without a badge.
 */
object UiIconStyles {

    const val CLASSIC = 0
    const val THREE_D = 1
    const val MODERN = 2
    const val SIMPLE = 3
    const val LINEAR = 4
    /** 3.8.4: the slate of the Satin files as a tile, copper in the bottom bar (tools/icons/satin). */
    const val SATIN = 5

    fun parse(value: String?): Int = when (value?.trim()) {
        "1" -> THREE_D
        "2" -> MODERN
        "3" -> SIMPLE
        "4" -> LINEAR
        "5" -> SATIN
        else -> CLASSIC
    }

    val current: Int get() = parse(Settings.UI_ICON_STYLE.valueCompat)

    /** Side bar row -> [Classic, 3D, Modern, Simple, Linear, Satin]. */
    private val DRAWER: Map<Int, IntArray> = mapOf(
        R.id.drawerItemRoot to intArrayOf(R.drawable.device_icon_white_24dp, R.drawable.ui3d_root, R.drawable.uimodern_root, R.drawable.uisimple_root, R.drawable.uilucide_root, R.drawable.uisatin_root),
        R.id.drawerItemInternal to intArrayOf(R.drawable.sd_card_icon_white_24dp, R.drawable.ui3d_internal, R.drawable.uimodern_internal, R.drawable.uisimple_internal, R.drawable.uilucide_internal, R.drawable.uisatin_internal),
        R.id.drawerItemDownloads to intArrayOf(R.drawable.download_icon_white_24dp, R.drawable.ui3d_downloads, R.drawable.uimodern_downloads, R.drawable.uisimple_downloads, R.drawable.uilucide_downloads, R.drawable.uisatin_downloads),
        R.id.drawerItemAndroidData to intArrayOf(R.drawable.directory_icon_white_24dp, R.drawable.ui3d_androiddata, R.drawable.uimodern_androiddata, R.drawable.uisimple_androiddata, R.drawable.uilucide_androiddata, R.drawable.uisatin_androiddata),
        R.id.drawerItemAddStorage to intArrayOf(R.drawable.add_icon_white_24dp, R.drawable.ui3d_addstorage, R.drawable.uimodern_addstorage, R.drawable.uisimple_addstorage, R.drawable.uilucide_addstorage, R.drawable.uisatin_addstorage),
        R.id.drawerItemApktool to intArrayOf(R.drawable.ic_apktool, R.drawable.ui3d_apktool, R.drawable.uimodern_apktool, R.drawable.uisimple_apktool, R.drawable.uilucide_apktool, R.drawable.uisatin_apktool),
        R.id.drawerItemInstalledApps to intArrayOf(R.drawable.ic_apps_white_24dp, R.drawable.ui3d_installedapps, R.drawable.uimodern_installedapps, R.drawable.uisimple_installedapps, R.drawable.uilucide_installedapps, R.drawable.uisatin_installedapps),
        R.id.drawerItemRunningApps to intArrayOf(R.drawable.ic_running_apps_white_24dp, R.drawable.ui3d_runningapps, R.drawable.uimodern_runningapps, R.drawable.uisimple_runningapps, R.drawable.uilucide_runningapps, R.drawable.uisatin_runningapps),
        R.id.drawerItemTextEditor to intArrayOf(R.drawable.file_text_icon, R.drawable.ui3d_texteditor, R.drawable.uimodern_texteditor, R.drawable.uisimple_texteditor, R.drawable.uilucide_texteditor, R.drawable.uisatin_texteditor),
        R.id.drawerItemTerminal to intArrayOf(R.drawable.terminal_icon_white_24dp, R.drawable.ui3d_terminal, R.drawable.uimodern_terminal, R.drawable.uisimple_terminal, R.drawable.uilucide_terminal, R.drawable.uisatin_terminal),
        R.id.drawerItemConnections to intArrayOf(R.drawable.ic_conn_hub, R.drawable.ui3d_connections, R.drawable.uimodern_connections, R.drawable.uisimple_connections, R.drawable.uilucide_connections, R.drawable.uisatin_connections),
        R.id.drawerItemStore to intArrayOf(R.drawable.ic_apps_white_24dp, R.drawable.ui3d_store, R.drawable.uimodern_store, R.drawable.uisimple_store, R.drawable.uilucide_store, R.drawable.uisatin_store),
        R.id.drawerItemRecycleBin to intArrayOf(R.drawable.delete_icon_white_24dp, R.drawable.ui3d_recyclebin, R.drawable.uimodern_recyclebin, R.drawable.uisimple_recyclebin, R.drawable.uilucide_recyclebin, R.drawable.uisatin_recyclebin),
    )

    /** Bottom bar button -> [Classic, 3D, Modern, Simple, Linear, Satin]. */
    private val BAR: Map<Int, IntArray> = mapOf(
        R.id.btnBottomBack to intArrayOf(R.drawable.arrow_back_chevron_white_24dp, R.drawable.ui3d_bar_back, R.drawable.uimodern_bar_back, R.drawable.uisimple_bar_back, R.drawable.uilucide_bar_back, R.drawable.uisatin_bar_back),
        R.id.btnBottomForward to intArrayOf(R.drawable.arrow_forward_chevron_white_24dp, R.drawable.ui3d_bar_forward, R.drawable.uimodern_bar_forward, R.drawable.uisimple_bar_forward, R.drawable.uilucide_bar_forward, R.drawable.uisatin_bar_forward),
        R.id.btnBottomAdd to intArrayOf(R.drawable.add_icon_white_24dp, R.drawable.ui3d_bar_add, R.drawable.uimodern_bar_add, R.drawable.uisimple_bar_add, R.drawable.uilucide_bar_add, R.drawable.uisatin_bar_add),
        R.id.btnBottomSwap to intArrayOf(R.drawable.ic_mt_swap, R.drawable.ui3d_bar_swap, R.drawable.uimodern_bar_swap, R.drawable.uisimple_bar_swap, R.drawable.uilucide_bar_swap, R.drawable.uisatin_bar_swap),
        R.id.btnBottomHome to intArrayOf(R.drawable.home_icon_white_24dp, R.drawable.ui3d_bar_home, R.drawable.uimodern_bar_home, R.drawable.uisimple_bar_home, R.drawable.uilucide_bar_home, R.drawable.uisatin_bar_home),
    )

    /** The buttons of the side bar without a badge, at its top and at its bottom -> [Classic, 3D, Modern, Simple, Linear, Satin]. */
    private val DRAWER_BUTTONS: Map<Int, IntArray> = mapOf(
        R.id.btnDrawerNightMode to intArrayOf(R.drawable.ic_night_mode_24dp, R.drawable.ui3d_bar_night, R.drawable.uimodern_bar_night, R.drawable.uisimple_bar_night, R.drawable.uilucide_bar_night, R.drawable.uisatin_bar_night),
        R.id.btnDrawerSettings to intArrayOf(R.drawable.settings_icon_white_24dp, R.drawable.ui3d_bar_settings, R.drawable.uimodern_bar_settings, R.drawable.uisimple_bar_settings, R.drawable.uilucide_bar_settings, R.drawable.uisatin_bar_settings),
        R.id.drawerItemAbout to intArrayOf(R.drawable.about_icon_white_24dp, R.drawable.ui3d_bar_about, R.drawable.uimodern_bar_about, R.drawable.uisimple_bar_about, R.drawable.uilucide_bar_about, R.drawable.uisatin_bar_about),
        R.id.drawerItemExit to intArrayOf(R.drawable.exit_to_app_icon_white_24dp, R.drawable.ui3d_bar_exit, R.drawable.uimodern_bar_exit, R.drawable.uisimple_bar_exit, R.drawable.uilucide_bar_exit, R.drawable.uisatin_bar_exit),
    )

    /** The night mode button in the dark theme, when it goes back to the light one. */
    private val LIGHT_MODE = intArrayOf(R.drawable.ic_light_mode_24dp, R.drawable.ui3d_bar_light, R.drawable.uimodern_bar_light, R.drawable.uisimple_bar_light, R.drawable.uilucide_bar_light, R.drawable.uisatin_bar_light)

    /**
     * The rows the side bar adds (cards, folders, servers, bookmarks, recent folders), by their
     * classic glyph, the one [Storage.iconRes] gives -> [Classic, 3D, Modern, Simple, Linear, Satin].
     */
    private val ADDED: Map<Int, IntArray> = listOf(
        intArrayOf(R.drawable.sd_card_icon_white_24dp, R.drawable.ui3d_sdcard, R.drawable.uimodern_sdcard, R.drawable.uisimple_sdcard, R.drawable.uilucide_sdcard, R.drawable.uisatin_sdcard),
        intArrayOf(R.drawable.directory_icon_white_24dp, R.drawable.ui3d_folder, R.drawable.uimodern_folder, R.drawable.uisimple_folder, R.drawable.uilucide_folder, R.drawable.uisatin_folder),
        intArrayOf(R.drawable.computer_icon_white_24dp, R.drawable.ui3d_server, R.drawable.uimodern_server, R.drawable.uisimple_server, R.drawable.uilucide_server, R.drawable.uisatin_server),
        intArrayOf(R.drawable.bookmark_icon_white_24dp, R.drawable.ui3d_bookmark, R.drawable.uimodern_bookmark, R.drawable.uisimple_bookmark, R.drawable.uilucide_bookmark, R.drawable.uisatin_bookmark),
        intArrayOf(R.drawable.ic_history_24dp, R.drawable.ui3d_history, R.drawable.uimodern_history, R.drawable.uisimple_history, R.drawable.uilucide_history, R.drawable.uisatin_history),
    ).associateBy { it[CLASSIC] }

    val drawerRows: Set<Int> get() = DRAWER.keys
    val drawerButtons: Set<Int> get() = DRAWER_BUTTONS.keys
    val barButtons: Set<Int> get() = BAR.keys

    /** The side bar icon of [rowId] in [style]; null when the row has none. */
    @DrawableRes
    fun drawerIcon(rowId: Int, style: Int): Int? = DRAWER[rowId]?.get(column(style))

    /** The bottom bar icon of [buttonId] in [style]; null when the button has none. */
    @DrawableRes
    fun barIcon(buttonId: Int, style: Int): Int? = BAR[buttonId]?.get(column(style))

    /** The icon of a side bar button without a badge in [style]; null when [buttonId] is none. */
    @DrawableRes
    fun drawerButtonIcon(buttonId: Int, style: Int, isDark: Boolean = false): Int? =
        (if (isDark && buttonId == R.id.btnDrawerNightMode) LIGHT_MODE else DRAWER_BUTTONS[buttonId])
            ?.get(column(style))

    /** What the [classicGlyph] of an added row is in [style]; null when no style draws it. */
    @DrawableRes
    fun addedRowIcon(@DrawableRes classicGlyph: Int, style: Int): Int? = ADDED[classicGlyph]?.get(column(style))

    /** The icon of [storage] in [style]: the system and the internal storage have the ones of their rows. */
    @DrawableRes
    fun storageIcon(storage: Storage, style: Int): Int? = when (storage) {
        is FileSystemRoot -> drawerIcon(R.id.drawerItemRoot, style)
        is PrimaryStorageVolume -> drawerIcon(R.id.drawerItemInternal, style)
        else -> addedRowIcon(storage.iconRes, style)
    }

    private fun column(style: Int): Int = when (style) {
        THREE_D, MODERN, SIMPLE, LINEAR, SATIN -> style
        else -> CLASSIC
    }

    /** Whether [style] draws monochrome icons the app tints (Linear), with no badge behind. */
    fun isTintedLineStyle(style: Int): Boolean = style == LINEAR

    /** Whether [style] draws the classic glyphs on round badges, tinted by the theme. */
    fun usesClassicGlyphs(style: Int): Boolean = style == CLASSIC
}
