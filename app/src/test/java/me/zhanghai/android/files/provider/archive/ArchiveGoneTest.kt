/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.provider.archive

import java.io.IOException
import java8.nio.file.AccessDeniedException
import java8.nio.file.NoSuchFileException
import me.zhanghai.android.files.provider.remote.RemoteFileSystemException
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ArchiveGoneTest {
    private fun isGone(error: IOException, isHidden: Boolean, isServiceInUse: Boolean) =
        isGoneError(error, isHiddenFromApp = isHidden, isFileServiceInUse = isServiceInUse)

    @Test
    fun aDeletedArchiveIsGone() {
        val error = NoSuchFileException("/storage/emulated/0/a.zip")
        assertTrue(isGone(error, isHidden = false, isServiceInUse = false))
        assertTrue(isGone(error, isHidden = false, isServiceInUse = true))
    }

    @Test
    fun inAndroidDataOnlyTheFileServiceKnows() {
        val error = NoSuchFileException("/storage/emulated/0/Android/data/a.b/a.zip")
        assertTrue(isGone(error, isHidden = true, isServiceInUse = true))
        assertFalse(isGone(error, isHidden = true, isServiceInUse = false))
    }

    @Test
    fun anArchiveThatCannotBeReadIsNotGone() {
        for (error in listOf(
            AccessDeniedException("/data/data/a.b/a.zip"),
            RemoteFileSystemException("Shizuku isn't available"),
            IOException("Input/output error")
        )) {
            assertFalse(isGone(error, isHidden = false, isServiceInUse = true))
            assertFalse(isGone(error, isHidden = true, isServiceInUse = true))
        }
    }
}
