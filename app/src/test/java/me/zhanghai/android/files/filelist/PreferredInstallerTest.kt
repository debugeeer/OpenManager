/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.filelist

import me.zhanghai.android.files.filelist.ApkInstallHelper.Installer
import org.junit.Assert.assertEquals
import org.junit.Test

class PreferredInstallerTest {
    private fun check(expected: Installer, shizuku: Boolean, root: Boolean, wantsShizuku: Boolean = false, wantsRoot: Boolean = false) =
        assertEquals(expected, ApkInstallHelper.chooseInstaller(shizuku, root, wantsShizuku, wantsRoot))

    @Test
    fun `Shizuku goes before root, and root before the system`() {
        check(Installer.SHIZUKU, shizuku = true, root = true)
        check(Installer.SHIZUKU, shizuku = true, root = true, wantsShizuku = true, wantsRoot = true)
        check(Installer.SHIZUKU, shizuku = true, root = false)
        check(Installer.ROOT, shizuku = false, root = true)
        check(Installer.SYSTEM, shizuku = false, root = false)
    }

    @Test
    fun `turning on only root puts it first, while there is root`() {
        check(Installer.ROOT, shizuku = true, root = true, wantsRoot = true)
        check(Installer.SHIZUKU, shizuku = true, root = false, wantsRoot = true)
        check(Installer.ROOT, shizuku = false, root = true, wantsShizuku = true)
    }

    @Test
    fun anAppChosenInSettingsGoesFirst() {
        assertEquals(Installer.APP, ApkInstallHelper.chooseInstaller(true, true, true, true, true))
        assertEquals(Installer.APP, ApkInstallHelper.chooseInstaller(false, false, false, false, true))
    }
}
