/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.util

import android.content.res.Configuration
import android.view.KeyEvent
import me.zhanghai.android.files.filelist.TextFileNames
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

/** Landscape, physical keyboard and mouse: the rules, and the layouts that go with them. */
class DesktopInputPolicyTest {
    private val main = File("src/main").takeIf { it.isDirectory } ?: File("app/src/main")

    // Width and height in dp of usual screens, upright.
    private val portraitScreens = listOf(320 to 480, 360 to 640, 393 to 851, 412 to 915, 600 to 960, 800 to 1280)

    @Test
    fun portraitNeverChanges() {
        for ((width, height) in portraitScreens) {
            val screen = "${width}x$height"
            assertFalse(screen, DesktopInputPolicy.isCompactHeight(width, height))
            assertFalse(screen, DesktopInputPolicy.isFolderPanelAvailable(width, height))
            assertNull(screen, DesktopInputPolicy.updateDialogWidthDp(width, height))
        }
        // Upright split screen, with the keyboard open or not: still not landscape.
        assertFalse(DesktopInputPolicy.isCompactHeight(400, 400))
        // Unknown sizes are 0.
        assertFalse(DesktopInputPolicy.isLandscape(0, 0))
        assertFalse(DesktopInputPolicy.isCompactHeight(640, 0))
        assertEquals(44, DesktopInputPolicy.barHeightDp(compact = false))
    }

    @Test
    fun shortLandscapeScreensAreCompact() {
        assertTrue(DesktopInputPolicy.isCompactHeight(640, 360))
        assertTrue(DesktopInputPolicy.isCompactHeight(915, 412))
        assertTrue(DesktopInputPolicy.isCompactHeight(960, 480))
        // Tablets on their side have height to spare.
        assertFalse(DesktopInputPolicy.isCompactHeight(960, 481))
        assertFalse(DesktopInputPolicy.isCompactHeight(1280, 800))
        assertTrue(DesktopInputPolicy.barHeightDp(compact = true) < DesktopInputPolicy.barHeightDp(compact = false))
        assertTrue(
            DesktopInputPolicy.COMPACT_STATUS_STRIP_HEIGHT_DP < DesktopInputPolicy.NORMAL_STATUS_STRIP_HEIGHT_DP
        )
    }

    @Test
    fun compactRowsAreLowerButNeverCutTheirText() {
        assertEquals(44, DesktopInputPolicy.compactRowHeightDp(52, 14f, 11f, 1f))
        // Large text: only as low as its two lines allow.
        val large = DesktopInputPolicy.compactRowHeightDp(52, 14f, 11f, 1.3f)
        assertTrue("$large", large in 45..52)
        // Never higher than the normal row, which is what the user chose.
        assertEquals(52, DesktopInputPolicy.compactRowHeightDp(52, 14f, 11f, 2f))
    }

    @Test
    fun theFolderPanelNeedsAWideLandscapeScreen() {
        assertFalse(DesktopInputPolicy.isFolderPanelAvailable(599, 360))
        assertTrue(DesktopInputPolicy.isFolderPanelAvailable(600, 360))
        assertTrue(DesktopInputPolicy.isFolderPanelAvailable(1280, 800))
        // The text always keeps most of the screen.
        for (width in 600..2000 step 20) {
            assertTrue("$width", DesktopInputPolicy.folderPanelWidthDp(width) * 3 <= width)
        }
    }

    @Test
    fun theUpdateDialogUsesTheWidthOfALandscapeScreen() {
        assertEquals(588, DesktopInputPolicy.updateDialogWidthDp(640, 360))
        assertEquals(736,DesktopInputPolicy.updateDialogWidthDp(800, 360))
        assertEquals(760, DesktopInputPolicy.updateDialogWidthDp(915, 412))
        assertEquals(760, DesktopInputPolicy.updateDialogWidthDp(1280, 800))
    }

    @Test
    fun aHardwareKeyboardHasLettersAndIsOpen() {
        val qwerty = Configuration.KEYBOARD_QWERTY
        val open = Configuration.HARDKEYBOARDHIDDEN_NO
        assertTrue(DesktopInputPolicy.hasHardwareKeyboard(qwerty, open))
        assertFalse(DesktopInputPolicy.hasHardwareKeyboard(qwerty, Configuration.HARDKEYBOARDHIDDEN_YES))
        assertFalse(DesktopInputPolicy.hasHardwareKeyboard(qwerty, Configuration.HARDKEYBOARDHIDDEN_UNDEFINED))
        assertFalse(DesktopInputPolicy.hasHardwareKeyboard(Configuration.KEYBOARD_NOKEYS, open))
        assertFalse(DesktopInputPolicy.hasHardwareKeyboard(Configuration.KEYBOARD_12KEY, open))
    }

