/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.filelist

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ArchiveTypeRowTest {
    private val zip = 1
    private val sevenZ = 2
    private val om = 3
    private val tar = 4
    private val tarGz = 5
    private val gz = 6
    private val preferred = listOf(zip, sevenZ, tarGz)
    private val offered = listOf(zip, sevenZ, om, tar, tarGz)

    private fun row(checked: Int, offered: List<Int> = this.offered) =
        ArchiveTypeRow.of(offered, preferred, checked)

    @Test
    fun theUsualFormatsStayInTheirPlace() {
        for (checked in preferred) assertEquals(preferred, row(checked))
    }

    @Test
    fun anotherFormatTakesTheLastPlace() {
        assertEquals(listOf(zip, sevenZ, om), row(om))
        assertEquals(listOf(zip, sevenZ, tar), row(tar))
        assertEquals(listOf(zip, sevenZ, gz), row(gz, offered + gz))
    }

    @Test
    fun withoutSevenZTheRowIsFullToo() {
        val offered = listOf(zip, tar, tarGz, gz)
        assertEquals(listOf(zip, tarGz, tar), row(zip, offered))
        assertEquals(listOf(zip, tarGz, tar), row(tar, offered))
        assertEquals(listOf(zip, tarGz, gz), row(gz, offered))
    }

    @Test
    fun whatIsNotOfferedIsNotShown() {
        assertEquals(preferred, row(gz))
        assertEquals(preferred, row(-1))
    }

    @Test
    fun theRowLeavesACellForTheArrow() {
        for (checked in offered) assertEquals(ArchiveTypeRow.COLUMNS - 1, row(checked).size)
    }

    @Test
    fun theFolderOfTheAppIsNotAnArchive() {
        assertTrue(PathNavigator.isArchiveFileName("backup.om"))
        assertTrue(PathNavigator.isArchiveFileName("backup.OM.001"))
        assertFalse(PathNavigator.isArchiveFileName("com.y.om"))
        for (name in listOf("video.om4", "a.omplugin", "a.omtheme", "om")) {
            assertFalse(name, PathNavigator.isArchiveFileName(name))
        }
    }
}