    @Test
    fun theSymbolBarHidesWithAKeyboardUntilAskedFor() {
        fun shown(readOnly: Boolean = false, preference: Boolean = true, keyboard: Boolean, asked: Boolean = false) =
            DesktopInputPolicy.isSymbolBarShown(readOnly, preference, keyboard, asked)
        assertTrue(shown(keyboard = false))
        assertFalse(shown(preference = false, keyboard = false))
        // What was asked for with a keyboard does not matter without one.
        assertFalse(shown(preference = false, keyboard = false, asked = true))
        assertFalse(shown(keyboard = true))
        assertTrue(shown(keyboard = true, asked = true))
        assertFalse(shown(readOnly = true, keyboard = false))
        assertFalse(shown(readOnly = true, keyboard = true, asked = true))
    }

    @Test
    fun theWheelZoomsWithinTheLimits() {
        assertEquals(15f, DesktopInputPolicy.wheelZoom(14f, 1f, 8f, 38f), 0.001f)
        assertEquals(13f, DesktopInputPolicy.wheelZoom(14f, -1f, 8f, 38f), 0.001f)
        // Smooth wheels and touchpads send fractions.
        assertEquals(14.25f, DesktopInputPolicy.wheelZoom(14f, 0.25f, 8f, 38f), 0.001f)
        assertEquals(38f, DesktopInputPolicy.wheelZoom(37.5f, 3f, 8f, 38f), 0.001f)
        assertEquals(8f, DesktopInputPolicy.wheelZoom(8f, -1f, 8f, 38f), 0.001f)
    }

    @Test
    fun tabsGoAround() {
        assertEquals(1, DesktopInputPolicy.tabAfter(0, 3, 1))
        assertEquals(0, DesktopInputPolicy.tabAfter(2, 3, 1))
        assertEquals(2, DesktopInputPolicy.tabAfter(0, 3, -1))
        assertEquals(0, DesktopInputPolicy.tabAfter(0, 1, 1))
        assertEquals(-1, DesktopInputPolicy.tabAfter(0, 0, 1))
    }

    private fun editor(
        key: Int, ctrl: Boolean = false, shift: Boolean = false, alt: Boolean = false, meta: Boolean = false
    ) = DesktopInputPolicy.editorShortcut(key, ctrl, shift, alt, meta)

    private fun files(
        key: Int, ctrl: Boolean = false, shift: Boolean = false, alt: Boolean = false, meta: Boolean = false
    ) = DesktopInputPolicy.fileListShortcut(key, ctrl, shift, alt, meta)

    @Test
    fun editorShortcuts() {
        assertEquals(EditorShortcut.SAVE, editor(KeyEvent.KEYCODE_S, ctrl = true))
        assertEquals(EditorShortcut.FIND, editor(KeyEvent.KEYCODE_F, ctrl = true))
        assertEquals(EditorShortcut.REPLACE, editor(KeyEvent.KEYCODE_H, ctrl = true))
        assertEquals(EditorShortcut.GO_TO_LINE, editor(KeyEvent.KEYCODE_G, ctrl = true))
        assertEquals(EditorShortcut.CLOSE_TAB, editor(KeyEvent.KEYCODE_W, ctrl = true))
        assertEquals(EditorShortcut.NEXT_TAB, editor(KeyEvent.KEYCODE_TAB, ctrl = true))
        assertEquals(EditorShortcut.PREVIOUS_TAB, editor(KeyEvent.KEYCODE_TAB, ctrl = true, shift = true))
        assertEquals(EditorShortcut.UNDO, editor(KeyEvent.KEYCODE_Z, ctrl = true))
        assertEquals(EditorShortcut.REDO, editor(KeyEvent.KEYCODE_Z, ctrl = true, shift = true))
        assertEquals(EditorShortcut.REDO, editor(KeyEvent.KEYCODE_Y, ctrl = true))
        assertEquals(EditorShortcut.ESCAPE, editor(KeyEvent.KEYCODE_ESCAPE))
    }

    @Test
    fun typingInTheEditorIsNeverAShortcut() {
        for (key in KeyEvent.KEYCODE_A..KeyEvent.KEYCODE_Z) {
            assertNull(editor(key))
            assertNull(editor(key, shift = true))
            // AltGr is Ctrl + Alt on many keyboards.
            assertNull(editor(key, ctrl = true, alt = true))
        }
        assertNull(editor(KeyEvent.KEYCODE_TAB))
        assertNull(editor(KeyEvent.KEYCODE_TAB, shift = true))
        assertNull(editor(KeyEvent.KEYCODE_TAB, alt = true))
        // The editor's own: copy, cut, paste, select all.
        for (key in listOf(KeyEvent.KEYCODE_C, KeyEvent.KEYCODE_X, KeyEvent.KEYCODE_V, KeyEvent.KEYCODE_A)) {
            assertNull(editor(key, ctrl = true))
        }
        assertFalse(EditorShortcut.SAVE.isRepeatable)
        assertFalse(EditorShortcut.CLOSE_TAB.isRepeatable)
        assertTrue(EditorShortcut.UNDO.isRepeatable)
    }

    @Test
    fun fileListShortcuts() {
        assertEquals(FileListShortcut.COPY, files(KeyEvent.KEYCODE_C, ctrl = true))
        assertEquals(FileListShortcut.CUT, files(KeyEvent.KEYCODE_X, ctrl = true))
        assertEquals(FileListShortcut.PASTE, files(KeyEvent.KEYCODE_V, ctrl = true))
        assertEquals(FileListShortcut.SEARCH, files(KeyEvent.KEYCODE_F, ctrl = true))
        assertEquals(FileListShortcut.RENAME, files(KeyEvent.KEYCODE_F2))
        assertEquals(FileListShortcut.DELETE, files(KeyEvent.KEYCODE_FORWARD_DEL))
        assertEquals(FileListShortcut.SWITCH_PANEL, files(KeyEvent.KEYCODE_TAB))
        assertEquals(FileListShortcut.NAVIGATE_UP, files(KeyEvent.KEYCODE_DPAD_LEFT, alt = true))
        assertEquals(FileListShortcut.NAVIGATE_UP, files(KeyEvent.KEYCODE_DEL))
    }

    @Test
    fun otherKeysOverTheFileListKeepTheirMeaning() {
        // Letters open the quick filter; the arrows move through the list.
        for (key in KeyEvent.KEYCODE_A..KeyEvent.KEYCODE_Z) {
            assertNull(files(key))
            assertNull(files(key, shift = true))
            assertNull(files(key, ctrl = true, alt = true))
        }
        assertNull(files(KeyEvent.KEYCODE_DPAD_LEFT))
        assertNull(files(KeyEvent.KEYCODE_TAB, alt = true))
        assertNull(files(KeyEvent.KEYCODE_TAB, shift = true))
        // Shift + Delete deletes for good elsewhere: it must not look like it did here.
        assertNull(files(KeyEvent.KEYCODE_FORWARD_DEL, shift = true))
        assertFalse(FileListShortcut.DELETE.isAllowedWhilePicking)
        assertTrue(FileListShortcut.SEARCH.isAllowedWhilePicking)
    }

    @Test
    fun theFolderPanelOpensTextHereAndTheRestInItsViewer() {
        assertEquals(true, TextFileNames.isText("Notes.TXT"))
        assertEquals(true, TextFileNames.isText("Makefile"))
        assertEquals(false, TextFileNames.isText("photo.jpg"))
        assertEquals(false, TextFileNames.isText("app.apk"))
        assertEquals(false, TextFileNames.isText("backup.om"))
        assertNull(TextFileNames.isText("data.unknown"))
    }

    // Layouts

    private val android = "http://schemas.android.com/apk/res/android"

    private fun elements(layout: String): List<Element> {
        val document = DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }
            .newDocumentBuilder().parse(File(main, "res/$layout.xml"))
        val all = document.getElementsByTagName("*")
        return (0 until all.length).map { all.item(it) as Element }
    }

    private fun Element.android(name: String): String = getAttributeNS(android, name)

    private val Element.idName: String
        get() = android("id").substringAfter('/')

    private fun List<Element>.byId(id: String): Element = single { it.idName == id }

    private fun Element.isInside(id: String): Boolean =
        generateSequence(parentNode as? Element) { it.parentNode as? Element }.any { it.idName == id }

    private val updateButtons =
        listOf("btnUpdateDownload", "btnUpdateLater", "btnUpdateSkip", "btnUpdateGitHub", "cbAutoCheckUpdates")

    @Test
    fun bothUpdateDialogsHaveTheSameViews() {
        val portrait = elements("layout/dialog_update_available")
        val landscape = elements("layout-land/dialog_update_available")
        // View binding or findViewById: a view missing in one of them would crash on rotation.
        val code = File(main, "java/me/zhanghai/android/files/update/UpdateChecker.kt").readText()
        val containers = setOf("layoutUpdateInfo", "columnUpdateActions", "columnUpdateChangelog", "scrollUpdateInfo")
        fun ids(all: List<Element>) =
            all.filter { it.hasAttributeNS(android, "id") }.associate { it.idName to it.tagName } - containers
        assertEquals(ids(portrait), ids(landscape))
        for (id in containers) assertFalse(id, code.contains(id))
        for (id in updateButtons) assertNotNull(id, ids(portrait)[id])
    }

    @Test
    fun theUpdateButtonsAreNeverCutOff() {
        for (layout in listOf("layout/dialog_update_available", "layout-land/dialog_update_available")) {
            val all = elements(layout)
            val actions = all.byId("layoutUpdateActions")
            // Not scrolled away, and no weight: the space missing is taken from what is above.
            assertEquals(layout, "wrap_content", actions.android("layout_height"))
            assertEquals(layout, "", actions.android("layout_weight"))
            for (id in updateButtons) {
                assertTrue("$layout $id", all.byId(id).isInside("layoutUpdateActions"))
                assertFalse("$layout $id", all.byId(id).isInside("scrollUpdateInfo"))
            }
            assertEquals(layout, "1", all.byId("scrollUpdateChangelog").android("layout_weight"))
        }
        assertEquals("1", elements("layout/dialog_update_available").byId("layoutUpdateInfo").android("layout_weight"))
        assertEquals(
            "1", elements("layout-land/dialog_update_available").byId("scrollUpdateInfo").android("layout_weight")
        )
    }

    @Test
    fun theLandscapeUpdateDialogHasTwoColumns() {
        val all = elements("layout-land/dialog_update_available")
        val root = all.first()
        assertEquals("horizontal", root.android("orientation"))
        val columns = (0 until root.childNodes.length).mapNotNull { root.childNodes.item(it) as? Element }
        assertEquals(listOf("columnUpdateActions", "columnUpdateChangelog"), columns.map { it.idName })
        for (column in columns) assertEquals("0dp", column.android("layout_width"))
        assertTrue(all.byId("tvUpdateVersionInfo").isInside("columnUpdateActions"))
        assertTrue(all.byId("layoutUpdateActions").isInside("columnUpdateActions"))
        // The changes take the whole height of their column.
        assertTrue(all.byId("tvUpdateChangelog").isInside("scrollUpdateChangelog"))
        assertTrue(all.byId("scrollUpdateChangelog").isInside("columnUpdateChangelog"))
        assertEquals("0dp", all.byId("scrollUpdateChangelog").android("layout_height"))
        assertEquals("match_parent", all.byId("columnUpdateChangelog").android("layout_height"))
    }

    @Test
    fun theEditorStartsWithoutTheFolderPanel() {
        val all = elements("layout/text_editor_activity")
        // Code shows them, only where DesktopInputPolicy allows it.
        assertEquals("gone", all.byId("folderPanel").android("visibility"))
        assertEquals("gone", all.byId("folderPanelDivider").android("visibility"))
        val container = all.byId("documentContainer")
        assertEquals("1", container.android("layout_weight"))
        assertTrue(container.isInside("editorRow"))
        val menu = elements("menu/text_editor")
        for (id in listOf("action_folder_panel", "action_symbol_bar")) {
            assertEquals(id, "false", menu.byId(id).android("visible"))
        }
    }

    /** The compact sizes replace these: a change in the XML must reach the policy too. */
    @Test
    fun theNormalSizesAreTheOnesOfTheLayouts() {
        val editor = elements("layout/text_editor_fragment")
        val bar = "${DesktopInputPolicy.NORMAL_BAR_HEIGHT_DP}dp"
        assertEquals(bar, editor.byId("toolbar").android("layout_height"))
        assertEquals(
            "${DesktopInputPolicy.NORMAL_STATUS_STRIP_HEIGHT_DP}dp",
            editor.byId("editorStatusStrip").android("layout_height")
        )
        val list = elements("layout/file_list_activity")
        for (id in listOf("mainToolbar", "mainToolbarContent", "bottomBarNormal", "bottomBarSelection")) {
            assertEquals(id, bar, list.byId(id).android("layout_height"))
        }
    }
}
